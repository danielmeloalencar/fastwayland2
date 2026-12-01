#!/usr/bin/env bash
# M1-11 (Gate G1) — matriz COMPAT nível 1 ANINHADA: abrir/mover/redimensionar/
# fechar por classe real (GNOME/GTK4+libadwaita, GTK3, Qt6 SSD, navegador).
# Cada classe roda em uma SESSÃO PRÓPRIA do compositor: uma janela que não
# fecha (diálogo de salvar, por exemplo) não pode atrapalhar a próxima classe.
# O ensaio em hardware real (F2) é dirigido pelo usuário; esta suíte prepara e
# registra o nível 1 no winit com o mesmo caminho de input do shell.
# Resultado honesto por operação: ok | fail | kill_fallback.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m1-11/g1-nested}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
BUNDLE="$ROOT/examples/win11/bundle"
mkdir -p "$EVIDENCE"
chmod 700 "$EVIDENCE"
for binary in "$COMPOSITOR" "$HOST"; do
  [[ -x "$binary" ]] || { echo "binário ausente: $binary" >&2; exit 1; }
done
[[ -f "$BUNDLE/index.html" ]] || { echo "bundle win11 ausente (pnpm --filter win11 build)" >&2; exit 1; }
[[ -n "${WAYLAND_DISPLAY:-}" || -n "${DISPLAY:-}" ]] || {
  echo "o teste aninhado precisa de um compositor gráfico hospedeiro" >&2
  exit 77
}
for app in gnome-text-editor evince kate google-chrome; do
  command -v "$app" >/dev/null || { echo "app ausente para a matriz: $app" >&2; exit 77; }
done

LOG_LEVELS="fw_compositor=info,fw_shell_host=info,smithay=warn"
if [[ -n "${FW_G1_DEBUG_DOM:-}" ]]; then
  LOG_LEVELS="fw_compositor=info,fw_shell_host=debug,smithay=warn"
fi

# Documento salvo: editor sem alterações fecha sem diálogo de salvar
# (documento vazio/não salvo abre o diálogo e a janela não fecha no teste).
printf 'fast-wayland gate G1\n' > "$EVIDENCE/doc.txt"
# PDF mínimo para o evince abrir uma janela de documento normal (sem arquivo
# ele abre "Documentos recentes", que não responde ao arrasto de headerbar).
python3 - "$EVIDENCE/doc.pdf" <<'EOF'
import sys
objects = [
    b"<< /Type /Catalog /Pages 2 0 R >>",
    b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    None,
    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
]
stream = b"BT /F1 24 Tf 72 720 Td (fast-wayland gate G1) Tj ET"
objects[3] = b"<< /Length " + str(len(stream)).encode() + b" >>\nstream\n" + stream + b"\nendstream"
out = bytearray(b"%PDF-1.4\n")
offsets = []
for index, body in enumerate(objects, start=1):
    offsets.append(len(out))
    out += f"{index} 0 obj\n".encode() + body + b"\nendobj\n"
xref = len(out)
out += f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode()
for offset in offsets:
    out += f"{offset:010d} 00000 n \n".encode()
out += f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
open(sys.argv[1], "wb").write(out)
EOF

{
  echo "suite=m1-11-g1-nested"
} > "$EVIDENCE/result.txt"
# Linhas `<classe> open=.. move=.. resize=.. close=..` para o agregado
# `m1_11_tty.py matrix` — o mesmo leitor usado no runner de TTY.
matrix="$EVIDENCE/matrix.txt"
: > "$matrix"
fail=0
session_pid=""
cleanup_session() {
  [[ -n "$session_pid" ]] || return 0
  python3 "$ROOT/scripts/lib/m0_09_control.py" "$run_abs/control.sock" stop 2>/dev/null || true
  kill -TERM -- "-$session_pid" 2>/dev/null || true
  sleep 1
  kill -KILL -- "-$session_pid" 2>/dev/null || true
  wait "$session_pid" 2>/dev/null || true
  session_pid=""
}
trap 'cleanup_session' EXIT INT TERM

for entry in \
  "org.gnome.TextEditor csd-gtk4 gnome" \
  "org.gnome.Evince csd-gtk3 evince" \
  "org.kde.kate ssd-qt kate" \
  "google-chrome csd-chrome chrome"; do
  set -- $entry
  app_id="$1"; clazz="$2"; name="$3"
  run="$EVIDENCE/$clazz"
  mkdir -p "$run"
  chmod 700 "$run"
  run_abs="$(cd "$run" && pwd)"
  cp "$EVIDENCE/doc.txt" "$EVIDENCE/doc.pdf" "$run/"
  # Sockets de execução anterior não têm listener: o cleanup mata o grupo
  # de processos ao sair. Sem limpeza o bind falha na reexecução.
  rm -f "$run_abs/ipc.sock" "$run_abs/control.sock"
  printf '{"backend":"winit","decorations":"auto","control_socket":"%s/control.sock"}\n' "$run_abs" > "$run/config.json"
  cat > "$run/launch.sh" <<EOF
#!/usr/bin/env bash
set -u
export GDK_BACKEND=wayland
export QT_QPA_PLATFORM=wayland
case "$name" in
  gnome) gnome-text-editor --new-window "$run_abs/doc.txt" > "$run_abs/gnome.log" 2>&1 & ;;
  evince) evince "$run_abs/doc.pdf" > "$run_abs/evince.log" 2>&1 & ;;
  kate) kate -n > "$run_abs/kate.log" 2>&1 & ;;
  chrome) google-chrome --no-first-run --no-default-browser-check \\
    --user-data-dir="$run_abs/chrome-profile" --window-size=900,600 \\
    --window-position=40,40 --new-window about:blank > "$run_abs/chrome.log" 2>&1 & ;;
esac
printf '%s\n' "\$!" > "$run_abs/app.pid"
wait
EOF
  chmod +x "$run/launch.sh"
  rm -f "$run"/{compositor.log,compositor-plain.log}

  setsid env \
    RUST_LOG="$LOG_LEVELS" \
    ${FW_G1_DEBUG_DOM:+FW_SHELL_DEBUG_DOM=1} \
    FW_CSD_SPIKE=1 \
    FW_COMPOSITOR_IGNORE_REAL_INPUT=1 \
    FW_EVIDENCE_DIR="$run_abs" FW_SHELL_HOST_BIN="$HOST" \
    FW_SHELL_BUNDLE="$BUNDLE" \
    FW_COMPOSITOR_IPC_SOCKET="$run_abs/ipc.sock" \
    "$COMPOSITOR" --config "$run/config.json" --command "$run/launch.sh" \
    > "$run/compositor.log" 2>&1 &
  session_pid=$!
  plain() { sed -r 's/\x1B\[[0-9;]*[mK]//g' "$run/compositor.log" > "$run/compositor-plain.log"; }

  ready=0
  for _ in $(seq 1 120); do
    plain
    if grep -q 'título da página do shell title=fast-wayland win11-style ready' "$run/compositor-plain.log"; then
      ready=1
      break
    fi
    kill -0 "$session_pid" 2>/dev/null || break
    sleep 0.5
  done
  if [[ "$ready" -ne 1 ]]; then
    echo "$clazz open=fail (shell win11 não carregou)" | tee -a "$EVIDENCE/result.txt" "$matrix"
    fail=1
    cleanup_session
    continue
  fi
  for _ in $(seq 1 40); do
    [[ -f "$run/app.pid" ]] && break
    sleep 0.25
  done
  app_pid="$(cat "$run/app.pid" 2>/dev/null || echo 0)"
  echo "== $clazz ($app_id) — sessão isolada"
  status=0
  line="$(python3 "$ROOT/scripts/lib/m1_11_level1.py" \
    "$run_abs/ipc.sock" "$run_abs/control.sock" "$run_abs" \
    "$app_id" "$clazz" "$app_pid" 2>"$run/driver.log")" || status=$?
  if [[ -z "$line" ]]; then
    # Driver morreu: linha vazia nunca pode ser lida como ok.
    line="open=fail move=fail resize=fail close=fail driver_code=$status"
    echo "   driver saiu com code=$status; stderr em $run/driver.log"
  fi
  echo "$clazz $line" | tee -a "$EVIDENCE/result.txt" "$matrix"
  [[ "$status" -ne 0 && "$status" -ne 3 ]] && fail=1

  # Nome REAL do output no snapshot (nunca "output-0" hardcoded).
  python3 "$ROOT/scripts/lib/m1_11_ipc.py" snapshot "$run_abs/ipc.sock" \
    > "$run/snapshot-final.json" 2>/dev/null || true
  python3 - "$run/snapshot-final.json" <<'EOF' || fail=1
import json, sys
snapshot = json.load(open(sys.argv[1]))
outputs = snapshot.get("outputs", [])
assert outputs and outputs[0]["id"] == "winit", outputs
EOF
  cleanup_session
done

# Agregado honesto com o mesmo leitor do runner de TTY: `error` quando alguma
# classe não produziu saída (driver morreu), `fail` quando alguma operação falhou.
# shellcheck disable=SC1091
source <(python3 "$ROOT/scripts/lib/m1_11_tty.py" matrix "$matrix")
if [[ "$matriz" != "ok" ]]; then fail=1; fi
{
  echo "output_real=winit"
  echo "classes=$classes"
  echo "matriz_nested=$matriz"
  echo "kill_fallback=$kill_fallback_classes"
  echo "fail=$fail"
} >> "$EVIDENCE/result.txt"
[[ "$fail" -eq 0 ]] || { echo "nível 1 aninhado com falha (ver $EVIDENCE)" >&2; exit 1; }
echo "nível 1 aninhado registrado em $EVIDENCE/result.txt"