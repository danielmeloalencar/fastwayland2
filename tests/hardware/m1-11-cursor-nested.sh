#!/usr/bin/env bash
# M1-11 (Gate G1) — regressão aninhada do CURSOR DO PONTEIRO.
#
# No DRM não existe cursor do sistema: o compositor é o único que pode
# desenhá-lo (defeito reportado no G1: ponteiro invisível na sessão DRM). O
# caminho de desenho é o mesmo nos dois backends (`scene::pointer_cursor_element`);
# no aninhado ele é opt-in por `FW_COMPOSITOR_DRAW_CURSOR=1`, porque lá o
# hospedeiro já desenha o seu — e o cursor do hospedeiro não entra no
# framebuffer da janela, logo não serviria de evidência.
#
# Sem shell e sem clientes, o quadro é só a cor de limpeza escura do backend:
# o único pixel claro do framebuffer é o sprite do tema XCursor. Isso torna a
# detecção determinística e ainda confere o hotspot (o sprite começa no ponto
# do ponteiro, não deslocado).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-11/cursor-nested}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
RUN="$EVIDENCE/${FW_SUITE_TEST_NAME:-m1-11-cursor-nested}"
mkdir -p "$RUN/caps"
chmod 700 "$RUN"
[[ -x "$COMPOSITOR" ]] || { echo "binário ausente: $COMPOSITOR" >&2; exit 1; }
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "precisa de um compositor gráfico hospedeiro (aninhado)" >&2
  exit 77
}
THEME_DIR="${XCURSOR_THEME_DIR:-/usr/share/icons/Adwaita/cursors}"
[[ -d "$THEME_DIR" ]] || { echo "tema XCursor ausente: $THEME_DIR" >&2; exit 77; }
[[ -f "$ROOT/scripts/lib/m0_09_control.py" ]] || { echo "driver de controle ausente" >&2; exit 1; }

printf '{"backend":"winit","decorations":"auto","control_socket":"%s/control.sock"}\n' "$RUN" \
  > "$RUN/config.json"
rm -f "$RUN/ipc.sock" "$RUN/control.sock"
setsid env \
  RUST_LOG=fw_compositor=info \
  FW_CSD_SPIKE=1 \
  FW_COMPOSITOR_IGNORE_REAL_INPUT=1 \
  FW_COMPOSITOR_DRAW_CURSOR=1 \
  FW_COMPOSITOR_IPC_SOCKET="$RUN/ipc.sock" \
  FW_COMPOSITOR_CAPTURE_SERIES="$RUN/caps" \
  FW_COMPOSITOR_CAPTURE_SERIES_EVERY=30 \
  FW_COMPOSITOR_CAPTURE_SERIES_MAX=400 \
  "$COMPOSITOR" --config "$RUN/config.json" --command "sleep 40" \
  > "$RUN/compositor.log" 2>&1 &
SESSION_PID=$!
POSITIONS=("640 300" "900 620")
cleanup() {
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$RUN/control.sock" stop 2>/dev/null || true
  kill -TERM -- "-$SESSION_PID" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$SESSION_PID" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 60); do
  [[ -S "$RUN/control.sock" ]] && break
  sleep 0.5
done
[[ -S "$RUN/control.sock" ]] || { echo "socket de controle não apareceu" >&2; exit 1; }

# Um movimento por vez, com intervalo maior que o passo de captura, para que
# cada posição tenha quadros próprios.
for position in "${POSITIONS[@]}"; do
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$RUN/control.sock" pointer $position
  sleep 3
done
python3 "$ROOT/scripts/lib/m0_09_control.py" "$RUN/control.sock" stop
sleep 1
sed -r 's/\x1b\[[0-9;]*[mK]//g' "$RUN/compositor.log" > "$RUN/compositor-plain.log"

python3 - "$RUN" "${POSITIONS[*]}" <<'PY' > "$RUN/result.txt"
"""Confere em cada posição do ponteiro um aglomerado de pixels claros do
sprite do tema, com o canto do sprite encostado no ponto (hotspot correto).

O quadro sem shell é a cor de limpeza escura; a amostragem em malha confirma
que nada mais no framebuffer é claro, então o aglomerado é o cursor — e nada
mais. Malha e recorte pequenos porque não há numpy aqui."""
import glob
import os
import sys

run = sys.argv[1]
numbers = list(map(int, sys.argv[2].split()))
positions = list(zip(numbers[0::2], numbers[1::2]))
BOX = 26


def load(path):
    with open(path, "rb") as handle:
        tokens = []
        while len(tokens) < 4:
            tokens += handle.readline().split()
        width, height = int(tokens[1]), int(tokens[2])
        return width, height, handle.read()


def is_bright(data, width, x, y):
    offset = (y * width + x) * 3
    channels = data[offset:offset + 3]
    return channels[0] > 190 and channels[1] > 190 and channels[2] > 190


def cluster(data, width, height, x, y):
    return [
        (px, py)
        for py in range(max(0, y - 2), min(height, y + BOX))
        for px in range(max(0, x - 2), min(width, x + BOX))
        if is_bright(data, width, px, py)
    ]


def bright_fraction(data, width, height, step=24):
    samples = bright = 0
    for y in range(0, height, step):
        for x in range(0, width, step):
            samples += 1
            if is_bright(data, width, x, y):
                bright += 1
    return bright / max(samples, 1)


frames = sorted(glob.glob(os.path.join(run, "caps", "*.ppm")))
print(f"captures={len(frames)}")
failed = 0
for x, y in positions:
    best = 0
    alone = False
    for path in frames:
        width, height, data = load(path)
        inside = cluster(data, width, height, x, y)
        if len(inside) > best:
            best = len(inside)
        if len(inside) >= 12 and bright_fraction(data, width, height) <= 0.01:
            alone = True
    status = "ok" if best >= 12 and alone else "fail"
    if status == "fail":
        failed = 1
    print(f"cursor_{x}_{y}={status} bright={best}")
with open(os.path.join(run, "compositor-plain.log")) as handle:
    theme_load = "cursor do tema carregado" in handle.read()
print(f"cursor_theme_load={'ok' if theme_load else 'fail'}")
if not theme_load:
    failed = 1
sys.exit(failed)
PY
status=$?
cat "$RUN/result.txt"
exit $status
