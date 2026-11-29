#!/usr/bin/env bash
# M1-06: negociação de decoração com GTK4/libadwaita e Qt6 + snapshot no SDK.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-06/decorations}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
mkdir -p "$EVIDENCE/bundle"
chmod 700 "$EVIDENCE" "$EVIDENCE/bundle"
for command in gnome-text-editor kate; do
  command -v "$command" >/dev/null || { echo "app ausente: $command" >&2; exit 77; }
done
for binary in "$COMPOSITOR" "$HOST"; do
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
  window.fw = {
    send(message) { window.webkit.messageHandlers.fw.postMessage(JSON.stringify(message)); },
    receive(message) {
      if (message && message.type === 'snapshot') {
        document.title = 'fw-decoration ' + (message.windows || [])
          .map((w) => w.appId + ':' + w.decorations).join(',');
      }
    },
    command(command, id = 1) { this.send({ type: 'command', id: id, command: command }); }
  };
</script>
</body></html>
EOF
printf '{"backend":"winit","decorations":"auto","control_socket":"%s/control.sock"}\n' "$EVIDENCE_ABS" > "$EVIDENCE/config.json"
cat > "$EVIDENCE/launch.sh" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
export QT_QPA_PLATFORM=wayland
gnome-text-editor --new-window > "$FW_EVIDENCE_DIR/gnome.log" 2>&1 &
sleep 2
kate -n > "$FW_EVIDENCE_DIR/kate.log" 2>&1 &
wait
EOF
chmod +x "$EVIDENCE/launch.sh"

rm -f "$EVIDENCE"/{compositor.log,result.txt}
setsid env \
  RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
  FW_EVIDENCE_DIR="$EVIDENCE_ABS" FW_SHELL_HOST_BIN="$HOST" \
  FW_SHELL_BUNDLE="$EVIDENCE_ABS/bundle" \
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
for _ in $(seq 1 120); do
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"
  if grep -q 'fw-decoration org.gnome.TextEditor:client' "$EVIDENCE/compositor-plain.log" &&
     grep -q 'fw-decoration .*org.kde.kate:server' "$EVIDENCE/compositor-plain.log"; then
    ready=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.25
done
[[ "$ready" -eq 1 ]] || {
  echo "decorações não chegaram ao snapshot do SDK" >&2
  grep -E 'título da página|decoração|mapeado' "$EVIDENCE/compositor-plain.log" | tail -30 >&2
  exit 1
}
grep -q 'app_id="org.kde.kate"' "$EVIDENCE/compositor-plain.log" || {
  echo "kate não foi mapeado" >&2
  exit 1
}
! grep -q 'wl_display.*error' "$EVIDENCE/gnome.log" "$EVIDENCE/kate.log" || {
  echo "erro de protocolo nos clientes" >&2
  exit 1
}
{
  echo "gnome_decorations=client"
  echo "qt_decorations=server"
  echo "sdk_snapshot=ok"
} | tee "$EVIDENCE/result.txt"
