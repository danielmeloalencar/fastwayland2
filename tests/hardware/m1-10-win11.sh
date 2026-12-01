#!/usr/bin/env bash
# M1-10: o exemplo win11 (bundle fw:// gerado do north-star) roda aninhado com
# GNOME/libadwaita, Qt e GTK3 e recebe o snapshot do compositor.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-10/win11}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
BUNDLE="$ROOT/examples/win11/bundle"
mkdir -p "$EVIDENCE"
chmod 700 "$EVIDENCE"
[[ -x "$COMPOSITOR" && -x "$HOST" ]] || { echo "binário ausente" >&2; exit 1; }
[[ -f "$BUNDLE/index.html" ]] || {
  echo "bundle do win11 ausente; rode pnpm --filter @fast-wayland/win11 build" >&2
  exit 77
}
for command in gnome-text-editor kate evince; do
  command -v "$command" >/dev/null || { echo "app ausente: $command" >&2; exit 77; }
done
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o teste aninhado precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}

EVIDENCE_ABS="$(cd "$EVIDENCE" && pwd)"
# Sockets de execução anterior não têm listener: o cleanup mata o grupo
# de processos ao sair. Sem limpeza o bind falha na reexecução.
rm -f "$EVIDENCE_ABS/ipc.sock" "$EVIDENCE_ABS/control.sock"
printf '{"backend":"winit","decorations":"auto","control_socket":"%s/control.sock"}\n' "$EVIDENCE_ABS" > "$EVIDENCE/config.json"
cat > "$EVIDENCE/launch.sh" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
export QT_QPA_PLATFORM=wayland
gnome-text-editor --new-window > "$FW_EVIDENCE_DIR/gnome.log" 2>&1 &
sleep 2
kate -n > "$FW_EVIDENCE_DIR/kate.log" 2>&1 &
sleep 2
evince > "$FW_EVIDENCE_DIR/evince.log" 2>&1 &
wait
EOF
chmod +x "$EVIDENCE/launch.sh"

rm -f "$EVIDENCE"/{compositor.log,compositor-plain.log,result.txt}
setsid env \
  RUST_LOG=fw_compositor=info,fw_compositor::geometry=debug,fw_shell_host=info,smithay=warn \
  FW_EVIDENCE_DIR="$EVIDENCE_ABS" FW_SHELL_HOST_BIN="$HOST" \
  FW_SHELL_BUNDLE="$BUNDLE" \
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
for _ in $(seq 1 160); do
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"
  if grep -q 'título da página do shell title=fast-wayland win11-style ready windows=3' "$EVIDENCE/compositor-plain.log" &&
     grep -q 'app_id="org.gnome.TextEditor"' "$EVIDENCE/compositor-plain.log" &&
     grep -q 'app_id="org.kde.kate"' "$EVIDENCE/compositor-plain.log" &&
     grep -q 'app_id="org.gnome.Evince"' "$EVIDENCE/compositor-plain.log"; then
    ready=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.25
done
[[ "$ready" -eq 1 ]] || {
  echo "bundle ou apps não carregaram" >&2
  grep -E 'título da página|app_id|bundle|error' "$EVIDENCE/compositor-plain.log" | tail -30 >&2
  exit 1
}
grep -q 'fw-decoration\|fw-csd' "$EVIDENCE/compositor-plain.log" || true
! grep -q 'wl_display.*error' "$EVIDENCE/gnome.log" "$EVIDENCE/kate.log" "$EVIDENCE/evince.log" || {
  echo "erro de protocolo nos clientes" >&2
  exit 1
}
{
  echo "bundle=fw://shell/index.html"
  echo "apps=gnome-text-editor,kate,evince"
  echo "shell_page=ok"
} | tee "$EVIDENCE/result.txt"
