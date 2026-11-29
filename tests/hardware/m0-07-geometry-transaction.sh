#!/usr/bin/env bash
# Spike aninhado: 120 transações setGeometry → rAF/ack → commit do shell.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-07/geometry-transaction}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
CLIENT="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
SHELL_HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
TOTAL="${FW_DRAG_FRAMES:-120}"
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

rm -rf "$EVIDENCE/frames"
rm -f "$EVIDENCE"/{shell.sock,compositor.log,shell.log,client-a.log,pids.txt,validation.txt,latency.csv}
LAUNCHER="$EVIDENCE/clients.sh"
cat > "$LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
"$FW_TESTCLIENT_BIN" --scene a > "$FW_EVIDENCE_DIR/client-a.log" 2>&1 &
client_pid=$!
sleep 1
"$FW_SHELL_HOST_BIN" --drag > "$FW_EVIDENCE_DIR/shell.log" 2>&1 &
shell_pid=$!
printf 'a=%s\nshell=%s\n' "$client_pid" "$shell_pid" > "$FW_EVIDENCE_DIR/pids.txt"
wait
EOF
chmod +x "$LAUNCHER"

setsid env \
  FW_EVIDENCE_DIR="$EVIDENCE" \
  FW_TESTCLIENT_BIN="$CLIENT" \
  FW_SHELL_HOST_BIN="$SHELL_HOST" \
  FW_LEGACY_SHELL_APP_ID=1 \
  FW_COMPOSITOR_IPC_SOCKET="$EVIDENCE/shell.sock" \
  FW_COMPOSITOR_CAPTURE_SEQUENCE="$EVIDENCE/frames" \
  FW_COMPOSITOR_CAPTURE_SEQUENCE_COUNT="$TOTAL" \
  RUST_LOG=fw_compositor=debug,fw_shell_host=debug,smithay=warn \
  "$COMPOSITOR" --command "$LAUNCHER" > "$EVIDENCE/compositor.log" 2>&1 &
compositor_pid=$!
cleanup() {
  kill -TERM -- "-$compositor_pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$compositor_pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 240); do
  if grep -q 'sequência de captura concluída' "$EVIDENCE/compositor.log" 2>/dev/null; then
    break
  fi
  if ! kill -0 "$compositor_pid" 2>/dev/null; then
    echo "compositor terminou antes de produzir as evidências" >&2
    tail -100 "$EVIDENCE/compositor.log" >&2 || true
    exit 1
  fi
  sleep 0.25
done
grep -q 'sequência de captura concluída' "$EVIDENCE/compositor.log" || {
  echo "sequência de captura não terminou" >&2
  tail -100 "$EVIDENCE/compositor.log" >&2 || true
  exit 1
}
sleep 1

python3 - "$EVIDENCE" "$TOTAL" <<'PY' | tee "$EVIDENCE/validation.txt"
from pathlib import Path
import csv
import re
import statistics
import sys

root = Path(sys.argv[1])
total = int(sys.argv[2])
with (root / "frames" / "frames.csv").open(newline="") as source:
    rows = list(csv.DictReader(source))
assert rows, "nenhum quadro capturado"
assert len(rows) >= total, (len(rows), total)
serials = sorted({int(row["serial"]) for row in rows})
assert serials == list(range(1, total + 1)), serials
assert int(rows[-1]["serial"]) == total

transaction_rows = []
seen_serials = set()
for row in rows:
    if int(row["serial"]) not in seen_serials:
        transaction_rows.append(row)
        seen_serials.add(int(row["serial"]))
request_latencies = [int(row["request_to_apply_us"]) / 1000 for row in transaction_rows]
ack_latencies = [int(row["ack_to_apply_us"]) / 1000 for row in transaction_rows]
for row in rows:
    serial = int(row["serial"])
    x = int(row["x"])
    y = int(row["y"])
    assert (x, y) == (118 + serial * 2, 139 + serial), row
    assert (int(row["width"]), int(row["height"])) == (360, 260)
    with (root / "frames" / f"frame-{int(row['frame']):04}.ppm").open("rb") as capture:
        assert capture.readline() == b"P6\n"
        width, height = map(int, capture.readline().split())
        assert (width, height) == (1280, 800)
        assert capture.readline() == b"255\n"
        pixels = capture.read()
    assert len(pixels) == width * height * 3

    def pixel(px, py):
        offset = (py * width + px) * 3
        return tuple(pixels[offset:offset + 3])

    # A borda DOM e o interior Wayland precisam pertencer ao mesmo serial.
    border = pixel(x + 24, y + 4)
    interior = pixel(x + 24, y + 24)
    assert all(abs(a - e) <= 3 for a, e in zip(border, (240, 180, 40))), (row, border)
    assert all(abs(a - e) <= 3 for a, e in zip(interior, (208, 32, 32))), (row, interior)

compositor = (root / "compositor.log").read_text(errors="replace")
compositor = re.sub(r"\x1b\[[0-9;]*[mK]", "", compositor)
for serial in range(1, total + 1):
    pending = re.search(rf"geometria pendente registrada.*serial={serial}(\s|$)", compositor)
    ack = re.search(rf"ack de geometria registrado.*serial={serial}(\s|$)", compositor)
    applied = re.search(rf"geometria aplicada no commit do shell.*serial={serial}(\s|$)", compositor)
    assert pending and ack and applied, f"ciclo incompleto no serial {serial}"
    assert pending.start() < ack.start() < applied.start(), f"ordem incorreta no serial {serial}"
    applications = re.findall(rf"geometria aplicada no commit do shell.*serial={serial}(\s|$)", compositor)
    assert len(applications) == 1, f"serial {serial} aplicado mais de uma vez"

with (root / "latency.csv").open("w", newline="") as output:
    writer = csv.writer(output)
    writer.writerow(["serial", "request_to_apply_ms", "ack_to_apply_ms"])
    seen = set()
    for row in rows:
        serial = int(row["serial"])
        if serial in seen:
            continue
        seen.add(serial)
        writer.writerow([serial, int(row["request_to_apply_us"]) / 1000, int(row["ack_to_apply_us"]) / 1000])

def report(name, values):
    ordered = sorted(values)
    p95 = ordered[min(len(ordered) - 1, int(len(ordered) * 0.95))]
    print(f"{name}: median={statistics.median(values):.3f}ms p95={p95:.3f}ms max={max(values):.3f}ms")

print(f"frames_validados={len(rows)} transacoes={total} desalinhamentos=0")
report("latencia_setGeometry_ate_commit", request_latencies)
report("latencia_ack_ate_commit", ack_latencies)
print("ordem=setGeometry<ack<commit; borda_DOM+superficie=no_mesmo_serial")
PY

# Repete sem glReadPixels: a latência de produção não deve incluir a instrumentação.
cleanup
MEASURE_LAUNCHER="$EVIDENCE/measurement-clients.sh"
cat > "$MEASURE_LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
"$FW_TESTCLIENT_BIN" --scene a > "$FW_EVIDENCE_DIR/measurement-client-a.log" 2>&1 &
client_pid=$!
sleep 1
"$FW_SHELL_HOST_BIN" --drag > "$FW_EVIDENCE_DIR/measurement-shell.log" 2>&1 &
shell_pid=$!
printf 'a=%s\nshell=%s\n' "$client_pid" "$shell_pid" > "$FW_EVIDENCE_DIR/measurement-pids.txt"
wait
EOF
chmod +x "$MEASURE_LAUNCHER"
setsid env \
  FW_EVIDENCE_DIR="$EVIDENCE" \
  FW_TESTCLIENT_BIN="$CLIENT" \
  FW_SHELL_HOST_BIN="$SHELL_HOST" \
  FW_COMPOSITOR_IPC_SOCKET="$EVIDENCE/measurement.sock" \
  FW_COMPOSITOR_GEOMETRY_TEST_COUNT="$TOTAL" \
  RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
  "$COMPOSITOR" --command "$MEASURE_LAUNCHER" > "$EVIDENCE/measurement-compositor.log" 2>&1 &
compositor_pid=$!
for _ in $(seq 1 240); do
  if ! kill -0 "$compositor_pid" 2>/dev/null; then
    break
  fi
  sleep 0.25
done
if kill -0 "$compositor_pid" 2>/dev/null; then
  echo "medição sem captura não terminou" >&2
  tail -100 "$EVIDENCE/measurement-compositor.log" >&2 || true
  exit 1
fi
wait "$compositor_pid"

python3 - "$EVIDENCE" "$TOTAL" <<'PY' | tee "$EVIDENCE/measurement-validation.txt"
from pathlib import Path
import csv
import re
import statistics
import sys

root = Path(sys.argv[1])
total = int(sys.argv[2])
log = (root / "measurement-compositor.log").read_text(errors="replace")
log = re.sub(r"\x1b\[[0-9;]*[mK]", "", log)
pattern = re.compile(
    r"geometria aplicada no commit do shell serial=(\d+).*?"
    r"request_to_apply_us=(\d+) ack_to_apply_us=(\d+)"
)
rows = [(int(serial), int(request) / 1000, int(ack) / 1000)
        for serial, request, ack in pattern.findall(log)]
assert [row[0] for row in rows] == list(range(1, total + 1)), rows
assert f"ensaio de geometria concluído" in log
with (root / "measurement-latency.csv").open("w", newline="") as output:
    writer = csv.writer(output)
    writer.writerow(["serial", "request_to_apply_ms", "ack_to_apply_ms"])
    writer.writerows(rows)

def report(name, values):
    ordered = sorted(values)
    p95 = ordered[min(len(ordered) - 1, int(len(ordered) * 0.95))]
    print(f"{name}: median={statistics.median(values):.3f}ms p95={p95:.3f}ms max={max(values):.3f}ms")

print(f"medicao_sem_readback_transacoes={len(rows)}")
report("sem_readback_setGeometry_ate_commit", [row[1] for row in rows])
report("sem_readback_ack_ate_commit", [row[2] for row in rows])
PY
