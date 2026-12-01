#!/usr/bin/env bash
# M1-03: host privilegiado via socket reservado, fw:// local e reinício < 2 s.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-03/shell-host}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
CLIENT="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
BUNDLE="$ROOT/examples/shell-bundle"
mkdir -p "$EVIDENCE"
chmod 700 "$EVIDENCE"
for binary in "$COMPOSITOR" "$HOST" "$CLIENT"; do
  [[ -x "$binary" ]] || {
    echo "binário ausente: $binary" >&2
    exit 1
  }
done
[[ -f "$BUNDLE/index.html" ]] || {
  echo "bundle fw:// ausente: $BUNDLE/index.html" >&2
  exit 1
}
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o teste aninhado precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}

EVIDENCE_ABS="$(cd "$EVIDENCE" && pwd)"
# Sockets de execução anterior não têm listener: o cleanup mata o grupo
# de processos ao sair. Sem limpeza o bind falha na reexecução.
rm -f "$EVIDENCE_ABS/ipc.sock" "$EVIDENCE_ABS/control.sock"
printf '{"backend":"winit","control_socket":"%s/control.sock"}\n' "$EVIDENCE_ABS" > "$EVIDENCE/config.json"
cat > "$EVIDENCE/launch.sh" <<'EOF'
#!/usr/bin/env bash
set -u
"$FW_TESTCLIENT_BIN" --solid > "$FW_EVIDENCE_DIR/client.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/client.pid"
wait
EOF
chmod +x "$EVIDENCE/launch.sh"

rm -f "$EVIDENCE"/{compositor.log,shell.pid,client.log,client.pid,result.txt}
setsid env \
  RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
  FW_EVIDENCE_DIR="$EVIDENCE_ABS" \
  FW_TESTCLIENT_BIN="$CLIENT" \
  FW_SHELL_HOST_BIN="$HOST" \
  FW_SHELL_BUNDLE="$BUNDLE" \
  FW_SHELL_PID_FILE="$EVIDENCE_ABS/shell.pid" \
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

plain() {
  sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"
}
ready=0
for _ in $(seq 1 40); do
  plain
  mapped=$(grep -c 'toplevel mapeado' "$EVIDENCE/compositor-plain.log" || true)
  privileged=$(grep -c 'plano do shell privilegiado reconhecido' "$EVIDENCE/compositor-plain.log" || true)
  [[ "$mapped" -ge 2 && "$privileged" -ge 1 && -s "$EVIDENCE/shell.pid" ]] && { ready=1; break; }
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.25
done
[[ "$ready" -eq 1 ]] || {
  echo "shell privilegiado e cliente não subiram" >&2
  tail -40 "$EVIDENCE/compositor.log" >&2
  exit 1
}
grep -q 'plano do shell privilegiado reconhecido' "$EVIDENCE/compositor-plain.log"
grep -q 'bundle local carregado' "$EVIDENCE/compositor-plain.log" || {
  echo "bundle fw:// não foi carregado pelo host" >&2
  exit 1
}
client_pid=$(cat "$EVIDENCE/client.pid")
kill -0 "$client_pid" 2>/dev/null || {
  echo "cliente morreu antes do teste de reinício" >&2
  exit 1
}

old_shell=$(cat "$EVIDENCE/shell.pid")
start_ns=$(date +%s%N)
kill -KILL "$old_shell" 2>/dev/null || true
recovered=0
elapsed_ms=0
for _ in $(seq 1 80); do
  plain
  privileged=$(grep -c 'plano do shell privilegiado reconhecido' "$EVIDENCE/compositor-plain.log" || true)
  if [[ "$privileged" -ge 2 ]]; then
    end_ns=$(date +%s%N)
    elapsed_ms=$(( (end_ns - start_ns) / 1000000 ))
    recovered=1
    break
  fi
  sleep 0.025
done
[[ "$recovered" -eq 1 ]] || {
  echo "shell não voltou após matar o host" >&2
  tail -40 "$EVIDENCE/compositor.log" >&2
  exit 1
}
[[ "$elapsed_ms" -lt 2000 ]] || {
  echo "recuperação demorou ${elapsed_ms}ms (limite 2000ms)" >&2
  exit 1
}
kill -0 "$client_pid" 2>/dev/null || {
  echo "cliente foi derrubado com o host" >&2
  exit 1
}
new_shell=$(cat "$EVIDENCE/shell.pid")
[[ "$new_shell" != "$old_shell" ]] || {
  echo "host reiniciado não trocou de PID" >&2
  exit 1
}

{
  echo "privileged_socket=ok"
  echo "fw_bundle=ok"
  echo "restart_ms=$elapsed_ms"
  echo "client_survived=ok"
} | tee "$EVIDENCE/result.txt"
