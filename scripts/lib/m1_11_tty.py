#!/usr/bin/env python3
"""Evidência do ensaio TTY/DRM do Gate G1 (M1-11).

Funções puras, sem acesso a DRM/VT: o runner `tests/hardware/m1-11-g1-tty.sh`
usa este módulo para transformar log/snapshot em marcadores honestos e os
testes em `scripts/tests/m1_11_tty_runner_test.py` cobrem a mesma lógica com
mocks (nenhum hardware é tocado fora da TTY física).

Uso:
  m1_11_tty.py outputs <snapshot.json>      # count/names/real do layout
  m1_11_tty.py markers <compositor.log>     # scanouts/hosts/hotplug no log
  m1_11_tty.py ms <inicio_ns> <fim_ns>      # latência em milissegundos
"""
import json
import re
import sys

# Nomes que NÃO são conectores reais: o winit publica "winit" e o SDK tem o
# placeholder "output-0". O gate exige o nome real (DP-3, HDMI-A-1, eDP-1...).
FAKE_OUTPUT_NAMES = {"winit", "output-0", "Virtual"}
CONNECTOR_RE = re.compile(r"^(?:DP|HDMI|DVI|VGA|eDP|LVDS|DSI|USB-C|Virtual)-?[A-Za-z0-9-]*$")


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
    hotplug físico (remoção + adição do conector)."""
    scanout_lines = re.findall(r"scanout ativo neste CRTC[^\n]*", text)
    host_lines = re.findall(r"fw-shell-host iniciado pelo compositor[^\n]*", text)
    removed = re.findall(r"output removido no hotplug[^\n]*", text)
    added = re.findall(r"output adicionado no hotplug[^\n]*", text)
    return {
        "scanouts": len(_field(scanout_lines, "crtc")),
        "hosts": len(host_lines),
        "host_outputs": ",".join(sorted(_field(host_lines, "output"))),
        "host_output_count": len(_field(host_lines, "output")),
        "hotplug_removed": len(removed),
        "hotplug_added": len(added),
    }


def hotplug_status(report: dict) -> str:
    if report["hotplug_removed"] > 0 and report["hotplug_added"] > 0:
        return "ok"
    if report["hotplug_removed"] > 0 or report["hotplug_added"] > 0:
        return "partial"
    return "not_tested"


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
        return 0
    if mode == "ms" and len(argv) == 4:
        print(elapsed_ms(int(argv[2]), int(argv[3])))
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
