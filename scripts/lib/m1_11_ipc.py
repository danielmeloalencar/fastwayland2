#!/usr/bin/env python3
"""Cliente IPC SEQPACKET do compositor para evidência do Gate G1 (M1-11).

Uso:
  m1_11_ipc.py snapshot <socket>          # imprime o snapshot JSON recebido
  m1_11_ipc.py send <socket> <json>       # envia um pacote (ex.: comando raise)

O compositor envia um snapshot completo ao aceitar a conexão; é o mesmo
caminho que o fw-shell-host usa, sem instrumentação extra no runtime.
"""
import json
import socket
import sys


def connect(path: str) -> socket.socket:
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    sock.settimeout(5)
    sock.connect(path)
    return sock


def read_snapshot(sock: socket.socket):
    for _ in range(256):
        data = sock.recv(1 << 20)
        if not data:
            break
        try:
            message = json.loads(data)
        except ValueError:
            continue
        if message.get("type") == "snapshot":
            return message
    return None


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    mode, path = sys.argv[1], sys.argv[2]
    sock = connect(path)
    if mode == "snapshot":
        snapshot = read_snapshot(sock)
        if snapshot is None:
            print("snapshot não recebido", file=sys.stderr)
            return 1
        json.dump(snapshot, sys.stdout)
        print()
        return 0
    if mode == "send" and len(sys.argv) == 4:
        sock.send(sys.argv[3].encode())
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())