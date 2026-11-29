#!/usr/bin/env python3
"""Analisador do spike M0-09: logs WAYLAND_DEBUG + log do compositor.

Entrada: diretório de evidências com `compositor.log` e `<app>.log`.
Saída: `matrix.md` (matriz CSD/SSD) e `result.txt` (marcadores para o runner).

O analisador é determinístico e puro o suficiente para ter testes unitários em
`scripts/tests/m0_09_analyzer_test.py`; ele não executa apps nem toca hardware.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
APP_ID_RE = re.compile(r'app_id(?:=|\s*=\s*)(?:Some\()?"?([A-Za-z0-9_.-]+)')
SURFACE_RE = re.compile(r"wl_surface@(\d+)")
CALL_RE = re.compile(r"->\s+([A-Za-z0-9_]+)#\d+\.([A-Za-z_]+)\((.*)\)")
EVENT_RE = re.compile(r"(?:<-\s+)?([A-Za-z0-9_]+)#\d+\.([A-Za-z_]+)\((.*)\)")

COMPOSITOR_MARKERS = {
    "decoration_xdg": "zxdg_toplevel_decoration criado",
    "decoration_request": "cliente pediu modo de decoração",
    "decoration_configure": "configure de decoração enviado",
    "decoration_kde": "org_kde_kwin_server_decoration criado",
    "move": "xdg_toplevel.move",
    "resize": "xdg_toplevel.resize",
    "menu": "xdg_toplevel.show_window_menu",
    "minimize": "xdg_toplevel.set_minimized",
    "maximize": "xdg_toplevel.set_maximized",
    "state_configure": "estado enviado no configure",
}

STATE_RE = re.compile(r"state=(Maximized|Fullscreen|TiledLeft|TiledRight|TiledTop|TiledBottom|None)")
MODE_RE = re.compile(r"mode=(?:Value\()?(ServerSide|ClientSide|Server|Client)")
GEOMETRY_RE = re.compile(r"set_window_geometry\(([^)]*)\)")

APPS = (
    ("org.gnome.TextEditor", "gnome-text-editor.log", "GTK4/libadwaita · gnome-text-editor"),
    ("org.gnome.Evince", "evince.log", "GTK3 · evince"),
    ("org.kde.kate", "kate.log", "Qt6 · kate"),
    ("google-chrome", "google-chrome.log", "Chromium · google-chrome"),
)


STATE_CANON = {
    "maximized": "maximized",
    "fullscreen": "fullscreen",
    "activated": "activated",
    "resizing": "resizing",
    "tiledleft": "tiled_left",
    "tiledright": "tiled_right",
    "tiledtop": "tiled_top",
    "tiledbottom": "tiled_bottom",
    "none": "none",
}


def canonical_states(values: set[str]) -> set[str]:
    """Uniformiza `TiledLeft` (compositor) e `tiled_left` (WAYLAND_DEBUG)."""
    return {STATE_CANON.get(value.lower(), value.lower()) for value in values}


def strip_ansi(text: str) -> str:
    return ANSI_RE.sub("", text)


def parse_compositor_log(text: str) -> dict[str, dict[str, object]]:
    """Agrupa marcadores por app_id a partir do log do compositor."""
    lines = strip_ansi(text).splitlines()
    # O app_id costuma chegar depois da criação do objeto de decoração; o id
    # da superfície permite atribuir eventos anteriores ao app correto.
    surface_to_app: dict[str, str] = {}
    for line in lines:
        match = APP_ID_RE.search(line)
        surface = SURFACE_RE.search(line)
        if match and surface and match.group(1) != "None":
            surface_to_app.setdefault(surface.group(1), match.group(1))

    rows: dict[str, dict[str, object]] = {}
    for line in lines:
        match = APP_ID_RE.search(line)
        surface = SURFACE_RE.search(line)
        app = match.group(1) if match else None
        if app == "None" and surface:
            app = surface_to_app.get(surface.group(1))
        if not app:
            continue
        row = rows.setdefault(
            app,
            {"markers": set(), "states": set(), "modes": set()},
        )
        for key, marker in COMPOSITOR_MARKERS.items():
            if marker in line:
                row["markers"].add(key)  # type: ignore[union-attr]
        for state in STATE_RE.findall(line):
            row["states"].add(state)  # type: ignore[union-attr]
        # Apenas pedidos do cliente contam como modo pedido; o configure em
        # que respondemos ServerSide não é preferência do cliente.
        if "pediu modo de decoração" in line:
            for mode in MODE_RE.findall(line):
                row["modes"].add(mode)  # type: ignore[union-attr]
    return rows


def parse_client_log(text: str) -> dict[str, object]:
    """Extrai chamadas/eventos Wayland relevantes de um log WAYLAND_DEBUG."""
    result: dict[str, object] = {
        "calls": set(),
        "events": set(),
        "configure_states": set(),
        "configure_arrays": set(),
        "configure_events": 0,
        "xdg_negotiation": False,
        "kde_negotiation": False,
        "kde_requested": set(),
        "geometry": [],
        "protocol_errors": 0,
    }
    for line in strip_ansi(text).splitlines():
        if re.search(r"wl_display#\d+\.error\(", line):
            result["protocol_errors"] += 1  # type: ignore[operator]
        call = CALL_RE.search(line)
        event = EVENT_RE.search(line)
        if call:
            interface, method, args = call.groups()
            result["calls"].add(f"{interface}.{method}")  # type: ignore[union-attr]
            if interface == "xdg_surface" and method == "set_window_geometry":
                result["geometry"].append(args.strip())  # type: ignore[union-attr]
            if interface == "wl_registry" and method == "bind" and "zxdg_decoration_manager_v1" in args:
                result["xdg_negotiation"] = True
            if interface == "wl_registry" and method == "bind" and "org_kde_kwin_server_decoration_manager" in args:
                result["kde_negotiation"] = True
            if interface == "zxdg_decoration_manager_v1" and method == "get_toplevel_decoration":
                result["xdg_negotiation"] = True
            if interface == "org_kde_kwin_server_decoration_manager" and method == "create":
                result["kde_negotiation"] = True
            if interface == "org_kde_kwin_server_decoration" and method == "request_mode":
                mode = args.strip().rstrip(")")
                result["kde_requested"].add(  # type: ignore[union-attr]
                    {"1": "Client", "2": "Server"}.get(mode, mode)
                )
        if event:
            interface, method, args = event.groups()
            result["events"].add(f"{interface}.{method}")  # type: ignore[union-attr]
            if interface == "xdg_toplevel" and method == "configure":
                result["configure_events"] += 1  # type: ignore[operator]
                for array in re.findall(r"array\[(\d+)\]", args):
                    result["configure_arrays"].add(array)  # type: ignore[union-attr]
                for state in (
                    "tiled_left",
                    "tiled_right",
                    "tiled_top",
                    "tiled_bottom",
                    "maximized",
                    "fullscreen",
                    "activated",
                    "resizing",
                ):
                    if state in args:
                        result["configure_states"].add(state)  # type: ignore[union-attr]
    return result


def build_rows(evidence: Path) -> list[dict[str, object]]:
    compositor_path = evidence / "compositor.log"
    compositor = parse_compositor_log(
        compositor_path.read_text(errors="replace") if compositor_path.exists() else ""
    )
    rows: list[dict[str, object]] = []
    for app_id, filename, label in APPS:
        client_path = evidence / filename
        client = parse_client_log(
            client_path.read_text(errors="replace") if client_path.exists() else ""
        )
        server = compositor.get(app_id, {})
        markers = server.get("markers", set())
        modes = server.get("modes", set())
        requests = sorted(
            {name for name in ("move", "resize", "menu", "minimize", "maximize") if name in markers}
        )
        geometry = list(client["geometry"])
        modes |= set(client["kde_requested"])
        states = canonical_states(
            set(client["configure_states"]) | set(server.get("states", set()))
        )
        rows.append(
            {
                "app": label,
                "app_id": app_id,
                "mapped": bool(markers) or bool(client["calls"]),
                "negotiation": (
                    "xdg-decoration"
                    if "decoration_xdg" in markers or client["xdg_negotiation"]
                    else "kde-decoration"
                    if "decoration_kde" in markers or client["kde_negotiation"]
                    else "—"
                ),
                "kde": "sim" if "decoration_kde" in markers or client["kde_negotiation"] else "não",
                "requested_mode": ", ".join(sorted(modes)) or "—",
                "geometry": geometry[0] if geometry else "—",
                "states": ", ".join(sorted(states)) or "—",
                "configure_events": client["configure_events"],
                "configure_arrays": ",".join(sorted(client["configure_arrays"])) or "—",
                "requests": ", ".join(requests) or "—",
                "protocol_errors": client["protocol_errors"],
            }
        )
    return rows


def evaluate(rows: list[dict[str, object]]) -> dict[str, str]:
    mapped = [row for row in rows if row["mapped"]]
    states: set[str] = set()
    requests: set[str] = set()
    for row in rows:
        if row["states"] != "—":
            states.update(str(row["states"]).split(", "))
        if row["requests"] != "—":
            requests.update(str(row["requests"]).split(", "))
    return {
        "apps": str(len(mapped)),
        "decoration_xdg": str(
            sum(1 for row in mapped if row["negotiation"] == "xdg-decoration")
        ),
        "decoration_kde": str(sum(1 for row in mapped if row["kde"] == "sim")),
        "geometry": str(sum(1 for row in mapped if row["geometry"] != "—")),
        "states": ",".join(sorted(states)),
        "configure_events": str(
            sum(int(row["configure_events"]) for row in mapped)
        ),
        "requests": ",".join(sorted(requests)),
        "protocol_errors": str(sum(int(row["protocol_errors"]) for row in rows)),
    }


def render_markdown(rows: list[dict[str, object]]) -> str:
    lines = [
        "# Matriz CSD/SSD observada no spike M0-09",
        "",
        "| App | Mapeado | Negociação | KDE | Modo pedido | set_window_geometry(x,y,w,h) | Estados | Configure (eventos/array) | Pedidos ao compositor | Erros de protocolo |",
        "|---|---|---|---|---|---|---|---|---|---|",
    ]
    for row in rows:
        lines.append(
            "| {app} | {mapped} | {negotiation} | {kde} | {requested_mode} | {geometry} | {states} | {configure_events}/{configure_arrays} | {requests} | {protocol_errors} |".format(
                **row
            )
        )
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("uso: m0_09_analyze.py <diretório-de-evidências>", file=sys.stderr)
        return 2
    evidence = Path(argv[1])
    rows = build_rows(evidence)
    (evidence / "matrix.md").write_text(render_markdown(rows), encoding="utf-8")
    result = evaluate(rows)
    (evidence / "result.txt").write_text(
        "".join(f"{key}={value}\n" for key, value in result.items()), encoding="utf-8"
    )
    print(render_markdown(rows))
    print("".join(f"{key}={value}\n" for key, value in result.items()), end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
