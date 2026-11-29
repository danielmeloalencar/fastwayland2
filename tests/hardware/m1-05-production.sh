#!/usr/bin/env bash
# M1-05: buracos e transação de geometria pelo caminho de produção (fw-ipc v1).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-05/production}"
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
cat > "$EVIDENCE/bundle/index.html" <<'EOF'
<!doctype html>
<html lang="pt-BR"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>html,body{margin:0;background:transparent}</style></head><body>
<script>
  const send = (message) => window.webkit.messageHandlers.fw.postMessage(JSON.stringify(message));
  const serial = 12;
  send({ type: "holes", output_id: "output-0",
    regions: [{ x: 0, y: 0, width: 100, height: 100 }], mirror: [] });
  send({ type: "command", id: serial, command: {
    type: "setGeometry", serial: serial,
    window: "dev.fast_wayland.TestSolid",
    rect: { x: 120, y: 140, width: 360, height: 260 } } });
  requestAnimationFrame(() => send({ type: "command", id: serial, command: { type: "ack", serial: serial } }));
</script>
</body></html>
EOF
printf '{"backend":"winit","control_socket":"%s/control.sock"}\n' "$EVIDENCE_ABS" > "$EVIDENCE/config.json"
cat > "$EVIDENCE/launch.sh" <<'EOF'
#!/usr/bin/env bash
set -u
"$FW_TESTCLIENT_BIN" --solid > "$FW_EVIDENCE_DIR/client.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/client.pid"
wait
EOF
chmod +x "$EVIDENCE/launch.sh"

rm -f "$EVIDENCE"/{compositor.log,result.txt,client.pid}
setsid env \
  RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
  FW_EVIDENCE_DIR="$EVIDENCE_ABS" FW_TESTCLIENT_BIN="$CLIENT" \
  FW_SHELL_HOST_BIN="$HOST" FW_SHELL_BUNDLE="$EVIDENCE_ABS/bundle" \
  FW_COMPOSITOR_IPC_SOCKET="$EVIDENCE_ABS/ipc.sock" \
  "$COMPOSITOR" --config "$EVIDENCE/config.json" --command "$EVIDENCE/launch.sh" \
  > "$EVIDENCE/compositor.log" 2>&1 &
pid=$!
cleanup() {
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$EVIDENCE_ABS/control.sock" stop 2>/dev/null || true
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

ready=0
for _ in $(seq 1 80); do
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"
  holes=$(grep -c 'buracos do shell atualizados' "$EVIDENCE/compositor-plain.log" || true)
  applied=$(grep -c 'geometria aplicada no commit do shell' "$EVIDENCE/compositor-plain.log" || true)
  [[ "$holes" -ge 1 && "$applied" -ge 1 ]] && { ready=1; break; }
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.25
done
[[ "$ready" -eq 1 ]] || {
  echo "buracos ou geometria de produção não chegaram ao compositor" >&2
  tail -50 "$EVIDENCE/compositor.log" >&2
  exit 1
}
kill -0 "$(cat "$EVIDENCE/client.pid")" 2>/dev/null || {
  echo "cliente morreu durante a transação" >&2
  exit 1
}
! grep -q 'wl_display.*error' "$EVIDENCE/client.log" || {
  echo "erro de protocolo no cliente" >&2
  exit 1
}
{
  echo "holes_production=ok"
  echo "geometry_production=ok"
  echo "client_survived=ok"
} | tee "$EVIDENCE/result.txt"
