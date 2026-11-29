#!/usr/bin/env bash
# Spike real: três sessões TTY, encerradas por atalho, SSH e watchdog.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EVIDENCE="${FW_SUITE_LOG_DIR:-$ROOT/target/m0-08/drm-tty}"
if [[ -n "${FW_SUITE_TEST_NAME:-}" ]]; then
  EVIDENCE="$EVIDENCE/${FW_SUITE_TEST_NAME%.sh}"
fi
BIN="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
CLIENT="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
mkdir -p "$EVIDENCE"
chmod 0700 "$EVIDENCE"

if [[ "${FW_DRM_TTY_TEST:-0}" != "1" ]]; then
  echo "SKIP: ensaio destrutivo de VT não solicitado; defina FW_DRM_TTY_TEST=1 em uma TTY livre."
  echo "Também são obrigatórios FW_DRM_SSH_TARGET, FW_DRM_RESTORE_VT, Ctrl+Alt+Shift+Esc físico e watchdog."
  exit 77
fi
if [[ "${FW_DRM_TTY_SIMULATION:-0}" != "1" && "${FW_DRM_RESTORE_PROBE_ONLY:-0}" != "1" ]]; then
  cat >&2 <<'EOF'
O ensaio DRM/TTY completo continua bloqueado. Nenhum VT foi trocado.
Use scripts/test-m0-08-tty.sh --restore-probe para executar somente a sonda
de uma sessão com parada automática por SSH e validação da restauração KMS.
EOF
  exit 1
fi
if [[ -z "${FW_DRM_SSH_TARGET:-}" || -z "${FW_DRM_RESTORE_VT:-}" ]]; then
  echo "FW_DRM_SSH_TARGET e FW_DRM_RESTORE_VT são obrigatórios antes de abrir DRM" >&2
  exit 1
fi
for command in ssh socat setsid chvt fgconsole; do
  command -v "$command" >/dev/null || { echo "dependência ausente: $command" >&2; exit 1; }
done
[[ -x "$BIN" && -x "$CLIENT" ]] || { echo "binários do compositor/cliente ausentes" >&2; exit 1; }
TTY_DEVICE="$(tty 2>/dev/null || true)"
if [[ ! "$TTY_DEVICE" =~ ^/dev/tty[0-9]+$ ]]; then
  echo "execute este caso com stdin em uma TTY real e livre; stdin atual: ${TTY_DEVICE:-desconhecido}" >&2
  exit 1
fi
TEST_VT="${TTY_DEVICE#/dev/tty}"
RESTORE_VT="$FW_DRM_RESTORE_VT"
if [[ ! "$RESTORE_VT" =~ ^[0-9]+$ || "$RESTORE_VT" == "$TEST_VT" ]]; then
  echo "FW_DRM_RESTORE_VT deve indicar outro VT válido, normalmente o desktop de origem" >&2
  exit 1
fi
ACTIVE_VT="$(fgconsole)"
[[ "$ACTIVE_VT" == "$TEST_VT" ]] || {
  echo "o VT ativo ($ACTIVE_VT) não é a TTY de teste ($TEST_VT)" >&2
  exit 1
}

SSH=(ssh -o BatchMode=yes -o ConnectTimeout=5)
SSH_TRANSPORT=nova_autenticação_não_interativa
if [[ -n "${FW_DRM_SSH_CONTROL_PATH:-}" ]]; then
  [[ -S "$FW_DRM_SSH_CONTROL_PATH" ]] || {
    echo "o socket SSH informado em FW_DRM_SSH_CONTROL_PATH não existe" >&2
    exit 1
  }
  SSH+=(-o ControlMaster=no -o "ControlPath=$FW_DRM_SSH_CONTROL_PATH")
  SSH_TRANSPORT=conexão_persistente_reutilizada
fi
SSH+=("$FW_DRM_SSH_TARGET")
"${SSH[@]}" true
"${SSH[@]}" 'command -v socat >/dev/null'
if ! "${SSH[@]}" "test -d '$ROOT' && test -x '$BIN'"; then
  echo "o destino SSH precisa alcançar ESTE mesmo host e o mesmo checkout/binários" >&2
  exit 1
fi
echo "ssh_preflight=ok same_host=ok transport=$SSH_TRANSPORT" | tee "$EVIDENCE/ssh-preflight.txt"

preflight_vt_restore() {
  if ! chvt "$RESTORE_VT"; then
    echo "não foi possível ativar o VT de restauração antes do DRM" >&2
    return 1
  fi
  local active
  active="$(fgconsole)" || { chvt "$TEST_VT" 2>/dev/null || true; return 1; }
  if [[ "$active" != "$RESTORE_VT" ]]; then
    echo "VT_WAITACTIVE falhou para o VT de restauração ($active != $RESTORE_VT)" >&2
    chvt "$TEST_VT" 2>/dev/null || true
    return 1
  fi
  if ! chvt "$TEST_VT"; then
    echo "não foi possível voltar ao VT de teste; host deixado no VT de restauração" >&2
    return 1
  fi
  active="$(fgconsole)" || return 1
  [[ "$active" == "$TEST_VT" ]] || {
    echo "VT_WAITACTIVE falhou ao voltar à TTY de teste" >&2
    return 1
  }
  echo "vt_roundtrip=ok test=$TEST_VT restore=$RESTORE_VT" | tee "$EVIDENCE/vt-preflight.txt"
}
preflight_vt_restore

CURRENT_PID=''
WATCHDOG_PID=''
CURRENT_CONTROL=''
WATCHDOG_SECONDS="${FW_DRM_WATCHDOG_SECONDS:-10}"
PROBE_VISIBLE_SECONDS="${FW_DRM_PROBE_VISIBLE_SECONDS:-3}"
[[ "$PROBE_VISIBLE_SECONDS" =~ ^[0-9]+$ ]] || {
  echo "FW_DRM_PROBE_VISIBLE_SECONDS deve ser um inteiro não negativo" >&2
  exit 2
}

activate_vt() {
  local vt="$1"
  for _ in $(seq 1 100); do
    chvt "$vt" 2>/dev/null || true
    if [[ "$(fgconsole 2>/dev/null || true)" == "$vt" ]]; then
      return 0
    fi
    sleep 0.1
  done
  echo "VT_WAITACTIVE falhou para o VT $vt (ativo: $(fgconsole 2>/dev/null || echo desconhecido))" >&2
  return 1
}

restore_vt() {
  local origin="$1"
  if activate_vt "$RESTORE_VT"; then
    printf 'vt_restore=ok origin=%s vt=%s\n' "$origin" "$RESTORE_VT" | tee -a "$EVIDENCE/vt-restore.txt"
  else
    printf 'vt_restore=FAIL origin=%s vt=%s\n' "$origin" "$RESTORE_VT" | tee -a "$EVIDENCE/vt-restore.txt" >&2
    return 1
  fi
}

stop_watchdog() {
  if [[ -n "$WATCHDOG_PID" ]]; then
    kill -TERM -- "-$WATCHDOG_PID" 2>/dev/null || true
    wait "$WATCHDOG_PID" 2>/dev/null || true
    WATCHDOG_PID=''
  fi
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  if [[ -n "$CURRENT_CONTROL" && -S "$CURRENT_CONTROL" ]]; then
    printf 'stop\n' | socat - "UNIX-SENDTO:$CURRENT_CONTROL" 2>/dev/null || true
  fi
  if [[ -n "$CURRENT_PID" ]]; then
    kill -TERM -- "-$CURRENT_PID" 2>/dev/null || true
    sleep 1
    kill -KILL -- "-$CURRENT_PID" 2>/dev/null || true
    wait "$CURRENT_PID" 2>/dev/null || true
    CURRENT_PID=''
  fi
  stop_watchdog
  restore_vt cleanup || status=1
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

start_watchdog() {
  local pid="$1" control="$2" log="$3"
  setsid bash -c '
    pid="$1"; control="$2"; timeout="$3"; log="$4"; restore_vt="$5"
    sleep "$timeout"
    printf "watchdog disparado após %ss\n" "$timeout" >> "$log"
    if kill -0 "$pid" 2>/dev/null; then
      printf "stop\n" | socat - "UNIX-SENDTO:$control" 2>/dev/null || true
      sleep 5
      if kill -0 "$pid" 2>/dev/null; then
        kill -TERM "$pid" 2>/dev/null || true
      fi
      sleep 3
      if kill -0 "$pid" 2>/dev/null; then
        kill -KILL "$pid" 2>/dev/null || true
      fi
    else
      echo "watchdog_process_already_exited=1" >> "$log"
    fi
    if chvt "$restore_vt"; then
      echo "watchdog_restore_vt=ok" >> "$log"
    else
      echo "watchdog_restore_vt=FAIL" >> "$log"
      exit 1
    fi
  ' _ "$pid" "$control" "$WATCHDOG_SECONDS" "$log" "$RESTORE_VT" &
  WATCHDOG_PID=$!
  echo "watchdog_pid=$WATCHDOG_PID timeout=$WATCHDOG_SECONDS" >> "$log"
}

start_case() {
  local name="$1"
  activate_vt "$TEST_VT" || { echo "não foi possível reativar o VT de teste" >&2; return 1; }
  sleep 1
  CURRENT_CONTROL="$EVIDENCE/$name.sock"
  local log="$EVIDENCE/$name.log"
  rm -f "$CURRENT_CONTROL"
  : >"$log"
  setsid env RUST_LOG=fw_compositor=debug,smithay=info,smithay::backend::drm::device::atomic=debug \
    "$BIN" --backend drm --control-socket "$CURRENT_CONTROL" \
    --command "$CLIENT" --solid >>"$log" 2>&1 &
  CURRENT_PID=$!
  start_watchdog "$CURRENT_PID" "$CURRENT_CONTROL" "$log"
}

client_frame_matches_vblank() {
  sed $'s/\033\\[[0-9;]*[[:alpha:]]//g' "$1" | awk '
    /VBlank DRM concluiu quadro submetido/ {
      if (match($0, /frame=[0-9]+/)) vblank = substr($0, RSTART, RLENGTH)
    }
    /callbacks do quadro DRM enviados após VBlank/ {
      if (match($0, /frame=[0-9]+/)) callback = substr($0, RSTART, RLENGTH)
      if (callback != "" && callback == vblank) matched = 1
    }
    /primeiro quadro do cliente confirmado pelo compositor/ {
      if (matched) found = 1
    }
    END { exit(found ? 0 : 1) }
  '
}

wait_ready() {
  local name="$1"
  local log="$EVIDENCE/$name.log"
  for _ in $(seq 1 200); do
    if grep -q 'primeiro quadro do cliente confirmado pelo compositor' "$log" \
      && client_frame_matches_vblank "$log"; then
      echo "${name}_client_frame_matching_vblank=1" >> "$EVIDENCE/progress.txt"
      return 0
    fi
    if ! kill -0 "$CURRENT_PID" 2>/dev/null; then
      echo "compositor $name encerrou antes de apresentar o cliente no VBlank" >&2
      cat "$log" >&2
      return 1
    fi
    sleep 0.1
  done
  echo "timeout esperando buffer do cliente + VBlank em $name" >&2
  cat "$log" >&2
  return 1
}

finish_watchdog() {
  local log="$1"
  if grep -q 'watchdog disparado' "$log"; then
    set +e
    wait "$WATCHDOG_PID"
    local status=$?
    set -e
    WATCHDOG_PID=''
    [[ "$status" -eq 0 ]] || { echo "watchdog falhou ao restaurar o VT" >&2; return 1; }
  else
    stop_watchdog
  fi
}

CASE_STATUS=''
wait_exit() {
  local name="$1"
  local log="$EVIDENCE/$name.log"
  local attempts=$(( (WATCHDOG_SECONDS + 15) * 5 ))
  CASE_STATUS=''
  for ((i = 0; i < attempts; i++)); do
    if ! kill -0 "$CURRENT_PID" 2>/dev/null; then
      set +e
      wait "$CURRENT_PID"
      CASE_STATUS=$?
      set -e
      break
    fi
    sleep 0.2
  done
  [[ -n "$CASE_STATUS" ]] || { echo "compositor $name não encerrou nem pelo watchdog" >&2; return 1; }
  finish_watchdog "$log"
  kill -TERM -- "-$CURRENT_PID" 2>/dev/null || true
  CURRENT_PID=''
  echo "${name}_exit_status=$CASE_STATUS" >> "$EVIDENCE/progress.txt"
  [[ "$CASE_STATUS" -eq 0 ]] || { cat "$log" >&2; return 1; }
  if ! grep -q 'estado KMS anterior capturado antes do modeset' "$log"; then
    echo "compositor $name não capturou o estado KMS antes de modificar os conectores" >&2
    return 1
  fi
  if ! grep -q 'estado KMS anterior restaurado explicitamente via CRTC/framebuffer' "$log"; then
    echo "compositor $name não comprovou a restauração KMS explícita" >&2
    return 1
  fi
  if grep -q 'Device still active, trying to restore previous state' "$log"; then
    echo "compositor $name alcançou o Drop atômico inesperado após a restauração explícita" >&2
    return 1
  fi
  if grep -q 'Failed to restore previous state' "$log"; then
    echo "compositor $name falhou ao restaurar o estado KMS anterior" >&2
    return 1
  fi
  if ! grep -q 'recursos DRM/GBM/EGL e sessão libseat liberados após o Drop do dispositivo' "$log"; then
    echo "compositor $name não concluiu a liberação DRM/libseat no caminho esperado" >&2
    return 1
  fi
  if ! grep -q 'compositor encerrado' "$log"; then
    echo "compositor $name não confirmou o encerramento ordenado" >&2
    return 1
  fi
}

run_ssh_case() {
  local name="$1"
  local visible_seconds="${2:-0}"
  start_case "$name"
  wait_ready "$name"
  if (( visible_seconds > 0 )); then
    echo "${name}_visible_seconds=$visible_seconds" >> "$EVIDENCE/progress.txt"
    sleep "$visible_seconds"
    if ! kill -0 "$CURRENT_PID" 2>/dev/null; then
      echo "compositor $name encerrou durante o período visível antes da parada SSH" >&2
      cat "$EVIDENCE/$name.log" >&2
      return 1
    fi
  fi
  "${SSH[@]}" "printf 'stop\\n' | socat - 'UNIX-SENDTO:$CURRENT_CONTROL'" >"$EVIDENCE/$name-ssh-stop.log" 2>&1
  wait_exit "$name"
  if ! grep -q 'encerramento remoto solicitado pelo socket de controle' "$EVIDENCE/$name.log"; then
    echo "a sessão $name encerrou sem confirmar a parada solicitada por SSH" >&2
    return 1
  fi
  if grep -q 'watchdog disparado' "$EVIDENCE/$name.log"; then
    echo "o caso $name foi satisfeito pelo watchdog, não pelo SSH" >&2
    return 1
  fi
}

printf 'tty=%s\ntest_vt=%s\nrestore_vt=%s\nssh_target=%s\n' \
  "$TTY_DEVICE" "$TEST_VT" "$RESTORE_VT" "$FW_DRM_SSH_TARGET" > "$EVIDENCE/environment.txt"
: > "$EVIDENCE/progress.txt"
: > "$EVIDENCE/vt-restore.txt"

if [[ "${FW_DRM_RESTORE_PROBE_ONLY:-0}" == "1" ]]; then
  printf '\nSonda de restauração: UMA tela verde por %ss, depois parada automática por SSH.\n' "$PROBE_VISIBLE_SECONDS"
  printf 'Não pressione teclas nem troque de VT; o watchdog de contingência é %ss.\n' "$WATCHDOG_SECONDS"
  sleep 5
  run_ssh_case restore-probe "$PROBE_VISIBLE_SECONDS"
  restore_vt final
  {
    echo "restore_probe=ok"
    echo "real_client=fw-testclient --solid"
    echo "client_frame_matching_vblank=observado"
    echo "ssh_remote_stop=ok_sem_watchdog"
    echo "kms_restore=explicit_crtc_framebuffer_ok"
    echo "kms_restore_error=ausente"
    echo "vt_restore=ok"
    echo "scope=sonda de uma sessão; não é o aceite completo M0-08"
  } | tee "$EVIDENCE/result.txt"
  exit 0
fi

printf '\nA primeira sessão exibirá uma tela verde. Ao vê-la, aguarde dois segundos e\n'
printf 'pressione fisicamente Ctrl+Alt+Shift+Esc. O watchdog independente encerrará em %ss.\n' \
  "$WATCHDOG_SECONDS"
printf 'Entre as sessões, o VT de origem reaparecerá por 3s; não interaja com ele.\n'
printf 'As duas próximas telas verdes serão encerradas automaticamente por SSH e watchdog.\n'
sleep 5
start_case emergency
wait_ready emergency
wait_exit emergency
grep -q 'atalho de emergência Ctrl+Alt+Shift+Esc recebido' "$EVIDENCE/emergency.log" || {
  echo "a primeira sessão não comprovou saída pelo atalho" >&2
  exit 1
}
if grep -Eq 'watchdog disparado|encerramento remoto solicitado' "$EVIDENCE/emergency.log"; then
  echo "a primeira sessão terminou pelo watchdog/remoto, não pelo atalho" >&2
  exit 1
fi
restore_vt between_emergency_ssh
sleep 3

run_ssh_case ssh
restore_vt between_ssh_watchdog
sleep 3

printf '\nA terceira tela verde permanecerá por até %ss. Não pressione teclas nem troque de VT:\n' "$WATCHDOG_SECONDS"
printf 'o watchdog a encerrará e restaurará o VT %s automaticamente.\n' "$RESTORE_VT"
start_case watchdog
wait_ready watchdog
wait_exit watchdog
if ! grep -q 'watchdog disparado' "$EVIDENCE/watchdog.log"; then
  echo "a terceira sessão encerrou antes do watchdog; troca manual de VT ou perda de DRM invalida este caso" >&2
  exit 1
fi
if ! grep -q 'encerramento remoto solicitado pelo socket de controle' "$EVIDENCE/watchdog.log"; then
  echo "o watchdog disparou, mas o compositor não confirmou a parada pelo socket" >&2
  exit 1
fi
if ! grep -q 'watchdog_restore_vt=ok' "$EVIDENCE/watchdog.log"; then
  echo "o watchdog não confirmou a restauração do VT $RESTORE_VT" >&2
  exit 1
fi

restore_vt final
{
  echo "drm_tty=ok"
  echo "real_client=fw-testclient --solid"
  echo "client_frame_matching_vblank=observado_nas_três_sessões"
  echo "emergency_shortcut=ok"
  echo "ssh_remote_stop=ok_sem_watchdog"
  echo "watchdog=disparo_e_restauração_comprovados"
  echo "vt_restore=ok"
  echo "scope=um dispositivo/conector/output; sem hotplug ou multi-output"
} | tee "$EVIDENCE/result.txt"
