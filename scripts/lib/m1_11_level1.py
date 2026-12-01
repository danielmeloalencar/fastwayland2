#!/usr/bin/env python3
"""Matriz COMPAT nível 1 (abrir/mover/redimensionar/fechar) por classe de app.

Dirige o compositor aninhado pelo socket de controle (ponteiro real) e lê o
estado pelo IPC de snapshots — o mesmo caminho do shell. Registra resultado
honesto: `ok`, `fail` ou `kill_fallback` (fechar pelo botão não confirmado;
o processo foi encerrado e o compositor limpou a janela).

Uso:
  m1_11_level1.py <ipc.sock> <control.sock> <evidência> <app_id> <classe> <pid>

Classes: csd-gtk4 (libadwaita), csd-gtk3, csd-chrome, ssd-qt.
Saída: linhas `open=... move=... resize=... close=...` (também em result.txt
da pasta de evidência). Códigos: 0 tudo ok; 3 houve kill_fallback; 1 falha.
"""
import json
import os
import signal
import subprocess
import sys
import time

from m1_11_ipc import connect, read_snapshot

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CTL = os.path.join(ROOT, "scripts", "lib", "m0_09_control.py")


def move_point(clazz: str, g: dict) -> tuple:
    x, y, w = g["x"], g["y"], g["width"]
    if clazz == "ssd-qt":
        # Titlebar da moldura do shell: 32px acima da superfície.
        return (int(x + w / 2), int(y - 16))
    # Headerbar CSD do próprio cliente.
    return (int(x + w / 2), int(y + 12))


def resize_points(clazz: str, g: dict) -> list:
    """Candidatos `(ponto, dx, dy)` na zona de resize de cada classe. A zona
    real é decidida pelo cliente (GTK4 usa a sombra toda; GTK3 a borda externa
    da sombra; Chrome os pixels externos do buffer); o driver tenta zonas
    diferentes até o cliente aceitar o grab. O canto superior esquerdo do SSD
    é o fallback para quando a janela é alta demais e a alça inferior fica
    fora do output (kate abre com o tamanho salvo pelo próprio app)."""
    x, y, w, h = g["x"], g["y"], g["width"], g["height"]
    if clazz == "ssd-qt":
        # Alças ResizeHandles da moldura (12px; titlebar 32px acima da surface).
        return [
            ((int(x + w - 4), int(y + h - 4)), 48, 32),
            ((int(x + w - 8), int(y + h - 8)), 48, 32),
            ((int(x + 4), int(y - 28)), -48, -32),
        ]
    if clazz == "csd-chrome":
        return [
            ((int(x + w - 1), int(y + h - 1)), 48, 32),
            ((int(x + w - 4), int(y + h - 4)), 48, 32),
            ((int(x + w + 4), int(y + h + 4)), 48, 32),
            ((int(x + w + 8), int(y + h + 8)), 48, 32),
            ((int(x + w + 16), int(y + h + 16)), 48, 32),
        ]
    if clazz == "csd-gtk3":
        return [
            ((int(x + w + 18), int(y + h + 18)), 48, 32),
            ((int(x + w + 8), int(y + h + 8)), 48, 32),
            ((int(x + w + 24), int(y + h + 24)), 48, 32),
        ]
    # GTK4/libadwaita: borda invisível na sombra, fora da geometria.
    return [
        ((int(x + w + 4), int(y + h + 4)), 48, 32),
        ((int(x + w + 12), int(y + h + 12)), 48, 32),
    ]


def close_point(clazz: str, g: dict) -> tuple:
    x, y, w = g["x"], g["y"], g["width"]
    if clazz == "ssd-qt":
        return (int(x + w - 23), int(y - 16))
    if clazz == "csd-gtk4":
        return (int(x + w - 24), int(y + 22))
    if clazz == "csd-gtk3":
        return (int(x + w - 22), int(y + 20))
    return (int(x + w - 18), int(y + 16))


def moved_ok(before: dict, after: dict, dx: int, dy: int) -> bool:
    # Direcional: o compositor pode coalescer motions injetados; o critério é
    # "a janela andou na direção do arrasto", não o delta exato em pixels.
    delta_x = after["x"] - before["x"]
    delta_y = after["y"] - before["y"]
    return dx * 0.4 <= delta_x <= dx * 2 and dy * 0.4 <= delta_y <= dy * 2


def resized_ok(before: dict, after: dict) -> bool:
    # Clientes podem restringir o tamanho (células de texto, mínimo): o
    # critério é direcional, não o delta exato.
    return after["width"] > before["width"] + 10 and after["height"] > before["height"] + 5


class Driver:
    def __init__(self, ipc_path: str, control_path: str, evidence: str):
        self.ipc_path = ipc_path
        self.control_path = control_path
        self.evidence = evidence
        self.command_id = 0
        # Seriais de transação de geometria precisam ser únicos por sessão:
        # reutilizar 777 em duas normalizações fazia a segunda ser tratada
        # como duplicada e a janela continuava fora da tela.
        self.serial = 1000

    def next_serial(self) -> int:
        self.serial += 1
        return self.serial

    def ctl(self, *args: str) -> None:
        subprocess.run(
            [sys.executable, CTL, self.control_path, *args],
            check=True, capture_output=True, timeout=10,
        )

    def snapshot(self):
        sock = connect(self.ipc_path)
        try:
            return read_snapshot(sock)
        finally:
            sock.close()

    def window(self, app_id: str):
        snapshot = self.snapshot()
        if not snapshot:
            return None
        for window in snapshot.get("windows", []):
            if window.get("appId") == app_id:
                return window
        return None

    def output_of(self, window: dict) -> dict:
        """Output REAL da janela. `geometry` do snapshot é LOCAL ao output; o
        ponteiro injetado no socket de controle é global ao layout, então todo
        ponto calculado a partir da geometria precisa da origem do output."""
        snapshot = self.snapshot() or {}
        for output in snapshot.get("outputs", []):
            if output.get("id") == window.get("outputId"):
                return output
        return {"x": 0, "y": 0, "width": 1280, "height": 800}

    def point(self, window: dict, local: tuple) -> tuple:
        output = self.output_of(window)
        return (int(local[0] + output.get("x", 0)), int(local[1] + output.get("y", 0)))

    def send_command(self, command: dict) -> None:
        # ShellMessage::Command exige `id` no envelope (fw-ipc v1); sem ele o
        # compositor descarta o pacote como inválido.
        self.command_id += 1
        sock = connect(self.ipc_path)
        try:
            sock.send(json.dumps({
                "type": "command", "id": self.command_id, "command": command,
            }).encode())
        finally:
            sock.close()

    def raise_window(self, window_id: str) -> None:
        self.send_command({"type": "raise", "window": window_id})

    def drag(self, start: tuple, dx: int, dy: int, steps: int = 4) -> None:
        self.ctl("pointer", str(start[0]), str(start[1]))
        time.sleep(0.25)
        self.ctl("button", "left", "press")
        time.sleep(0.5)
        for step in range(1, steps + 1):
            self.ctl(
                "pointer",
                str(int(start[0] + dx * step / steps)),
                str(int(start[1] + dy * step / steps)),
            )
            time.sleep(0.2)
        # Repete a posição final: garante que o último motion foi aplicado
        # antes da soltura (o grab pode coalescer eventos injetados).
        self.ctl("pointer", str(int(start[0] + dx)), str(int(start[1] + dy)))
        time.sleep(0.3)
        self.ctl("button", "left", "release")
        time.sleep(0.7)

    def click(self, point: tuple) -> None:
        self.ctl("pointer", str(point[0]), str(point[1]))
        time.sleep(0.25)
        self.ctl("button", "left", "press")
        time.sleep(0.15)
        self.ctl("button", "left", "release")
        time.sleep(0.5)

    def save(self, name: str, payload) -> None:
        with open(os.path.join(self.evidence, name), "w") as handle:
            json.dump(payload, handle, indent=1)


def normalize_window(driver: Driver, app_id: str, window: dict) -> dict:
    """Garante uma janela operável (não maximizada, inteira dentro do output).
    A transação setGeometry só aplica no commit do shell, então só é enviada
    quando necessário e sempre com espera de confirmação."""
    output = driver.output_of(window)
    g = window["geometry"]
    out_w = output.get("width", 1280)
    out_h = output.get("height", 800)
    needs_norm = (
        window.get("maximized")
        or g["x"] < 0 or g["y"] < 0
        or g["x"] + g["width"] > out_w
        or g["y"] + g["height"] > out_h
    )
    if not needs_norm:
        return window
    if window.get("maximized"):
        driver.send_command({"type": "toggleMaximize", "window": window["id"]})
        time.sleep(1.5)
    target = {
        "x": 40.0, "y": 40.0,
        "width": float(min(900, max(320, out_w - 120))),
        "height": float(min(600, max(240, out_h - 160))),
    }
    serial = driver.next_serial()
    driver.send_command({
        "type": "setGeometry", "serial": serial, "window": window["id"],
        "rect": target,
    })
    driver.send_command({"type": "ack", "serial": serial})
    driver.raise_window(window["id"])
    for _ in range(60):
        time.sleep(0.25)
        current = driver.window(app_id)
        if current and all(abs(current["geometry"][key] - target[key]) <= 2 for key in target):
            return current
    time.sleep(0.8)
    return driver.window(app_id) or window


def resize_points_fit(driver: Driver, window: dict, clazz: str) -> bool:
    """Os pontos de resize precisam existir no output: se a janela passa do
    limite, a injeção cai fora da tela e o harness mediria um falso fail."""
    output = driver.output_of(window)
    out_w = output.get("width", 1280)
    out_h = output.get("height", 800)
    return any(
        0 <= point[0] < out_w and 0 <= point[1] < out_h
        for point, _dx, _dy in resize_points(clazz, window["geometry"])
    )


def run(ipc: str, control: str, evidence: str, app_id: str, clazz: str, pid: int) -> int:
    driver = Driver(ipc, control, evidence)
    results = {"open": "fail", "move": "fail", "resize": "fail", "close": "fail"}

    window = None
    for _ in range(40):
        window = driver.window(app_id)
        if window:
            break
        time.sleep(0.5)
    if window is None:
        print(f"open=fail ({app_id} não apareceu no snapshot)")
        driver.save(f"{clazz}-result.json", results)
        return 1
    results["open"] = "ok"
    driver.save(f"{clazz}-open.json", window)
    # O cliente pode estar no meio do mapeamento quando aparece no snapshot;
    # sem estabilização o primeiro clique chega antes de a janela aceitar grab.
    time.sleep(1.0)
    driver.raise_window(window["id"])
    time.sleep(0.5)
    # Normaliza SOMENTE quando a janela não é operável como está (maximizada
    # ou fora da tela), com espera de confirmação da transação de geometria.
    window = normalize_window(driver, app_id, driver.window(app_id) or window)

    # mover (+60, +40)
    window = driver.window(app_id) or window
    before = window["geometry"]
    driver.drag(driver.point(window, move_point(clazz, before)), 60, 40)
    after_window = driver.window(app_id)
    if after_window and moved_ok(before, after_window["geometry"], 60, 40):
        results["move"] = "ok"
    driver.save(f"{clazz}-move.json", {"before": before, "after": after_window and after_window["geometry"]})

    # redimensionar (+48, +32): tenta as profundidades da zona de resize.
    # Antes, garante que a alça existe no output — o move pode ter deixado a
    # janela parcialmente fora da tela e a injeção cairia no vazio.
    window = driver.window(app_id)
    if window and not resize_points_fit(driver, window, clazz):
        window = normalize_window(driver, app_id, window)
    if window:
        before = window["geometry"]
        after_window = None
        for point, dx, dy in resize_points(clazz, before):
            driver.drag(driver.point(window, point), dx, dy)
            after_window = driver.window(app_id)
            if after_window and resized_ok(before, after_window["geometry"]):
                results["resize"] = "ok"
                break
            # Cliente pode ter movido/redimensionado parcialmente; relê a base.
            if after_window:
                before = after_window["geometry"]
        driver.save(f"{clazz}-resize.json", {"before": before, "after": after_window and after_window["geometry"]})

    # fechar pelo botão da classe; fallback honesto: kill + limpeza
    window = driver.window(app_id)
    if window:
        driver.click(driver.point(window, close_point(clazz, window["geometry"])))
        gone = False
        for _ in range(16):
            if driver.window(app_id) is None:
                gone = True
                break
            time.sleep(0.25)
        if gone:
            results["close"] = "ok"
        else:
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            for _ in range(16):
                if driver.window(app_id) is None:
                    results["close"] = "kill_fallback"
                    break
                time.sleep(0.25)
    driver.save(f"{clazz}-result.json", results)
    print(" ".join(f"{key}={value}" for key, value in results.items()))
    if "fail" in results.values():
        return 1
    if "kill_fallback" in results.values():
        return 3
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 7:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    sys.exit(run(sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5], int(sys.argv[6])))