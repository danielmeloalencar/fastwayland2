#!/usr/bin/env python3
"""Lê/altera o modo de teclado do console (KDSKBMODE) para o M0-08.

Uso:
  m0-08-kbdmode.py get
  m0-08-kbdmode.py off
  m0-08-kbdmode.py set <modo>

K_OFF impede que o console do kernel processe as teclas enquanto o compositor
estiver no VT, evitando que Ctrl+Alt+Shift+Esc seja interpretado pelo logind
como Secure Attention Key (SAK) e inicie o GDM. Exige root.
"""

import ctypes
import fcntl
import sys

KDGKBMODE = 0x4B44
KDSKBMODE = 0x4B45
K_OFF = 0x04

LIBC = ctypes.CDLL(None, use_errno=True)
LIBC.ioctl.restype = ctypes.c_int
LIBC.ioctl.argtypes = [ctypes.c_int, ctypes.c_ulong, ctypes.c_void_p]


def call(fd, request, value=None):
    if value is None:
        # KDGKBMODE escreve o modo no endereço passado.
        result = ctypes.c_int()
        argument = ctypes.byref(result)
    else:
        # KDSKBMODE recebe o modo POR VALOR no registro arg; passar &value
        # faz o kernel ver um endereço como modo e retornar EINVAL.
        result = ctypes.c_int(value)
        argument = ctypes.c_void_p(value)
    if LIBC.ioctl(fd, request, argument) < 0:
        errno = ctypes.get_errno()
        raise OSError(errno, f"ioctl 0x{request:04x} falhou")
    return result.value


def main():
    if len(sys.argv) not in (2, 3):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    action = sys.argv[1]
    with open("/dev/tty0", "r+b", buffering=0) as console:
        fd = console.fileno()
        if action == "get":
            print(call(fd, KDGKBMODE))
            return 0
        if action == "off":
            call(fd, KDSKBMODE, K_OFF)
            print("kbd_mode=off")
            return 0
        if action == "set" and len(sys.argv) == 3:
            call(fd, KDSKBMODE, int(sys.argv[2]))
            print(f"kbd_mode={sys.argv[2]}")
            return 0
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
