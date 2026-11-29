#!/usr/bin/env bash
# Spike aninhado: HTML WebKitGTK translúcido sobre um cliente wl_shm sólido.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-05/shell-host}"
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

rm -f "$EVIDENCE"/{metrics.txt,frame.ppm,compositor.log,shell.log,solid.log,pids.txt,validation.txt}
LAUNCHER="$EVIDENCE/clients.sh"
cat > "$LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
"$FW_TESTCLIENT_BIN" --solid > "$FW_EVIDENCE_DIR/solid.log" 2>&1 &
solid_pid=$!
sleep 1
WAYLAND_DEBUG=1 "$FW_SHELL_HOST_BIN" --metrics-file "$FW_EVIDENCE_DIR/metrics.txt" > "$FW_EVIDENCE_DIR/shell.log" 2>&1 &
shell_pid=$!
printf 'solid=%s\nshell=%s\n' "$solid_pid" "$shell_pid" > "$FW_EVIDENCE_DIR/pids.txt"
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
  RUST_LOG=fw_compositor=debug,fw_shell_host=debug,smithay=warn \
  "$COMPOSITOR" --command "$LAUNCHER" > "$EVIDENCE/compositor.log" 2>&1 &
compositor_pid=$!
cleanup() {
  kill -TERM -- "-$compositor_pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$compositor_pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 120); do
  if [[ -s "$EVIDENCE/metrics.txt" && -s "$EVIDENCE/frame.ppm" ]]; then
    break
  fi
  if ! kill -0 "$compositor_pid" 2>/dev/null; then
    echo "compositor terminou antes de produzir as evidências" >&2
    tail -80 "$EVIDENCE/compositor.log" >&2 || true
    exit 1
  fi
  sleep 0.25
done
[[ -s "$EVIDENCE/metrics.txt" ]] || {
  echo "métricas do WebKit não produzidas" >&2
  exit 1
}
[[ -s "$EVIDENCE/frame.ppm" ]] || {
  echo "captura do compositor não produzida" >&2
  exit 1
}

python3 - "$EVIDENCE" <<'PY'
from pathlib import Path
import re
import sys

root = Path(sys.argv[1])
metrics = {}
for line in (root / "metrics.txt").read_text().splitlines():
    key, value = line.split("=", 1)
    metrics[key] = value
fps = float(metrics["fps"])
frames = int(metrics["frames"])
rss_kb = int(metrics["rss_kb"])
ui_rss_kb = int(metrics["ui_rss_kb"])
assert fps > 0, metrics
assert frames > 0, metrics
assert rss_kb >= ui_rss_kb > 0, metrics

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

expect("cliente_sem_overlay", (500, 400), (32, 192, 32))
expect("badge_alpha_sobre_cliente", (60, 60), (111, 114, 49))
expect("painel_alpha_sobre_cliente", (500, 740), (22, 106, 58))
expect("cliente_fora_do_badge", (400, 60), (32, 192, 32))
expect("cliente_abaixo_do_painel", (1270, 790), (32, 192, 32))

shell_log = (root / "shell.log").read_text(errors="replace")
compositor_log = (root / "compositor.log").read_text(errors="replace")
assert re.search(r"wl_region#\d+\.add\(40, 40, 260, 96\)", shell_log)
assert re.search(r"wl_region#\d+\.add\(24, 704, 1232, 72\)", shell_log)
assert re.search(r"wl_surface#\d+\.set_input_region\(wl_region#\d+\)", shell_log)
assert "plano do shell privilegiado reconhecido" in compositor_log
print(f"fps={fps:.2f} frames={frames} rss_arvore_kb={rss_kb} rss_ui_kb={ui_rss_kb}")
print("input_region=badge+painel; alpha e plano privilegiado validados")
PY
