#!/usr/bin/env bash
# Spike M0-10: B (fw-shell-host WebKitGTK separado) × A (WPE em processo).
# Mede FPS/quadros, RSS da árvore e estabilidade por FW_M0_10_SECONDS (padrão 30 min).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-10/compare}"
SECONDS_RUN="${FW_M0_10_SECONDS:-1800}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
SHELL_HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
WPE_SPIKE="${FW_WPE_SPIKE_BIN:-$ROOT/target/debug/fw-wpe-spike}"
ANALYZER="$ROOT/scripts/lib/m0_10_analyze.py"
SAMPLER="$ROOT/scripts/lib/m0_10_rss.py"
CONTROL="$EVIDENCE/b/control.sock"

for binary in "$COMPOSITOR" "$SHELL_HOST" "$WPE_SPIKE" python3; do
  [[ -x "$binary" ]] || command -v "$binary" >/dev/null 2>&1 || {
    echo "pré-requisito ausente: $binary" >&2
    exit 1
  }
done
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o spike winit precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}

mkdir -p "$EVIDENCE/a" "$EVIDENCE/b"
chmod 700 "$EVIDENCE" "$EVIDENCE/a" "$EVIDENCE/b"
SKIP_A="${FW_M0_10_SKIP_A:-0}"
rm -f "$EVIDENCE"/{comparison.md,result.txt} \
  "$EVIDENCE"/b/{metrics.txt,rss.txt,history.txt,pids.txt,stop,success.txt} "$CONTROL"
if [[ "$SKIP_A" != "1" ]]; then
  rm -f "$EVIDENCE"/a/{frames.txt,rss.txt,result.txt}
fi

if [[ "$SKIP_A" == "1" ]]; then
  echo "== A: reaproveitando medição existente"
  [[ -s "$EVIDENCE/a/result.txt" ]] || {
    echo "FW_M0_10_SKIP_A exige o resumo A anterior (a/result.txt)" >&2
    exit 1
  }
else
  echo "== A: WPE em processo (${SECONDS_RUN}s)"
  WPE_BACKEND_LIBRARY=libWPEBackend-fdo-1.0.so \
    "$WPE_SPIKE" --seconds "$SECONDS_RUN" --width 1280 --height 800 \
    --frames "$EVIDENCE/a/frames.txt" --rss "$EVIDENCE/a/rss.txt" \
    --result "$EVIDENCE/a/result.txt" > "$EVIDENCE/a/run.log" 2>&1
fi

echo "== B: fw-shell-host separado (${SECONDS_RUN}s)"
LAUNCHER="$EVIDENCE/b/launch.sh"
cat > "$LAUNCHER" <<'EOF'
#!/usr/bin/env bash
set -u
cd "$FW_EVIDENCE_DIR"
env GDK_BACKEND=wayland "$FW_SHELL_HOST_BIN" --metrics-file "$FW_EVIDENCE_DIR/metrics.txt" \
  > "$FW_EVIDENCE_DIR/shell.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/pids.txt"
while [[ ! -f "$FW_EVIDENCE_DIR/finish" ]]; do sleep 0.2; done
kill -TERM "$(cat "$FW_EVIDENCE_DIR/pids.txt")" 2>/dev/null || true
wait 2>/dev/null || true
EOF
chmod +x "$LAUNCHER"

setsid env FW_EVIDENCE_DIR="$EVIDENCE/b" FW_SHELL_HOST_BIN="$SHELL_HOST" \
  FW_LEGACY_SHELL_APP_ID=1 \
  RUST_LOG=fw_compositor=warn,fw_shell_host=info,smithay=warn \
  "$COMPOSITOR" --control-socket "$CONTROL" --command "$LAUNCHER" \
  > "$EVIDENCE/b/compositor.log" 2>&1 &
compositor_pid=$!
cleanup() {
  touch "$EVIDENCE/b/stop" "$EVIDENCE/b/finish"
  if [[ -n "${sampler_pid:-}" ]]; then kill -TERM "$sampler_pid" 2>/dev/null || true; fi
  kill -TERM -- "-$compositor_pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$compositor_pid" 2>/dev/null || true
  wait "$compositor_pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

python3 "$SAMPLER" "$EVIDENCE/b/pids.txt" "$EVIDENCE/b/rss.txt" \
  "$EVIDENCE/b/history.txt" "$EVIDENCE/b/metrics.txt" "$EVIDENCE/b/stop" \
  > "$EVIDENCE/b/sampler.log" 2>&1 &
sampler_pid=$!

for _ in $(seq 1 60); do
  if [[ -s "$EVIDENCE/b/metrics.txt" ]] && grep -q '^frames=[1-9]' "$EVIDENCE/b/metrics.txt"; then
    break
  fi
  kill -0 "$compositor_pid" 2>/dev/null || {
    echo "compositor encerrou antes do shell produzir quadros" >&2
    tail -40 "$EVIDENCE/b/compositor.log" >&2
    exit 1
  }
  sleep 1
done
grep -q '^frames=[1-9]' "$EVIDENCE/b/metrics.txt" || {
  echo "shell não produziu quadros" >&2
  exit 1
}
sleep "$SECONDS_RUN"

touch "$EVIDENCE/b/stop"
python3 "$ROOT/scripts/lib/m0_09_control.py" "$CONTROL" stop
sleep 1
kill -TERM "$sampler_pid" 2>/dev/null || true
wait "$sampler_pid" 2>/dev/null || true

python3 "$ANALYZER" "$EVIDENCE" > "$EVIDENCE/analyzer.txt"

declare -A result
while IFS='=' read -r key value; do
  [[ -n "$key" ]] && result["$key"]="$value"
done < "$EVIDENCE/result.txt"
[[ "${result[a_frames]:-0}" -gt 0 && "${result[b_frames]:-0}" -gt 0 ]] || {
  echo "sem quadros em uma das hipóteses" >&2
  exit 1
}
{
  echo "shell_compare=ok"
  echo "seconds=$SECONDS_RUN"
  cat "$EVIDENCE/result.txt"
} | tee "$EVIDENCE/success.txt"
