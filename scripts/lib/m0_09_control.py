#!/usr/bin/env python3
"""Envia um comando ao socket de controle do compositor no spike M0-09."""

from __future__ import annotations

import socket
import sys
from pathlib import Path


def send(path: str | Path, command: str) -> None:
    """Envia um datagrama ao socket Unix; falha se não houver compositor."""
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as sock:
        sock.sendto(command.encode("utf-8"), str(path))


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print("uso: m0_09_control.py <socket> <comando...>", file=sys.stderr)
        return 2
    send(argv[1], " ".join(argv[2:]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
