#!/usr/bin/env bash
# M1-08: keymaps US/ABNT2, repeat, cursor-shape e teclas repassadas ao cliente.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-08/seat}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
CLIENT="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
mkdir -p "$EVIDENCE/bundle"
chmod 700 "$EVIDENCE" "$EVIDENCE/bundle"
for binary in "$COMPOSITOR" "$HOST" "$CLIENT"; do
  [[ -x "$binary" ]] || { echo "binário ausente: $binary" >&2; exit 1; }
done
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o teste aninhado precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}

EVIDENCE_ABS="$(cd "$EVIDENCE" && pwd)"
printf '<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src '"'"'none'"'"'"></head><body></body></html>\n' > "$EVIDENCE/bundle/index.html"

run_case() {
  local keymap="$1"
  local expected="$2"
  local dir="$EVIDENCE_ABS/$keymap"
  mkdir -p "$dir/bundle"
  chmod 700 "$dir"
  cp "$EVIDENCE/bundle/index.html" "$dir/bundle/index.html"
  printf '{"backend":"winit","keymap":"%s","keyboard_repeat":{"delay":275,"rate":33},"control_socket":"%s/control.sock"}\n' "$keymap" "$dir" > "$dir/config.json"
  cat > "$dir/launch.sh" <<'EOF'
#!/usr/bin/env bash
exec "$FW_TESTCLIENT_BIN" --input 2>&1
EOF
  chmod +x "$dir/launch.sh"
  setsid env \
    RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
    FW_CSD_SPIKE=1 FW_EVIDENCE_DIR="$dir" FW_SHELL_HOST_BIN="$HOST" \
    FW_TESTCLIENT_BIN="$CLIENT" FW_SHELL_BUNDLE="$dir/bundle" \
    FW_COMPOSITOR_IPC_SOCKET="$dir/ipc.sock" \
    "$COMPOSITOR" --config "$dir/config.json" --command "$dir/launch.sh" \
    > "$dir/compositor.log" 2>&1 &
  local pid=$!
  for _ in $(seq 1 120); do
    [[ -S "$dir/control.sock" ]] && break
    sleep 0.25
  done
  sleep 2
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$dir/control.sock" pointer 200 180 || true
  sleep 0.4
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$dir/control.sock" button left press || true
  sleep 0.3
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$dir/control.sock" button left release || true
  sleep 0.4
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$dir/control.sock" key 30 press || true
  sleep 0.5
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$dir/control.sock" key 30 release || true
  sleep 0.5
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$dir/control.sock" stop 2>/dev/null || true
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$dir/compositor.log" > "$dir/compositor-plain.log"
  local fail=0
  grep -q "input: keymap=$expected" "$dir/compositor-plain.log" || { echo "$keymap: keymap errado" >&2; fail=1; }
  grep -q 'input: cursor_shape_manager disponível' "$dir/compositor-plain.log" || { echo "$keymap: sem cursor-shape" >&2; fail=1; }
  grep -q 'input: cursor_shape definido' "$dir/compositor-plain.log" || { echo "$keymap: cliente não pediu shape" >&2; fail=1; }
  grep -q 'forma do cursor do cliente' "$dir/compositor-plain.log" || { echo "$keymap: compositor não recebeu shape" >&2; fail=1; }
  grep -q 'input: key .*Value(Pressed)' "$dir/compositor-plain.log" || { echo "$keymap: tecla não chegou ao cliente" >&2; fail=1; }
  grep -q 'tecla repassada ao cliente' "$dir/compositor-plain.log" || { echo "$keymap: tecla não foi repassada" >&2; fail=1; }
  [[ "$fail" -eq 0 ]] || { tail -30 "$dir/compositor-plain.log" >&2; return 1; }
  echo "$keymap: keymap=$expected cursor_shape=ok key=ok"
}

rm -f "$EVIDENCE"/result.txt
run_case us us
run_case abnt2 abnt2
{
  echo "keymap_us=ok"
  echo "keymap_abnt2=ok"
  echo "cursor_shape=ok"
  echo "key_delivery=ok"
  echo "repeat_config=275/33"
} | tee "$EVIDENCE/result.txt"
