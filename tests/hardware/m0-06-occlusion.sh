#!/usr/bin/env bash
# Spike aninhado: três toplevels, molduras recortadas, overlay e hit-test real no protocolo.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-06/occlusion}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
CLIENT="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
SHELL_HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
mkdir -p "$EVIDENCE"

for binary in "$COMPOSITOR" "$CLIENT" "$SHELL_HOST"; do
  [[ -x "$binary" ]] || {
    echo "binário ausente: $binary (rode scripts/hw-test.sh ou cargo build)" >&2
    exit 1
  }
done
command -v python3 >/dev/null || {
  echo "dependência ausente: python3" >&2
  exit 1
}
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o spike winit precisa de um compositor gráfico hospedeiro" >&2
  exit 1
}

rm -f "$EVIDENCE"/{frame.ppm,compositor.log,shell.log,client-a.log,client-b.log,client-c.log,pids.txt,validation.txt}
LAUNCHER="$EVIDENCE/clients.sh"
cat > "$LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
for name in a b c; do
  WAYLAND_DEBUG=1 "$FW_TESTCLIENT_BIN" --scene "$name" > "$FW_EVIDENCE_DIR/client-$name.log" 2>&1 &
  eval "client_${name}_pid=$!"
  sleep 0.4
done
WAYLAND_DEBUG=1 "$FW_SHELL_HOST_BIN" --scene > "$FW_EVIDENCE_DIR/shell.log" 2>&1 &
shell_pid=$!
printf 'a=%s\nb=%s\nc=%s\nshell=%s\n' "$client_a_pid" "$client_b_pid" "$client_c_pid" "$shell_pid" > "$FW_EVIDENCE_DIR/pids.txt"
wait
EOF
chmod +x "$LAUNCHER"

setsid env \
  FW_EVIDENCE_DIR="$EVIDENCE" \
  FW_TESTCLIENT_BIN="$CLIENT" \
  FW_SHELL_HOST_BIN="$SHELL_HOST" \
  FW_LEGACY_SHELL_APP_ID=1 \
  FW_COMPOSITOR_CAPTURE="$EVIDENCE/frame.ppm" \
  FW_COMPOSITOR_CAPTURE_FRAME=360 \
  FW_COMPOSITOR_POINTER_TEST=1 \
  RUST_LOG=fw_compositor=debug,fw_shell_host=debug,smithay=warn \
  "$COMPOSITOR" --command "$LAUNCHER" > "$EVIDENCE/compositor.log" 2>&1 &
compositor_pid=$!
cleanup() {
  kill -TERM -- "-$compositor_pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$compositor_pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 180); do
  if [[ -s "$EVIDENCE/frame.ppm" ]] && grep -q '"overlay"' "$EVIDENCE/compositor.log"; then
    break
  fi
  if ! kill -0 "$compositor_pid" 2>/dev/null; then
    echo "compositor terminou antes de produzir as evidências" >&2
    tail -100 "$EVIDENCE/compositor.log" >&2 || true
    exit 1
  fi
  sleep 0.25
done
[[ -s "$EVIDENCE/frame.ppm" ]] || {
  echo "captura do compositor não produzida" >&2
  exit 1
}
grep -q '"overlay"' "$EVIDENCE/compositor.log" || {
  echo "teste de ponteiro não chegou ao overlay" >&2
  exit 1
}
sleep 2

python3 - "$EVIDENCE" <<'PY' | tee "$EVIDENCE/validation.txt"
from pathlib import Path
import re
import sys

root = Path(sys.argv[1])
with (root / "frame.ppm").open("rb") as capture:
    assert capture.readline() == b"P6\n"
    width, height = map(int, capture.readline().split())
    assert (width, height) == (1280, 800)
    assert capture.readline() == b"255\n"
    pixels = capture.read()
assert len(pixels) == width * height * 3

def pixel(x, y):
    offset = (y * width + x) * 3
    return tuple(pixels[offset:offset + 3])

def expect(name, position, expected, tolerance=3):
    actual = pixel(*position)
    assert all(abs(a - e) <= tolerance for a, e in zip(actual, expected)), (
        name, position, actual, expected
    )
    print(f"{name}: pos={position} rgb={actual}")

expect("A_visivel", (150, 170), (208, 32, 32))
expect("B_sobre_A", (400, 300), (32, 192, 32))
expect("C_sobre_A_B", (600, 400), (32, 64, 208))
expect("moldura_A", (150, 145), (240, 180, 40))
expect("moldura_B", (650, 245), (240, 240, 240))
expect("moldura_C", (650, 345), (190, 100, 240))
expect("oclusao_moldura_A_por_B", (470, 300), (32, 192, 32))
expect("oclusao_moldura_B_por_C", (670, 400), (32, 64, 208))
expect("overlay_no_plano_shell", (1000, 100), (82, 29, 126), tolerance=5)

compositor = (root / "compositor.log").read_text(errors="replace")
compositor = re.sub(r"\x1b\[[0-9;]*[mK]", "", compositor)
expected_targets = ["TestC", "TestB", "TestA", "Shell"]
positions = []
for target in expected_targets:
    match = re.search(
        rf"botão do ponteiro direcionado.*app_id=\"dev\.fast_wayland\.{target}\"",
        compositor,
    )
    assert match, f"alvo não encontrado: {target}"
    positions.append(match.start())
assert positions == sorted(positions), positions
assert compositor.count("ordem do plano do shell após clique") == 4
assert compositor.count("shell_on_top=true") == 4

for name in "abc":
    log = (root / f"client-{name}.log").read_text(errors="replace")
    assert re.search(r"wl_pointer#\d+\.enter\(", log), f"pointer.enter ausente em {name}"
    assert re.search(r"wl_pointer#\d+\.button\(", log), f"pointer.button ausente em {name}"
shell = (root / "shell.log").read_text(errors="replace")
assert re.search(r"wl_pointer#\d+\.enter\(", shell)
assert re.search(r"wl_pointer#\d+\.button\(", shell)
for rectangle in [(960, 80, 260, 60), (960, 140, 260, 12), (960, 152, 260, 68)]:
    assert re.search(rf"wl_region#\d+\.add\({rectangle[0]}, {rectangle[1]}, {rectangle[2]}, {rectangle[3]}\)", shell)
assert "quadro capturado" in compositor
print("z_order=A<B<C<shell; oclusao=ok")
print("hit_test=C,B,A,overlay; pointer.enter+button nos quatro alvos")
PY
