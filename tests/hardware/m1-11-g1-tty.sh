#!/usr/bin/env bash
# Gate G1 (M1-11) — ensaio REAL em DRM/TTY: esqueleto vertical no hardware com
# a matriz COMPAT nível 1, 2 CRTCs com 1 shell-host por output, hotplug físico
# com janelas abertas, crash do host < 2 s e captura sequencial em DRM.
#
# Segurança (obrigatória, igual ao M0-08): TTY física livre, atalho de
# emergência Super+Shift+E e watchdog independente que encerra o compositor e
# restaura o VT do desktop. Nada aqui abre DRM fora desse modo.
#
# Uso (na TTY física, ex.: Ctrl+Alt+F3):
#   FW_G1_TTY_FULL=1 tests/hardware/m1-11-g1-tty.sh [VT-do-desktop]
# Pré-checagem sem tocar DRM/VT (pode rodar na sessão gráfica):
#   tests/hardware/m1-11-g1-tty.sh --check
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RESTORE_VT="${FW_DRM_RESTORE_VT:-2}"
WATCHDOG_SECONDS="${FW_G1_WATCHDOG_SECONDS:-600}"
HOTPLUG_TIMEOUT="${FW_G1_HOTPLUG_TIMEOUT:-90}"
REQUIRE_TWO="${FW_G1_REQUIRE_TWO_OUTPUTS:-1}"
COMPOSITOR="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
HOST="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
BUNDLE="$ROOT/examples/win11/bundle"
RUN_ID="$(date -u +%Y%m%dT%H%M%SZ)-$$"
EVIDENCE="$ROOT/target/m1-11/g1-tty/$RUN_ID"
RESULT="$EVIDENCE/result.txt"

usage() {
  sed -n '2,17p' "$0"
}

mark() { printf '%s\n' "$*" >> "$RESULT"; }

preflight() {
  local missing=0
  for command in cargo python3 setsid chvt fgconsole timeout tar mktemp date dbus-run-session; do
    command -v "$command" >/dev/null || { echo "dependência ausente: $command" >&2; missing=1; }
  done
  for app in gnome-text-editor kate evince google-chrome foot; do
    command -v "$app" >/dev/null || { echo "app ausente: $app" >&2; missing=1; }
  done
  [[ -x "$COMPOSITOR" && -x "$HOST" ]] || { echo "binários ausentes (cargo build -p fw-compositor -p fw-shell-host)" >&2; missing=1; }
  [[ -f "$BUNDLE/index.html" ]] || { echo "bundle win11 ausente (pnpm --filter @fast-wayland/win11 build)" >&2; missing=1; }
  [[ "$RESTORE_VT" =~ ^[0-9]+$ ]] || { echo "VT de restauração inválido: $RESTORE_VT" >&2; missing=1; }
  [[ "$missing" -eq 0 ]]
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then usage; exit 0; fi
if [[ "${1:-}" == "--check" ]]; then
  preflight || exit 1
  echo "pré-checagem ok: binários, bundle, apps e dependências presentes"
  echo "ensaio real: FW_G1_TTY_FULL=1 $0 [VT-do-desktop]  (em TTY física)"
  exit 0
fi

if [[ "${FW_G1_TTY_FULL:-0}" != "1" ]]; then
  cat >&2 <<'EOF'
SKIP: ensaio real de VT/DRM não solicitado (exige FW_G1_TTY_FULL=1 em TTY física).
Nada foi executado. Use --check para a pré-checagem sem DRM.
EOF
  exit 77
fi
TTY_DEVICE="$(tty 2>/dev/null || true)"
if [[ ! "$TTY_DEVICE" =~ ^/dev/tty[0-9]+$ ]]; then
  echo "SKIP: execute em uma TTY física (Ctrl+Alt+F3). Nenhum DRM/VT foi tocado." >&2
  exit 77
fi
if [[ $# -ge 1 ]]; then RESTORE_VT="$1"; fi
preflight || exit 1

mkdir -p "$EVIDENCE"
chmod 700 "$EVIDENCE"
: > "$RESULT"
# A conversa do runner É evidência: sem isto, o stderr dos drivers (e o erro
# que derruba uma classe) existia só na TTY e desaparecia com ela.
exec > >(tee -a "$EVIDENCE/runner-output.log") 2>&1
# Sockets curtos: caminhos longos estouram SUN_LEN e derrubam o compositor.
SOCKET_TMP_BASE=/tmp
[[ -d /tmp/opencode && -w /tmp/opencode ]] && SOCKET_TMP_BASE=/tmp/opencode
SOCKET_DIR="$(mktemp -d "$SOCKET_TMP_BASE/fw-g1.XXXXXXXX")"
chmod 700 "$SOCKET_DIR"
CONTROL_SOCK="$SOCKET_DIR/c.sock"
IPC_SOCK="$SOCKET_DIR/i.sock"
[[ ${#CONTROL_SOCK} -le 107 && ${#IPC_SOCK} -le 107 ]] || {
  echo "caminho de socket longo demais" >&2; exit 1;
}
printf '{"backend":"drm","decorations":"auto","control_socket":"%s"}\n' "$CONTROL_SOCK" \
  > "$EVIDENCE/config.json"
printf 'fast-wayland gate G1\n' > "$EVIDENCE/doc.txt"
# PDF mínimo para o evince abrir um documento normal (sem arquivo ele abre
# "Documentos recentes", que não responde ao arrasto de headerbar).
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

cat > "$EVIDENCE/launch.sh" <<'EOF'
#!/usr/bin/env bash
set -u
# Na TTY não há barramento de sessão: GTK4/libadwaita e Chrome precisam de um.
if [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]] && command -v dbus-run-session >/dev/null; then
  exec dbus-run-session -- bash "$0"
fi
unset DISPLAY
export GDK_BACKEND=wayland
export QT_QPA_PLATFORM=wayland
gnome-text-editor --new-window "$FW_EVIDENCE_DIR/doc.txt" > "$FW_EVIDENCE_DIR/gnome.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/gnome.pid"
kate -n > "$FW_EVIDENCE_DIR/kate.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/kate.pid"
evince "$FW_EVIDENCE_DIR/doc.pdf" > "$FW_EVIDENCE_DIR/evince.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/evince.pid"
google-chrome --no-first-run --no-default-browser-check \
  --user-data-dir="$FW_EVIDENCE_DIR/chrome-profile" --window-size=900,600 \
  --window-position=40,40 --new-window about:blank > "$FW_EVIDENCE_DIR/chrome.log" 2>&1 &
printf '%s\n' "$!" > "$FW_EVIDENCE_DIR/chrome.pid"
wait
EOF
chmod +x "$EVIDENCE/launch.sh"
mkdir -p "$EVIDENCE/chrome-profile" "$EVIDENCE/captures"

COMPOSITOR_PID=0
WATCHDOG_PID=0
SESSION_STARTED=0
plain() { sed -r 's/\x1B\[[0-9;]*[mK]//g' "$EVIDENCE/compositor.log" > "$EVIDENCE/compositor-plain.log"; }
stop_compositor() {
  if [[ "$COMPOSITOR_PID" -ne 0 ]] && kill -0 "$COMPOSITOR_PID" 2>/dev/null; then
    python3 "$ROOT/scripts/lib/m0_09_control.py" "$CONTROL_SOCK" stop 2>/dev/null || true
    sleep 2
    kill -TERM -- "-$COMPOSITOR_PID" 2>/dev/null || true
    sleep 1
    kill -KILL -- "-$COMPOSITOR_PID" 2>/dev/null || true
  fi
}
cleanup() {
  local status=$?
  trap - EXIT INT TERM
  set +e
  [[ "$WATCHDOG_PID" -ne 0 ]] && kill "$WATCHDOG_PID" 2>/dev/null
  stop_compositor
  # Só troca de VT se uma sessão DRM foi aberta; cancelar antes do SIM não
  # deve arrancar o usuário da TTY onde ele está.
  if [[ "$SESSION_STARTED" -eq 1 ]]; then
    chvt "$RESTORE_VT" 2>/dev/null || true
  fi
  plain 2>/dev/null
  echo "run_id=$RUN_ID" >> "$RESULT"
  # O `tee` do runner-output.log é um processo filho: dá tempo de ele gravar
  # antes do tar.
  sleep 0.5
  tar -czf "$ROOT/target/m1-11/g1-tty/$RUN_ID.tar.gz" -C "$ROOT/target/m1-11/g1-tty" "$RUN_ID" 2>/dev/null
  ln -sfnT "$RUN_ID" "$ROOT/target/m1-11/g1-tty/latest"
  echo "== evidência: $EVIDENCE (result.txt)"
  cat "$RESULT"
  exit "$status"
}
trap cleanup EXIT INT TERM

cat <<EOF

Ensaio REAL do Gate G1 — TTY $TTY_DEVICE, restauração VT$RESTORE_VT.
Saídas de emergência: Super+Shift+E e watchdog de ${WATCHDOG_SECONDS}s.

Roteiro em 4 fases (tudo automático, exceto o hotplug):
 1. Sobem o shell win11 e 4 apps reais (gnome-text-editor, kate, evince, Chrome).
 2. HOTPLUG: quando os apps abrirem, DESPLUGUE e REPLUGUE o cabo do segundo
    monitor, com as janelas abertas (${HOTPLUG_TIMEOUT}s de janela de espera).
 3. O runner mata um fw-shell-host e mede o restart (<2 s) e a preservação das
    janelas dos clientes.
 4. Matriz nível 1 (abrir/mover/redimensionar/fechar) em cada classe (~2 min).
Não mexa no mouse/teclado durante as fases 3 e 4 (o atalho de emergência vale
sempre). NÃO saia antes da linha FINAL: ela imprime o result.txt.

Digite SIM para começar:
EOF
read -r confirm
[[ "$confirm" == "SIM" ]] || { echo "cancelado; nenhum DRM foi aberto"; exit 1; }

cargo build -p fw-compositor -p fw-shell-host > "$EVIDENCE/build.log" 2>&1
setsid env \
  RUST_LOG=fw_compositor=info,fw_shell_host=info,smithay=warn \
  LIBSEAT_BACKEND="${FW_DRM_LIBSEAT_BACKEND:-logind}" \
  FW_CSD_SPIKE=1 \
  FW_COMPOSITOR_CAPTURE_SERIES="$EVIDENCE/captures" \
  FW_COMPOSITOR_CAPTURE_SERIES_EVERY=150 \
  FW_COMPOSITOR_CAPTURE_SERIES_MAX=260 \
  FW_EVIDENCE_DIR="$EVIDENCE" FW_SHELL_HOST_BIN="$HOST" \
  FW_SHELL_BUNDLE="$BUNDLE" \
  FW_COMPOSITOR_IPC_SOCKET="$IPC_SOCK" \
  "$COMPOSITOR" --config "$EVIDENCE/config.json" --command "$EVIDENCE/launch.sh" \
  > "$EVIDENCE/compositor.log" 2>&1 &
COMPOSITOR_PID=$!
SESSION_STARTED=1

# Watchdog independente: encerra o compositor e restaura o VT mesmo se o
# runner travar. O atalho Super+Shift+E continua disponível o tempo todo.
(
  sleep "$WATCHDOG_SECONDS"
  if kill -0 "$COMPOSITOR_PID" 2>/dev/null; then
    echo "watchdog: timeout de ${WATCHDOG_SECONDS}s; encerrando" >> "$EVIDENCE/runner.log"
    python3 "$ROOT/scripts/lib/m0_09_control.py" "$CONTROL_SOCK" stop 2>/dev/null
    sleep 2
    kill -TERM -- "-$COMPOSITOR_PID" 2>/dev/null
    sleep 1
    kill -KILL -- "-$COMPOSITOR_PID" 2>/dev/null
  fi
  chvt "$RESTORE_VT" 2>/dev/null
) &
WATCHDOG_PID=$!

ready=0
for _ in $(seq 1 120); do
  plain
  if grep -q 'título da página do shell title=fast-wayland win11-style ready' "$EVIDENCE/compositor-plain.log"; then
    ready=1; break
  fi
  kill -0 "$COMPOSITOR_PID" 2>/dev/null || break
  sleep 0.5
done
if [[ "$ready" -ne 1 ]]; then
  mark "session=fail"
  echo "shell não carregou no DRM" >&2
  exit 1
fi
mark "session=ok"
mark "backend=drm"
# Toda falha obrigatória abaixo precisa chegar ao status final; marcadores
# vermelhos apenas no result.txt não podem produzir exit 0.
fail=0

# --- 2 CRTCs com nome real + 1 host por output -------------------------------
sleep 3
python3 "$ROOT/scripts/lib/m1_11_ipc.py" snapshot "$IPC_SOCK" > "$EVIDENCE/snapshot-start.json"
python3 "$ROOT/scripts/lib/m1_11_tty.py" outputs "$EVIDENCE/snapshot-start.json" \
  | tee "$EVIDENCE/outputs.txt"
# shellcheck disable=SC1091
source "$EVIDENCE/outputs.txt"
mark "outputs=$count"
mark "output_names=$names"
if [[ "$count" -ge 2 && "$real" == "yes" ]]; then
  mark "outputs_reais=ok"
elif [[ "$REQUIRE_TWO" == "1" ]]; then
  mark "outputs_reais=fail"
  fail=1
else
  mark "outputs_reais=not_available"
fi

# --- hotplug físico com janelas abertas --------------------------------------
echo "FASE 2/4 HOTPLUG: desplugue e replugue o cabo do segundo monitor agora (${HOTPLUG_TIMEOUT}s)."
# Espera vigilante em vez de contagem às cegas: detecta o hotplug no instante em
# que ele aparece no log (e diz o que já foi visto), para a fase não expirar por
# segundos de antecedência quando o cabo é mexido rápido.
left="$HOTPLUG_TIMEOUT"
while [[ "$left" -gt 0 ]]; do
  plain
  python3 "$ROOT/scripts/lib/m1_11_tty.py" markers "$EVIDENCE/compositor-plain.log" \
    > "$EVIDENCE/markers-hotplug.txt" 2>/dev/null || true
  if grep -q '^hotplug=ok$' "$EVIDENCE/markers-hotplug.txt"; then
    echo "  hotplug detectado: conector removido e adicionado com janelas abertas."
    break
  fi
  seen="$(grep -o 'hotplug_removed=[0-9]*\|hotplug_added=[0-9]*' "$EVIDENCE/markers-hotplug.txt" 2>/dev/null | tr '\n' ' ')"
  echo "  aguardando hotplug... ${left}s restantes (${seen:-nenhum evento; desplugue e replugue o cabo}) — não saia: vêm depois crash do host e matriz"
  step=5
  [[ "$left" -lt 5 ]] && step="$left"
  sleep "$step"
  left=$((left - step))
done
plain
python3 "$ROOT/scripts/lib/m1_11_tty.py" markers "$EVIDENCE/compositor-plain.log" \
  | tee "$EVIDENCE/markers-hotplug.txt"
# shellcheck disable=SC1091
source "$EVIDENCE/markers-hotplug.txt"
mark "hotplug=$hotplug"
mark "scanouts=$scanouts"
mark "shell_hosts=$hosts"
mark "shell_host_outputs=$host_outputs"
# Ponteiro visível é parte do aceite: na sessão de 2026-12-01 ele não apareceu
# em nenhum quadro, porque nada no compositor desenhava o cursor no DRM.
mark "cursor=$cursor"
if [[ "$cursor" == "fail" ]]; then fail=1; fi
if [[ "$REQUIRE_TWO" == "1" && "$hotplug" != "ok" ]]; then fail=1; fi
# Conta outputs distintos, não linhas de log: o restart deliberado abaixo (ou
# um hotplug) adiciona linhas sem criar um novo output. Dois CRTCs ativos são
# parte do mesmo aceite e não podem passar despercebidos no status final.
if [[ "$count" -ge 2 && "$scanouts" -ge 2 && "$host_output_count" -eq "$count" ]]; then
  mark "host_por_output=ok"
else
  mark "host_por_output=fail"
  if [[ "$REQUIRE_TWO" == "1" ]]; then fail=1; fi
fi

# --- captura sequencial em DRM ------------------------------------------------
# Janela da captura medida na execução real: com `EVERY=40, MAX=200` os 200
# quadros se esgotaram em 48 s (redraw nº 8000 ≈ 167 redraws/s), ainda durante a
# espera do hotplug — a matriz ficou fora dos PPMs. `EVERY=150, MAX=260` cobre
# ~39000 redraws, mais que a sessão inteira (~168 s ≈ 28000 redraws), com ~1,6 GB.
captures="$(find "$EVIDENCE/captures" -name '*.ppm' | wc -l)"
mark "capturas_ppm=$captures"
mark "captura_janela=every=150,max=260"
if [[ "$captures" -gt 0 ]]; then
  mark "captura_drm=ok"
else
  mark "captura_drm=fail"
  fail=1
fi

# --- compositor vivo antes do crash -------------------------------------------
# Se o compositor já caiu (atalho pressionado, queda real), nada abaixo mede
# hardware. Marcar a causa é mais honesto que rodar drivers contra socket morto.
alive=1
if python3 "$ROOT/scripts/lib/m1_11_ipc.py" snapshot "$IPC_SOCK" \
  > "$EVIDENCE/snapshot-pre-crash.json" 2>"$EVIDENCE/ipc-error.txt"; then
  mark "ipc_vivo=ok"
else
  alive=0
  mark "ipc_vivo=fail"
  echo "  compositor sem IPC: $(cat "$EVIDENCE/ipc-error.txt" 2>/dev/null | head -1)"
  fail=1
fi
windows_before="$(python3 "$ROOT/scripts/lib/m1_11_tty.py" windows "$EVIDENCE/snapshot-pre-crash.json" || echo 0)"
mark "janelas_clientes=$windows_before"

# --- crash do host em DRM < 2 s ----------------------------------------------
echo "FASE 3/4 CRASH: matando um fw-shell-host (a tela do shell pisca ~1s; os clientes ficam)."
host_list="$(python3 "$ROOT/scripts/lib/m1_11_tty.py" host-pids "$HOST" || true)"
host_count="$(printf '%s\n' "$host_list" | grep -c . || true)"
mark "hosts_vivos=$host_count"
host_pid="$(printf '%s\n' "$host_list" | head -1)"
if [[ "$alive" -eq 1 && -n "$host_pid" ]]; then
  before_hosts="$(grep -c 'fw-shell-host iniciado pelo compositor' "$EVIDENCE/compositor-plain.log" || true)"
  start_ns="$(date +%s%N)"
  # O host pode ter morrido entre a leitura de /proc e o kill: a detecção de
  # restart abaixo é o que decide, e um kill que falha não pode abortar o ensaio.
  kill -KILL "$host_pid" 2>/dev/null || true
  restarted=0
  end_ns="$start_ns"
  for _ in $(seq 1 80); do
    plain
    now_hosts="$(grep -c 'fw-shell-host iniciado pelo compositor' "$EVIDENCE/compositor-plain.log" || true)"
    if [[ "$now_hosts" -gt "$before_hosts" ]]; then
      restarted=1
      end_ns="$(date +%s%N)"
      break
    fi
    sleep 0.05
  done
  if [[ "$restarted" -eq 1 ]]; then
    ms="$(python3 "$ROOT/scripts/lib/m1_11_tty.py" ms "$start_ns" "$end_ns")"
    mark "host_restart_ms=$ms"
    if [[ "$ms" -lt 2000 ]]; then
      mark "host_crash_restart=ok"
    else
      mark "host_crash_restart=fail"
      fail=1
    fi
    # Regra da arquitetura: matar o host não encerra nem desmapeia clientes.
    after_windows=0
    if python3 "$ROOT/scripts/lib/m1_11_ipc.py" snapshot "$IPC_SOCK" \
      > "$EVIDENCE/snapshot-post-crash.json" 2>/dev/null; then
      after_windows="$(python3 "$ROOT/scripts/lib/m1_11_tty.py" windows "$EVIDENCE/snapshot-post-crash.json" || echo 0)"
    fi
    mark "janelas_apos_crash=$after_windows"
    if [[ "$windows_before" -gt 0 && "$after_windows" -ge "$windows_before" ]]; then
      mark "clientes_preservados=ok"
    else
      mark "clientes_preservados=fail"
      fail=1
    fi
  else
    mark "host_crash_restart=fail"
    fail=1
  fi
else
  mark "host_crash_restart=not_tested"
  echo "  nenhum fw-shell-host encontrado em /proc (binário procurado: $HOST)"
  fail=1
fi

# --- matriz COMPAT nível 1 por classe ----------------------------------------
matrix="$EVIDENCE/matrix.txt"
: > "$matrix"
if [[ "$alive" -ne 1 ]]; then
  mark "classes=0"
  mark "matriz_drm=not_tested"
  mark "kill_fallback=0"
else
  echo "FASE 4/4 MATRIZ: abrir/mover/redimensionar/fechar por classe (~2 min, não mexa no mouse)."
  while read -r app_id clazz pidfile; do
    app_pid="$(cat "$EVIDENCE/$pidfile" 2>/dev/null || echo 0)"
    echo "== $clazz ($app_id)"
    status=0
    line="$(python3 "$ROOT/scripts/lib/m1_11_level1.py" \
      "$IPC_SOCK" "$CONTROL_SOCK" "$EVIDENCE" "$app_id" "$clazz" "$app_pid" \
      2>"$EVIDENCE/matrix-$clazz.log")" || status=$?
    if [[ -z "$line" ]]; then
      # Driver morreu (compositor/socket perdidos): vira fail explícito, com a
      # causa no log da classe — nunca uma linha vazia interpretada como ok.
      line="open=fail move=fail resize=fail close=fail driver_code=$status"
      echo "   driver saiu com code=$status; stderr em matrix-$clazz.log"
    fi
    echo "$clazz $line" | tee -a "$matrix"
    if [[ "$status" -ne 0 && "$status" -ne 3 ]]; then fail=1; fi
  done <<'EOF'
org.gnome.TextEditor csd-gtk4 gnome.pid
org.kde.kate ssd-qt kate.pid
org.gnome.Evince csd-gtk3 evince.pid
google-chrome csd-chrome chrome.pid
EOF
  # shellcheck disable=SC1091
  source <(python3 "$ROOT/scripts/lib/m1_11_tty.py" matrix "$matrix")
  mark "classes=$classes"
  mark "matriz_drm=$matriz"
  mark "kill_fallback=$kill_fallback_classes"
  if [[ "$matriz" != "ok" ]]; then fail=1; fi
fi
# Destinos IPC mortos não podem acumular: cada conexão caída é removida da lista
# de envio. A execução de 2026-12-01 (19:42) deixou 2 hosts mortos no `Vec` e
# produziu 38.987 avisos de Broken pipe. O shell abre e fecha conexões curtas a
# cada rodada de comandos, o que dá dezenas de avisos transitórios — o que
# distingue saúde de vazamento é quantas conexões aceitas ficaram sem remoção
# (só os hosts vivos podem estar pendentes). `plain` antes da leitura: sem ele o
# arquivo ainda é o da fase do hotplug e a medição sai subestimada.
plain
ipc_markers="$EVIDENCE/ipc-markers.txt"
if python3 "$ROOT/scripts/lib/m1_11_tty.py" ipc "$EVIDENCE/compositor-plain.log" \
  "$host_count" > "$ipc_markers"; then
  # shellcheck disable=SC1091
  source "$ipc_markers"
else
  ipc_conexoes=0
  ipc_removidos=0
  ipc_pendentes=0
  ipc_send_falhas=0
  ipc_limpo="error"
  fail=1
fi
mark "ipc_conexoes=$ipc_conexoes"
mark "ipc_removidos=$ipc_removidos"
mark "ipc_pendentes=$ipc_pendentes"
mark "ipc_send_falhas=$ipc_send_falhas"
mark "ipc_limpo=$ipc_limpo"
if [[ "$ipc_limpo" == "fail" ]]; then
  fail=1
fi
mark "fail=$fail"
# Menus de janela em GTK4/Chrome ficam como não testados (o menu é do cliente).
mark "menu_gtk4_chrome=not_tested"
# Total de PPMs depois da matriz + o delta desde antes do crash: é o que prova
# que a janela de captura cobriu os arrastos sobrepostos (Gate G1 em DRM).
captures_final="$(find "$EVIDENCE/captures" -name '*.ppm' | wc -l)"
mark "capturas_ppm_total=$captures_final"
mark "capturas_durante_matriz=$((captures_final - captures))"

python3 "$ROOT/scripts/lib/m1_11_ipc.py" snapshot "$IPC_SOCK" \
  > "$EVIDENCE/snapshot-final.json" 2>/dev/null || true
plain
echo "FINAL: falha=$fail — encerrando e restaurando VT$RESTORE_VT"
exit "$fail"
