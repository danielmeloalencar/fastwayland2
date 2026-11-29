#!/usr/bin/env bash
# M1-01: CLI de produção, configuração e subida do backend winit.
# O backend DRM já foi provado em M0-08; sem TTY/libseat este caso registra
# SKIP parcial em vez de fingir cobertura de hardware.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-01/backends}"
BIN="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
mkdir -p "$EVIDENCE"
chmod 700 "$EVIDENCE"
[[ -x "$BIN" ]] || {
  echo "binário ausente: $BIN (rode cargo build -p fw-compositor)" >&2
  exit 1
}
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o smoke winit precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}

EVIDENCE_ABS="$(cd "$EVIDENCE" && pwd)"
"$BIN" --help > "$EVIDENCE/help.txt"
grep -q -- '--config' "$EVIDENCE/help.txt"
grep -q -- '--backend' "$EVIDENCE/help.txt"

printf '{"backend":"winit","seat_name":"m1-seat","keyboard_repeat":{"delay":275,"rate":33},"control_socket":"%s/control.sock"}\n' \
  "$EVIDENCE_ABS" > "$EVIDENCE/config.json"

if "$BIN" --config "$EVIDENCE_ABS/config-ausente.json" > "$EVIDENCE/missing.log" 2>&1; then
  echo "--config ausente deveria falhar antes de iniciar" >&2
  exit 1
fi
grep -q 'config-ausente.json' "$EVIDENCE/missing.log"

printf '{"backend":"desconhecido"}\n' > "$EVIDENCE/config-invalida.json"
if "$BIN" --config "$EVIDENCE_ABS/config-invalida.json" > "$EVIDENCE/invalid.log" 2>&1; then
  echo "config inválida deveria falhar" >&2
  exit 1
fi
grep -qi 'configuração inválida' "$EVIDENCE/invalid.log"

setsid env RUST_LOG=fw_compositor=info,smithay=warn \
  "$BIN" --config "$EVIDENCE/config.json" > "$EVIDENCE/compositor.log" 2>&1 &
pid=$!
cleanup() {
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

ready=0
for _ in $(seq 1 30); do
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"
  if grep -q 'compositor winit pronto' "$EVIDENCE/compositor-plain.log"; then
    ready=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 1
done
[[ "$ready" -eq 1 ]] || {
  echo "backend winit não subiu" >&2
  cat "$EVIDENCE/compositor.log" >&2
  exit 1
}
grep -q 'configuração do compositor carregada backend=Winit seat=m1-seat' "$EVIDENCE/compositor-plain.log" || {
  echo "configuração não foi aplicada" >&2
  exit 1
}
python3 "$ROOT/scripts/lib/m0_09_control.py" "$EVIDENCE_ABS/control.sock" stop
sleep 1

{
  echo "help=ok"
  echo "config_validation=ok"
  echo "winit_backend=ok"
  if [[ "${FW_M1_01_DRM:-0}" == "1" && -t 0 ]]; then
    echo "drm_backend=opt_in_necessario"
  else
    echo "drm_backend=skip_sem_tty (coberto por M0-08)"
  fi
} | tee "$EVIDENCE/result.txt"
