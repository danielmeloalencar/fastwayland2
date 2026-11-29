#!/usr/bin/env python3
"""Comparador B (host separado) × A (WPE embutido) do spike M0-10.

Entrada: diretório com `a/result.txt`, `a/frames.txt`, `a/rss.txt`,
`b/rss.txt`, `b/history.txt` e `b/metrics.txt`. Saída: `comparison.md` e
`result.txt` com os marcadores usados pelo runner.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path


def read_key_values(path: Path) -> dict[str, str]:
    if not path.exists():
        return {}
    result: dict[str, str] = {}
    for line in path.read_text(errors="replace").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            result[key.strip()] = value.strip()
    return result


def read_numbers(path: Path, column: int = 0) -> list[int]:
    if not path.exists():
        return []
    values: list[int] = []
    for line in path.read_text(errors="replace").splitlines():
        parts = line.split()
        if len(parts) > column and parts[column].lstrip("-").isdigit():
            values.append(int(parts[column]))
    return values


def percentile(values: list[int], percent: int) -> int:
    if not values:
        return 0
    ordered = sorted(values)
    rank = max(1, (len(ordered) * percent + 99) // 100)
    return ordered[min(rank, len(ordered)) - 1]


def intervals(values: list[int]) -> list[int]:
    return [b - a for a, b in zip(values, values[1:]) if b > a]


def rss_stats(values: list[int]) -> dict[str, int]:
    # A primeira amostra do sampler B pode acontecer antes do shell publicar
    # seu PID; zero não é medição de RSS e não deve entrar no mínimo.
    values = [value for value in values if value > 0]
    if not values:
        return {"min": 0, "avg": 0, "max": 0, "delta": 0}
    return {
        "min": min(values),
        "avg": sum(values) // len(values),
        "max": max(values),
        "delta": max(values) - min(values),
    }


def fps_from_history(path: Path) -> list[float]:
    if not path.exists():
        return []
    values: list[float] = []
    for line in path.read_text(errors="replace").splitlines():
        match = re.search(r"fps=([0-9.]+)", line)
        if match:
            values.append(float(match.group(1)))
    return values


def frames_from_history(path: Path) -> int:
    """O metrics.txt do host é sobrescrito: cada linha do histórico traz os
    quadros daquele segundo, então o total é a soma das amostras."""
    if not path.exists():
        return 0
    total = 0
    for line in path.read_text(errors="replace").splitlines():
        match = re.search(r"frames=(\d+)", line)
        if match:
            total += int(match.group(1))
    return total


def sample_gaps(path: Path) -> int:
    """Quantas amostras de RSS chegaram com mais de 5 s de atraso."""
    stamps = read_numbers(path, 0)
    return sum(1 for gap in intervals(stamps) if gap > 5000)


def summarize(evidence: Path) -> tuple[list[dict[str, object]], dict[str, str]]:
    a_result = read_key_values(evidence / "a" / "result.txt")
    a_frames = read_numbers(evidence / "a" / "frames.txt")
    a_rss = read_numbers(evidence / "a" / "rss.txt")
    b_rss = read_numbers(evidence / "b" / "rss.txt", 1)
    b_fps = fps_from_history(evidence / "b" / "history.txt")

    a_intervals = intervals(a_frames)
    a_stats = rss_stats(a_rss) if a_rss else {
        key: int(a_result.get(f"rss_{key}_kb", "0"))
        for key in ("min", "avg", "max", "delta")
    }
    a_p50 = percentile(a_intervals, 50) if a_intervals else int(a_result.get("p50_ms", "0"))
    a_p95 = percentile(a_intervals, 95) if a_intervals else int(a_result.get("p95_ms", "0"))
    b_stats = rss_stats(b_rss)
    b_intervals = [round(1000 / fps) for fps in b_fps if fps > 0]

    rows = [
        {
            "variant": "A · WPE embutido",
            "seconds": a_result.get("duration_s", "0"),
            "frames": len(a_frames) or a_result.get("frames", "0"),
            "fps": a_result.get("fps", "0"),
            "p50_ms": a_p50,
            "p95_ms": a_p95,
            "rss_min_kb": a_stats["min"],
            "rss_avg_kb": a_stats["avg"],
            "rss_max_kb": a_stats["max"],
            "rss_delta_kb": a_stats["delta"],
            "gaps": sample_gaps(evidence / "a" / "frames.txt"),
        },
        {
            "variant": "B · host WebKitGTK",
            "seconds": str(
                max(read_numbers(evidence / "b" / "rss.txt", 0), default=0) // 1000
            ),
            "frames": frames_from_history(evidence / "b" / "history.txt"),
            "fps": str(int(sum(b_fps) / len(b_fps))) if b_fps else "0",
            "p50_ms": percentile(b_intervals, 50),
            "p95_ms": percentile(b_intervals, 95),
            "rss_min_kb": b_stats["min"],
            "rss_avg_kb": b_stats["avg"],
            "rss_max_kb": b_stats["max"],
            "rss_delta_kb": b_stats["delta"],
            "gaps": sample_gaps(evidence / "b" / "rss.txt"),
        },
    ]
    result = {
        "a_frames": str(rows[0]["frames"]),
        "b_frames": str(rows[1]["frames"]),
        "a_rss_avg_kb": str(a_stats["avg"]),
        "b_rss_avg_kb": str(b_stats["avg"]),
        "a_p95_ms": str(rows[0]["p95_ms"]),
        "b_p95_ms": str(rows[1]["p95_ms"]),
        "a_gaps": str(rows[0]["gaps"]),
        "b_gaps": str(rows[1]["gaps"]),
    }
    return rows, result


def render(rows: list[dict[str, object]]) -> str:
    lines = [
        "# Comparação B × A — spike M0-10",
        "",
        "| Variante | Duração (s) | Quadros | FPS médio | p50 (ms) | p95 (ms) | RSS min (KiB) | RSS médio (KiB) | RSS máx (KiB) | Δ RSS (KiB) | Amostras com gap >5s |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for row in rows:
        lines.append(
            "| {variant} | {seconds} | {frames} | {fps} | {p50_ms} | {p95_ms} | {rss_min_kb} | {rss_avg_kb} | {rss_max_kb} | {rss_delta_kb} | {gaps} |".format(
                **row
            )
        )
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("uso: m0_10_analyze.py <diretório-de-evidências>", file=sys.stderr)
        return 2
    evidence = Path(argv[1])
    rows, result = summarize(evidence)
    (evidence / "comparison.md").write_text(render(rows), encoding="utf-8")
    (evidence / "result.txt").write_text(
        "".join(f"{key}={value}\n" for key, value in result.items()), encoding="utf-8"
    )
    print(render(rows), end="")
    print("".join(f"{key}={value}\n" for key, value in result.items()), end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
