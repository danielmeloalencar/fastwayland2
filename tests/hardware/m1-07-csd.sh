#!/usr/bin/env bash
# M1-07: window geometry/insets CSD, grabs de move/resize, window-menu e
# pedidos de estado chegando ao host (ponte fw.receive do SDK).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-07/csd}"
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
# Sockets de execução anterior não têm listener: o cleanup mata o grupo
# de processos ao sair. Sem limpeza o bind falha na reexecução.
rm -f "$EVIDENCE_ABS/ipc.sock" "$EVIDENCE_ABS/control.sock"
cat > "$EVIDENCE/bundle/index.html" <<'EOF'
<!doctype html>
<html lang="pt-BR"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>html,body{margin:0;background:transparent}</style></head><body>
<script>
  const events = [];
  let geom = "", insets = "";
  window.fw = {
    send(message) { window.webkit.messageHandlers.fw.postMessage(JSON.stringify(message)); },
    receive(message) {
      if (message.type === 'snapshot') {
        const windows = message.windows || [];
        const w = windows[0];
        if (w) {
          geom = 'geom=' + [w.geometry.x, w.geometry.y, w.geometry.width, w.geometry.height].join(',');
          const i = w.bufferInsets || {};
          insets = 'insets=' + [i.left, i.top, i.right, i.bottom].join('/');
        }
        window.fw.send({ type: 'holes', output_id: 'output-0',
          regions: windows.map((entry) => entry.geometry), mirror: [] });
      } else if (message.type === 'event') {
        if (message.event === 'grab') {
          events.push('grab:' + message.phase + ':' + message.kind +
            (message.edge ? ':' + message.edge : ''));
        } else if (message.event === 'windowMenu') {
          events.push('menu:' + message.at.x + ',' + message.at.y);
        } else if (message.event === 'windowRequest') {
          events.push('request:' + message.request.kind);
        }
      }
      document.title = 'fw-csd ' + geom + ' ' + insets + ' ' + events.join(' ');
    }
  };
</script>
</body></html>
EOF
printf '{"backend":"winit","decorations":"auto","control_socket":"%s/control.sock"}\n' "$EVIDENCE_ABS" > "$EVIDENCE/config.json"
cat > "$EVIDENCE/launch.sh" <<'EOF'
#!/usr/bin/env bash
set -u
exec "$FW_TESTCLIENT_BIN" --csd 2>&1
EOF
chmod +x "$EVIDENCE/launch.sh"

rm -f "$EVIDENCE"/{compositor.log,compositor-plain.log,result.txt}
ctl() { python3 "$ROOT/scripts/lib/m0_09_control.py" "$EVIDENCE_ABS/control.sock" "$@"; }
plain() { sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"; }

setsid env \
  RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
  FW_CSD_SPIKE=1 \
  FW_EVIDENCE_DIR="$EVIDENCE_ABS" FW_SHELL_HOST_BIN="$HOST" \
  FW_TESTCLIENT_BIN="$CLIENT" \
  FW_SHELL_BUNDLE="$EVIDENCE_ABS/bundle" \
  FW_COMPOSITOR_IPC_SOCKET="$EVIDENCE_ABS/ipc.sock" \
  "$COMPOSITOR" --config "$EVIDENCE/config.json" --command "$EVIDENCE/launch.sh" \
  > "$EVIDENCE/compositor.log" 2>&1 &
pid=$!
cleanup() {
  ctl stop 2>/dev/null || true
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

ready=0
for _ in $(seq 1 120); do
  plain
  if grep -q 'app_id="dev.fast_wayland.TestA"' "$EVIDENCE/compositor-plain.log" &&
     grep -q 'fw-csd geom=120,140,320,230 insets=20/15/20/15' "$EVIDENCE/compositor-plain.log"; then
    ready=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.25
done
[[ "$ready" -eq 1 ]] || {
  echo "geometry/insets do cliente não chegaram ao shell" >&2
  grep -E 'título da página|app_id|snapshot' "$EVIDENCE/compositor-plain.log" | tail -30 >&2
  exit 1
}

# move: clique na moldura CSD, arrasto e soltura
ctl pointer 200 180; sleep 0.3
ctl button left press; sleep 0.7
ctl pointer 260 220; sleep 0.3
ctl button left release; sleep 0.5
# resize: aresta inferior direita
ctl pointer 260 220; sleep 0.4
ctl button left press; sleep 0.7
ctl pointer 300 250; sleep 0.3
ctl button left release; sleep 0.5
# menu de janela
ctl pointer 300 250; sleep 0.3
ctl button left press; sleep 0.15
ctl button left release; sleep 0.4
# maximize / unmaximize / fullscreen / unfullscreen / minimize
for _ in 1 2 3 4 5; do
  ctl pointer 250 200; sleep 0.2
  ctl button left press; sleep 0.6
  ctl button left release; sleep 0.5
done
sleep 0.5
plain

fail=0
for needle in \
  'phase: Start' 'phase: Move' 'phase: End' \
  'kind: Resize' 'edge: Some(BottomRight)' \
  'WindowMenu {' 'request: Maximize' 'request: Unmaximize' \
  'request: Fullscreen' 'request: Unfullscreen' 'request: Minimize'; do
  grep -q "$needle" "$EVIDENCE/compositor-plain.log" || { echo "falta: $needle" >&2; fail=1; }
done
grep -q 'grab:start:move' "$EVIDENCE/compositor-plain.log" || { echo "falta evento grab:start no shell" >&2; fail=1; }
grep -q 'grab:move:resize:bottom-right' "$EVIDENCE/compositor-plain.log" || { echo "falta evento grab:move no shell" >&2; fail=1; }
grep -q 'request:minimize' "$EVIDENCE/compositor-plain.log" || { echo "falta evento request no shell" >&2; fail=1; }
grep -q 'geom=180,180,320,230' "$EVIDENCE/compositor-plain.log" || { echo "janela não moveu" >&2; fail=1; }
grep -q 'resize de cliente aplicado width=360 height=260' "$EVIDENCE/compositor-plain.log" || { echo "configure de resize não enviado" >&2; fail=1; }
[[ "$fail" -eq 0 ]] || { tail -60 "$EVIDENCE/compositor-plain.log" >&2; exit 1; }

{
  echo "csd_geometry=ok"
  echo "csd_insets=20/15/20/15"
  echo "grab_move=ok"
  echo "grab_resize=ok"
  echo "window_menu=ok"
  echo "state_requests=ok"
  echo "events_in_shell=ok"
} | tee "$EVIDENCE/result.txt"
