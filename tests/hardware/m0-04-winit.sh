#!/usr/bin/env bash
# Spike aninhado: abre GTK4/libadwaita e Qt6 e verifica xdg-shell e foco real.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-04/winit}"
BIN="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
mkdir -p "$EVIDENCE"

for command in gnome-text-editor kate; do
  command -v "$command" >/dev/null || {
    echo "dependência ausente: $command" >&2
    exit 1
  }
done
[[ -x "$BIN" ]] || {
  echo "binário ausente: $BIN (rode cargo build -p fw-compositor)" >&2
  exit 1
}
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o spike winit precisa de um compositor gráfico hospedeiro" >&2
  exit 1
}

LAUNCHER="$EVIDENCE/clients.sh"
cat > "$LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
export QT_QPA_PLATFORM=wayland
export WAYLAND_DEBUG=1

gnome-text-editor --new-window > "$FW_EVIDENCE_DIR/gnome-text-editor.log" 2>&1 &
gnome_pid=$!
sleep 2
kate -n > "$FW_EVIDENCE_DIR/kate.log" 2>&1 &
kate_pid=$!
printf 'gnome-text-editor=%s\nkate=%s\n' "$gnome_pid" "$kate_pid" > "$FW_EVIDENCE_DIR/client-pids.txt"
wait
EOF
chmod +x "$LAUNCHER"

setsid env FW_EVIDENCE_DIR="$EVIDENCE" \
  RUST_LOG=fw_compositor=debug,smithay=warn \
  "$BIN" --command "$LAUNCHER" > "$EVIDENCE/compositor.log" 2>&1 &
pid=$!
cleanup() {
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

mapped=0
identified=0
for _ in $(seq 1 30); do
  mapped=$(grep -c 'toplevel mapeado' "$EVIDENCE/compositor.log" || true)
  identified=$(grep -c 'app_id do toplevel alterado' "$EVIDENCE/compositor.log" || true)
  [[ "$mapped" -ge 2 && "$identified" -ge 2 ]] && break
  if ! kill -0 "$pid" 2>/dev/null; then
    echo "compositor encerrou antes de mapear os clientes" >&2
    cat "$EVIDENCE/compositor.log" >&2
    exit 1
  fi
  sleep 1
done
if [[ "$mapped" -lt 2 || "$identified" -lt 2 ]]; then
  echo "toplevels=$mapped app_ids=$identified após 30 s" >&2
  cat "$EVIDENCE/compositor.log" >&2
  exit 1
fi
sleep 3

plain="$EVIDENCE/compositor-plain.log"
sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$plain"
for app_id in org.gnome.TextEditor org.kde.kate; do
  grep 'app_id do toplevel alterado' "$plain" | grep -F "app_id=\"$app_id\"" >/dev/null || {
    echo "toplevel não identificado: $app_id" >&2
    grep 'app_id do toplevel alterado' "$plain" >&2 || true
    exit 1
  }
done
focus_changes=$(grep -c 'foco de teclado alterado' "$plain" || true)
[[ "$focus_changes" -ge 2 ]] || {
  echo "foco de teclado não acompanhou os dois mapeamentos" >&2
  exit 1
}
grep -Eq 'wl_keyboard#[0-9]+\.enter\(' "$EVIDENCE/gnome-text-editor.log" || {
  echo "GTK não recebeu wl_keyboard.enter" >&2
  exit 1
}
grep -Eq 'wl_keyboard#[0-9]+\.leave\(' "$EVIDENCE/gnome-text-editor.log" || {
  echo "GTK não recebeu wl_keyboard.leave ao mudar o foco para Qt" >&2
  exit 1
}
if grep -Eq 'wl_display#[0-9]+\.error\(' "$EVIDENCE/gnome-text-editor.log" "$EVIDENCE/kate.log"; then
  echo "erro de protocolo Wayland nos clientes" >&2
  exit 1
fi

{
  echo "toplevels=$mapped"
  echo "focus_changes=$focus_changes"
  echo "gtk_keyboard_enter_leave=ok"
  echo "apps=org.gnome.TextEditor,org.kde.kate"
} | tee "$EVIDENCE/result.txt"
