#!/usr/bin/env bash
# Spike M0-09: negociação CSD/SSD, geometria, estados e pedidos de clientes reais.
# Roda aninhado (winit), sem DRM/TTY. A instrumentação é opt-in por FW_CSD_SPIKE=1.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-09/csd-ssd}"
BIN="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
ANALYZER="$ROOT/scripts/lib/m0_09_analyze.py"
CONTROL="$EVIDENCE/control.sock"

mkdir -p "$EVIDENCE"
# O socket de controle exige diretório 0700 pertencente ao usuário.
chmod 700 "$EVIDENCE"
for command in gnome-text-editor evince kate google-chrome python3; do
  if ! command -v "$command" >/dev/null; then
    echo "pré-requisito ausente: $command (marque a linha da matriz como não testada)" >&2
    exit 77
  fi
done
[[ -x "$BIN" ]] || {
  echo "binário ausente: $BIN (rode cargo build -p fw-compositor)" >&2
  exit 1
}
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o spike winit precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}

LAUNCHER="$EVIDENCE/launch-apps.sh"
cat > "$LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
cd "$FW_EVIDENCE_DIR"
pids=()
cleanup() {
  for pid in "${pids[@]}"; do kill -TERM "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM
launch() {
  local name="$1"; shift
  "$@" > "$FW_EVIDENCE_DIR/$name.log" 2>&1 &
  pids+=("$!")
  printf '%s\n' "$!" >> "$FW_EVIDENCE_DIR/client-pids.txt"
}
launch gnome-text-editor env WAYLAND_DEBUG=1 GDK_BACKEND=wayland gnome-text-editor --new-window
sleep 2
launch evince env WAYLAND_DEBUG=1 GDK_BACKEND=wayland evince
sleep 2
launch kate env WAYLAND_DEBUG=1 QT_QPA_PLATFORM=wayland kate -n
sleep 2
launch google-chrome env WAYLAND_DEBUG=1 google-chrome \
  --ozone-platform=wayland --no-first-run --no-default-browser-check \
  --disable-features=Translate --user-data-dir="$FW_EVIDENCE_DIR/chrome-profile" \
  about:blank
while [[ ! -f "$FW_EVIDENCE_DIR/finish" ]]; do sleep 0.2; done
EOF
chmod +x "$LAUNCHER"

rm -f "$EVIDENCE/finish" "$EVIDENCE/client-pids.txt" "$CONTROL"
setsid env FW_EVIDENCE_DIR="$EVIDENCE" FW_CSD_SPIKE=1 \
  RUST_LOG=fw_compositor=info,smithay=warn \
  "$BIN" --control-socket "$CONTROL" --command "$LAUNCHER" \
  > "$EVIDENCE/compositor.log" 2>&1 &
pid=$!
cleanup() {
  touch "$EVIDENCE/finish"
  kill -TERM -- "-$pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

send() {
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$CONTROL" "$@"
  sleep 0.3
}
plain() {
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"
}
wait_app() {
  local app_id="$1"
  for _ in $(seq 1 60); do
    plain
    if grep -qF "app_id=\"$app_id\"" "$EVIDENCE/compositor-plain.log" || \
       grep -qF "app_id=$app_id" "$EVIDENCE/compositor-plain.log"; then
      return 0
    fi
    kill -0 "$pid" 2>/dev/null || return 1
    sleep 1
  done
  return 1
}

index=0
for app in org.gnome.TextEditor org.gnome.Evince org.kde.kate google-chrome; do
  wait_app "$app" || {
    echo "app não mapeado: $app" >&2
    tail -40 "$EVIDENCE/compositor.log" >&2
    exit 1
  }
  # O app_id é publicado logo após o mapeamento; espera o event loop absorver
  # o novo toplevel antes de mirar os comandos nele.
  sleep 1
  # Estados enviados no configure: maximizado, tiled e volta ao normal.
  send state maximize
  send state tile-left
  send state none
  # Pedidos do cliente: arrasto da própria decoração (CSD) e menu de contexto.
  x=$((32 + index * 32 + 100))
  y=$((32 + index * 32 + 20))
  send pointer "$x" "$y"
  send button press
  send pointer "$((x + 40))" "$((y + 6))"
  send button release
  send button right press
  send button right release
  index=$((index + 1))
done

sleep 2
touch "$EVIDENCE/finish"
sleep 1
python3 "$ANALYZER" "$EVIDENCE" > "$EVIDENCE/analyzer.txt"

declare -A result
while IFS='=' read -r key value; do
  [[ -n "$key" ]] && result["$key"]="$value"
done < "$EVIDENCE/result.txt"

[[ "${result[apps]:-0}" -ge 4 ]] || {
  echo "menos de quatro apps mapeados: ${result[apps]:-0}" >&2
  exit 1
}
[[ "${result[decoration_xdg]:-0}" -ge 1 ]] || {
  echo "nenhum cliente negociou zxdg_decoration_manager_v1" >&2
  exit 1
}
[[ "${result[geometry]:-0}" -ge 1 ]] || {
  echo "nenhum cliente chamou xdg_surface.set_window_geometry" >&2
  exit 1
}
[[ "${result[states]:-}" == *maximized* && "${result[states]:-}" == *tiled_left* ]] || {
  echo "estados maximizado/tiled não chegaram no configure: ${result[states]:-}" >&2
  exit 1
}
[[ "${result[protocol_errors]:-0}" -eq 0 ]] || {
  echo "erros de protocolo Wayland nos clientes: ${result[protocol_errors]}" >&2
  exit 1
}

{
  echo "spike_csd_ssd=ok"
  echo "apps=${result[apps]}"
  echo "decoration_xdg=${result[decoration_xdg]}"
  echo "decoration_kde=${result[decoration_kde]}"
  echo "geometry=${result[geometry]}"
  echo "states=${result[states]}"
  echo "requests=${result[requests]}"
} | tee "$EVIDENCE/success.txt"
