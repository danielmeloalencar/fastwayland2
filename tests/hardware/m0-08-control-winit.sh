#!/usr/bin/env bash
# Regressão aninhada da seleção de backend e do controle remoto; não é evidência DRM.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-08/control-winit}"
if [[ -n "${FW_SUITE_TEST_NAME:-}" ]]; then
  EVIDENCE="$EVIDENCE/${FW_SUITE_TEST_NAME%.sh}"
fi
BIN="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
CLIENT="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
mkdir -p "$EVIDENCE"
chmod 0700 "$EVIDENCE"

command -v socat >/dev/null || { echo "dependência ausente: socat" >&2; exit 1; }
[[ -x "$BIN" && -x "$CLIENT" ]] || { echo "binários do compositor/cliente ausentes" >&2; exit 1; }
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o teste de controle winit precisa de um compositor hospedeiro" >&2
  exit 1
}

CONTROL="$EVIDENCE/control.sock"
LOG="$EVIDENCE/compositor.log"
rm -f "$CONTROL"
setsid env RUST_LOG=fw_compositor=debug,smithay=warn \
  "$BIN" --backend winit --control-socket "$CONTROL" \
  --command "$CLIENT" --solid >"$LOG" 2>&1 &
pid=$!
cleanup() {
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

ready=0
for _ in $(seq 1 100); do
  if [[ -S "$CONTROL" ]] && grep -q 'primeiro quadro do cliente confirmado pelo compositor' "$LOG"; then
    ready=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.1
done
if [[ "$ready" -ne 1 ]]; then
  echo "compositor/cliente não ficaram prontos" >&2
  cat "$LOG" >&2
  exit 1
fi

mode=$(stat -c '%a' "$CONTROL")
[[ "$mode" == "600" ]] || { echo "permissão insegura do socket: $mode" >&2; exit 1; }
printf 'stop\n' | socat - "UNIX-SENDTO:$CONTROL"

status=''
for _ in $(seq 1 100); do
  if ! kill -0 "$pid" 2>/dev/null; then
    set +e
    wait "$pid"
    status=$?
    set -e
    break
  fi
  sleep 0.1
done
[[ -n "$status" ]] || { echo "compositor não encerrou pelo controle remoto" >&2; exit 1; }
[[ "$status" -eq 0 ]] || { echo "saída remota retornou $status" >&2; cat "$LOG" >&2; exit 1; }
grep -q 'encerramento remoto solicitado pelo socket de controle' "$LOG"
grep -q 'compositor encerrado' "$LOG"

{
  echo "backend=winit"
  echo "socket_mode=$mode"
  echo "remote_control=ok"
  echo "exit_status=$status"
  echo "scope=regressão aninhada; sem evidência DRM/libinput físico"
} | tee "$EVIDENCE/result.txt"
