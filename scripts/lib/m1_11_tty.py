#!/usr/bin/env python3
"""Evidência do ensaio TTY/DRM do Gate G1 (M1-11).

Funções puras, sem acesso a DRM/VT: o runner `tests/hardware/m1-11-g1-tty.sh`
usa este módulo para transformar log/snapshot em marcadores honestos e os
testes em `scripts/tests/m1_11_tty_runner_test.py` cobrem a mesma lógica com
mocks (nenhum hardware é tocado fora da TTY física).

Uso:
  m1_11_tty.py outputs <snapshot.json>      # count/names/real do layout
  m1_11_tty.py markers <compositor.log>     # scanouts/hosts/hotplug no log
  m1_11_tty.py host-pids <binário>          # PIDs do shell-host lidos de /proc
  m1_11_tty.py windows <snapshot.json>      # janelas de clientes no snapshot
  m1_11_tty.py matrix <matrix.txt>          # classes/matriz a partir das linhas
  m1_11_tty.py ipc <compositor.log> <hosts> # destinos IPC aceitos/removidos
  m1_11_tty.py ms <inicio_ns> <fim_ns>      # latência em milissegundos
"""
import json
import os
import re
import sys

# Nomes que NÃO são conectores reais: o winit publica "winit" e o SDK tem o
# placeholder "output-0". O gate exige o nome real (DP-3, HDMI-A-1, eDP-1...).
FAKE_OUTPUT_NAMES = {"winit", "output-0", "Virtual"}
CONNECTOR_RE = re.compile(r"^(?:DP|HDMI|DVI|VGA|eDP|LVDS|DSI|USB-C|Virtual)-?[A-Za-z0-9-]*$")

# Processos que apenas lançam outra coisa (ou a própria ferramenta de medida):
# nunca são o shell-host supervisionado, mas carregam o caminho no cmdline.
LAUNCH_WRAPPERS = {
    "sh", "bash", "dash", "zsh", "fish", "python", "python3", "env", "setsid",
    "sudo", "timeout", "dbus-run-session",
}


def output_report(snapshot: dict) -> dict:
    """Resumo dos outputs do snapshot: quantidade, nomes e se são reais."""
    outputs = snapshot.get("outputs", []) if snapshot else []
    names = [str(output.get("id") or output.get("name") or "") for output in outputs]
    real = bool(names) and all(
        name not in FAKE_OUTPUT_NAMES and CONNECTOR_RE.match(name) for name in names
    )
    return {"count": len(names), "names": ",".join(names), "real": real}


def log_text(path: str) -> str:
    with open(path, encoding="utf-8", errors="replace") as handle:
        return handle.read()


def _field(lines: list, name: str) -> set:
    """Valores distintos de um campo tracing (`nome=valor`) nas linhas; sem o
    campo, cada linha conta como uma ocorrência própria."""
    values = set()
    for line in lines:
        match = re.search(rf"\b{name}=(\S+)", line)
        values.add(match.group(1) if match else line)
    return values


def markers(text: str) -> dict:
    """Marcadores do log do compositor: scanout por CRTC, 1 host por output e
    hotplug físico (remoção + adição do conector). Ancorados no módulo `drm`:
    o encerramento deliberado do host no hotplug imprime a mesma frase
    ("output removido no hotplug") e inflaria a contagem de remoções."""
    scanout_lines = re.findall(r"scanout ativo neste CRTC[^\n]*", text)
    host_lines = re.findall(r"fw-shell-host iniciado pelo compositor[^\n]*", text)
    removed = re.findall(r"fw_compositor::drm: output removido no hotplug[^\n]*", text)
    added = re.findall(r"fw_compositor::drm: output adicionado no hotplug[^\n]*", text)
    # O ponteiro é desenhado pelo compositor (no DRM não existe cursor do
    # sistema). Cada ícone carregado do tema é uma prova de que o elemento foi
    # montado; "tema XCursor sem este cursor" é o defeito correspondente.
    cursor_loads = re.findall(r"fw_compositor::cursor: cursor do tema carregado[^\n]*", text)
    cursor_missing = re.findall(r"fw_compositor::cursor: tema XCursor sem este cursor[^\n]*", text)
    return {
        "scanouts": len(_field(scanout_lines, "crtc")),
        "hosts": len(host_lines),
        "host_outputs": ",".join(sorted(_field(host_lines, "output"))),
        "host_output_count": len(_field(host_lines, "output")),
        "hotplug_removed": len(removed),
        "hotplug_added": len(added),
        "cursor_loads": len(cursor_loads),
        "cursor_missing": len(cursor_missing),
    }


def cursor_status(report: dict) -> str:
    """`ok` quando o compositor carregou pelo menos um cursor do tema e nenhum
    ícone pedido ficou sem correspondência. `fail` é o defeito reportado no
    Gate G1: ponteiro invisível na sessão DRM."""
    if report["cursor_loads"] == 0:
        return "fail"
    if report["cursor_missing"]:
        return "partial"
    return "ok"


def hotplug_status(report: dict) -> str:
    if report["hotplug_removed"] > 0 and report["hotplug_added"] > 0:
        return "ok"
    if report["hotplug_removed"] > 0 or report["hotplug_added"] > 0:
        return "partial"
    return "not_tested"


def proc_entries(root: str = "/proc") -> list:
    """`(pid, argv)` dos processos vivos. O runner lê o PID do host aqui em vez
    de `pgrep -f`: na sessão real de 2026-12-01 o pgrep não encontrou nenhum
    host vivo e o gate marcou `host_crash_restart=not_tested` falsamente."""
    entries = []
    for name in os.listdir(root):
        if not name.isdigit():
            continue
        try:
            with open(os.path.join(root, name, "cmdline"), "rb") as handle:
                raw = handle.read()
        except OSError:
            continue
        argv = [part.decode("utf-8", "replace") for part in raw.split(b"\0") if part]
        entries.append((int(name), argv))
    return entries


def host_pids(entries: list, binary: str, exclude: set | None = None) -> list:
    """PIDs executando o binário do shell-host. Aceita o caminho absoluto no
    argv[0] (caso do supervisor) e também só o nome do binário, porque
    `FW_SHELL_HOST_BIN` pode ser relativo quando o compositor é iniciado de
    outro diretório.

    Intermediários são ignorados de propósito: o próprio `python3 ... host-pids
    <binário>` e o `env` do compositor contêm o caminho no cmdline e seriam
    contados como hosts (é exatamente o tipo de falso positivo que o `pgrep -f`
    produziu). `exclude` remove o processo que consulta e seu pai."""
    skip = exclude or set()
    base = os.path.basename(binary)
    pids = []
    for pid, argv in entries:
        if pid in skip or not argv:
            continue
        if os.path.basename(argv[0]) in LAUNCH_WRAPPERS:
            continue
        if binary in " ".join(argv) or os.path.basename(argv[0]) == base:
            pids.append(pid)
    return sorted(pids)


def window_count(snapshot: dict) -> int:
    """Janelas no snapshot. Usado para provar que matar o shell-host não
    encerra nem desmapeia nenhum cliente."""
    return len(snapshot.get("windows", [])) if snapshot else 0


# Operações da matriz COMPAT nível 1.
MATRIX_OPS = ("open", "move", "resize", "close")


def parse_matrix(lines: list) -> dict:
    """Linhas `<classe> open=.. move=.. resize=.. close=..`. Uma classe sem
    saída do driver é `error` — o ensaio não pode virar `ok` silencioso quando
    o processo do driver morre (compositor encerrado, socket morto)."""
    classes = {}
    fallback = 0
    status = "ok"
    for raw in lines:
        line = raw.strip()
        if not line:
            continue
        clazz, _, rest = line.partition(" ")
        fields = {}
        for part in rest.split():
            key, _, value = part.partition("=")
            if key:
                fields[key] = value
        classes[clazz] = fields
        if not rest.strip():
            status = "error"
            continue
        values = [fields.get(op, "") for op in MATRIX_OPS]
        if any(value == "kill_fallback" for value in values):
            fallback += 1
        if any(value not in ("ok", "kill_fallback") for value in values):
            status = "fail"
    if not classes:
        status = "error"
    return {"classes": len(classes), "matriz": status, "kill_fallback_classes": fallback}


# O shell abre e fecha conexões curtas de IPC a cada rodada de comandos, o que
# produz dezenas de avisos transitórios de Broken pipe (23 numa sessão de ~3 min).
# O defeito real — destino morto que nunca sai do `Vec` — deu 38.987 avisos.
IPC_TRANSIENT_CEILING = 100


def ipc_report(text: str) -> dict:
    """Saúde dos destinos IPC do compositor: conexões aceitas, remoções efetivas
    e avisos de entrega. `ipc_pendentes` é o que ficou na lista de envio sem
    remoção — só os hosts vivos podem estar pendentes."""
    connects = len(
        re.findall(r"fw_compositor::geometry: shell conectado ao IPC de geometria", text)
    )
    removed = len(re.findall(r"fw_compositor::geometry: destino IPC removido", text))
    send_fails = len(re.findall(r"falha ao enviar (?:snapshot|evento) ao host", text))
    return {
        "ipc_conexoes": connects,
        "ipc_removidos": removed,
        "ipc_pendentes": max(connects - removed, 0),
        "ipc_send_falhas": send_fails,
    }


def ipc_health(report: dict, live_hosts: int) -> str:
    """`ok` se nada ficou pendente além dos hosts vivos e os avisos de entrega
    ficam na ordem das transitórias. Sem conexão alguma, `not_tested`."""
    if not report["ipc_conexoes"]:
        return "not_tested"
    if report["ipc_pendentes"] > live_hosts:
        return "fail"
    if report["ipc_send_falhas"] > IPC_TRANSIENT_CEILING:
        return "fail"
    return "ok"


def elapsed_ms(start_ns: int, end_ns: int) -> int:
    return int(round((end_ns - start_ns) / 1_000_000))


def _emit(report: dict) -> None:
    for key, value in report.items():
        if isinstance(value, bool):
            value = "yes" if value else "no"
        print(f"{key}={value}")


def main(argv: list) -> int:
    if len(argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    mode = argv[1]
    if mode == "outputs" and len(argv) == 3:
        with open(argv[2], encoding="utf-8") as handle:
            _emit(output_report(json.load(handle)))
        return 0
    if mode == "markers" and len(argv) == 3:
        report = markers(log_text(argv[2]))
        _emit(report)
        print(f"hotplug={hotplug_status(report)}")
        print(f"cursor={cursor_status(report)}")
        return 0
    if mode == "host-pids" and len(argv) == 3:
        for pid in host_pids(proc_entries(), argv[2], {os.getpid(), os.getppid()}):
            print(pid)
        return 0
    if mode == "windows" and len(argv) == 3:
        try:
            with open(argv[2], encoding="utf-8") as handle:
                snapshot = json.load(handle)
        except (OSError, ValueError):
            snapshot = {}
        print(window_count(snapshot))
        return 0
    if mode == "matrix" and len(argv) == 3:
        with open(argv[2], encoding="utf-8") as handle:
            _emit(parse_matrix(handle.readlines()))
        return 0
    if mode == "ipc" and len(argv) == 4:
        report = ipc_report(log_text(argv[2]))
        _emit(report)
        print(f"ipc_limpo={ipc_health(report, int(argv[3]))}")
        return 0
    if mode == "ms" and len(argv) == 4:
        print(elapsed_ms(int(argv[2]), int(argv[3])))
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
