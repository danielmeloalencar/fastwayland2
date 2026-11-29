#!/usr/bin/env python3
"""Amostra RSS da árvore de processos do shell (hipótese B) e o FPS do host.

Uso:
  m0_10_rss.py <pids> <rss> <history> [metrics] [stop]

`pids` contém os PIDs iniciais separados por espaço/linha; descendentes são
descobertos por /proc. `rss` recebe "<ms> <kB>" por amostra e `history` recebe
"fps=<n> frames=<n> ui_rss_kb=<n>" lidos do metrics.txt do fw-shell-host.
O arquivo `stop`, quando existe, encerra o sampler.
"""

from __future__ import annotations

import sys
import time
from pathlib import Path


def read_pids(path: Path) -> set[int]:
    if not path.exists():
        return set()
    import re

    return {int(value) for value in re.findall(r"\d+", path.read_text(errors="replace"))}


def descendants(roots: set[int]) -> set[int]:
    """Todos os PIDs vivos que descendem de `roots`, incluindo as raízes."""
    parents: dict[int, int] = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / "stat").read_text(errors="replace")
            fields = stat.rsplit(")", 1)[1].split()
            parents[int(entry.name)] = int(fields[1])
        except (OSError, ValueError, IndexError):
            continue
    alive = set(roots)
    changed = True
    while changed:
        changed = False
        for pid, parent in parents.items():
            if parent in alive and pid not in alive:
                alive.add(pid)
                changed = True
    return alive


def rss_kb(pids: set[int]) -> int:
    total = 0
    for pid in pids:
        try:
            status = (Path("/proc") / str(pid) / "status").read_text(errors="replace")
        except OSError:
            continue
        for line in status.splitlines():
            if line.startswith("VmRSS:"):
                parts = line.split()
                if len(parts) >= 2 and parts[1].isdigit():
                    total += int(parts[1])
                break
    return total


def metrics_snapshot(path: Path | None) -> str:
    if path is None or not path.exists():
        return ""
    fields = {}
    for line in path.read_text(errors="replace").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            fields[key.strip()] = value.strip()
    fps = fields.get("fps", "")
    frames = fields.get("frames", "")
    ui_rss = fields.get("ui_rss_kb", "")
    if not fps:
        return ""
    return f"fps={fps} frames={frames} ui_rss_kb={ui_rss}"


def sample(pids_path: Path, rss_path: Path, history_path: Path,
           metrics_path: Path | None, stop_path: Path | None) -> None:
    start = time.monotonic()
    with rss_path.open("a", encoding="utf-8") as rss, history_path.open("a", encoding="utf-8") as history:
        while not (stop_path is not None and stop_path.exists()):
            elapsed_ms = int((time.monotonic() - start) * 1000)
            total = rss_kb(descendants(read_pids(pids_path)))
            rss.write(f"{elapsed_ms} {total}\n")
            rss.flush()
            snapshot = metrics_snapshot(metrics_path)
            if snapshot:
                history.write(f"{elapsed_ms} {snapshot}\n")
                history.flush()
            time.sleep(1)


def main(argv: list[str]) -> int:
    if len(argv) < 4:
        print(
            "uso: m0_10_rss.py <pids> <rss> <history> [metrics] [stop]",
            file=sys.stderr,
        )
        return 2
    metrics = Path(argv[4]) if len(argv) > 4 else None
    stop = Path(argv[5]) if len(argv) > 5 else None
    sample(Path(argv[1]), Path(argv[2]), Path(argv[3]), metrics, stop)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
