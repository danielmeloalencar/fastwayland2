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

LOCAL_SHORTCUT_ONLY="${FW_DRM_LOCAL_SHORTCUT_ONLY:-0}"
FULL_MODE="${FW_DRM_TTY_FULL:-0}"
PROBE_ONLY="${FW_DRM_RESTORE_PROBE_ONLY:-0}"
SIMULATION="${FW_DRM_TTY_SIMULATION:-0}"
if [[ "${FW_DRM_TTY_TEST:-0}" != "1" ]]; then
  echo "SKIP: ensaio destrutivo de VT não solicitado; defina FW_DRM_TTY_TEST=1 em uma TTY livre."
  echo "Também são obrigatórios FW_DRM_RESTORE_VT, Super+Shift+E físico e watchdog."
  exit 77
fi
if [[ "$SIMULATION" != "1" && "$PROBE_ONLY" != "1" \
  && "$LOCAL_SHORTCUT_ONLY" != "1" && "$FULL_MODE" != "1" ]]; then
  cat >&2 <<'EOF'
Modo não selecionado. Default = sonda de uma sessão; o completo exige opt-in.
Use scripts/test-m0-08-tty.sh --restore-probe (uma sessão, parada por SSH) ou
--local-shortcut (uma sessão, sem SSH: atalho físico + watchdog).
Para três sessões: FW_DRM_TTY_FULL=1 ... --full (somente com supervisão).
EOF
  exit 1
fi
# Nunca misturar modos reais. `simulation` é apenas o harness de mocks e pode
# acompanhar um modo (ou, sozinho, exercitar o fluxo completo com mocks).
selected=0
for flag in "$PROBE_ONLY" "$LOCAL_SHORTCUT_ONLY" "$FULL_MODE"; do
  [[ "$flag" == "1" ]] && selected=$((selected + 1))
done
if (( selected > 1 )) || [[ "$SIMULATION" != "1" && "$selected" != "1" ]]; then
  echo "modos DRM/TTY conflitantes ou ausentes (simulation=$SIMULATION probe=$PROBE_ONLY local=$LOCAL_SHORTCUT_ONLY full=$FULL_MODE)" >&2
  exit 1
fi
if [[ -z "${FW_DRM_RESTORE_VT:-}" ]]; then
  echo "FW_DRM_RESTORE_VT é obrigatório antes de abrir DRM" >&2
  exit 1
fi
if [[ "$LOCAL_SHORTCUT_ONLY" != "1" && -z "${FW_DRM_SSH_TARGET:-}" ]]; then
  echo "FW_DRM_SSH_TARGET é obrigatório na sonda por SSH" >&2
  exit 1
fi
for command in ssh socat setsid chvt fgconsole loginctl journalctl fuser lsof timeout awk mktemp comm strace; do
  command -v "$command" >/dev/null || { echo "dependência ausente: $command" >&2; exit 1; }
done
[[ -x "$BIN" && -x "$CLIENT" ]] || { echo "binários do compositor/cliente ausentes" >&2; exit 1; }
TTY_DEVICE="$(tty 2>/dev/null || true)"
# Apenas mocks locais: permite exercitar o runner sem VT física. Nunca usar
# este opt-in em hardware; o modo completo continua exigindo revisão separada.
if [[ "${FW_DRM_TTY_SIMULATION:-0}" == "1" && -n "${FW_DRM_FAKE_TTY_DEVICE:-}" ]]; then
  TTY_DEVICE="$FW_DRM_FAKE_TTY_DEVICE"
fi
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

if [[ "$LOCAL_SHORTCUT_ONLY" == "1" ]]; then
  SSH=()
  SSH_TRANSPORT='sem_ssh atalho_fisico_mais_watchdog'
  echo "ssh_preflight=skip_mode=local_shortcut transport=$SSH_TRANSPORT" \
    | tee "$EVIDENCE/ssh-preflight.txt"
else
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
fi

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
DIAGNOSTICS_PID=''
CURRENT_CONTROL=''
CONTROL_DIR="${FW_DRM_CONTROL_DIR:-}"
CONTROL_DIR_CREATED=0
if [[ -z "$CONTROL_DIR" ]]; then
  for base in /tmp/opencode "${TMPDIR:-/tmp}" /tmp; do
    if [[ -d "$base" && -w "$base" ]]; then
      CONTROL_DIR="$(mktemp -d "$base/fw-m0-08-ctl.XXXXXXXX")" && {
        CONTROL_DIR_CREATED=1
        break
      }
    fi
  done
fi
[[ -n "$CONTROL_DIR" && -d "$CONTROL_DIR" && -w "$CONTROL_DIR" ]] || {
  echo "diretório curto para sockets de controle indisponível" >&2
  exit 1
}
# SUN_LEN tem 108 bytes incluindo o NUL; nomes longos derrubam o compositor
# antes de abrir DRM (foi o que aconteceu na sonda local de 2026-11-29).
longest="$CONTROL_DIR/local-shortcut.sock"
if (( ${#longest} > 107 )); then
  echo "caminho do socket de controle longo demais (${#longest} bytes)" >&2
  exit 1
fi
WATCHDOG_SECONDS="${FW_DRM_WATCHDOG_SECONDS:-10}"
PROBE_VISIBLE_SECONDS="${FW_DRM_PROBE_VISIBLE_SECONDS:-3}"
PROBE_MARGIN_SECONDS="${FW_DRM_PROBE_MARGIN_SECONDS:-2}"
WATCHDOG_ARM_MARKER='primeiro quadro do cliente confirmado pelo compositor'
[[ "$WATCHDOG_SECONDS" =~ ^[0-9]+$ ]] || {
  echo "FW_DRM_WATCHDOG_SECONDS deve ser um inteiro positivo" >&2
  exit 2
}
[[ "$PROBE_VISIBLE_SECONDS" =~ ^[0-9]+$ ]] || {
  echo "FW_DRM_PROBE_VISIBLE_SECONDS deve ser um inteiro não negativo" >&2
  exit 2
}
[[ "$PROBE_MARGIN_SECONDS" =~ ^[0-9]+$ ]] || {
  echo "FW_DRM_PROBE_MARGIN_SECONDS deve ser um inteiro não negativo" >&2
  exit 2
}
# O watchdog só começa a contar depois do frame do cliente. Mesmo assim ele
# precisa ficar além da janela visível + parada por SSH: sobrepor os dois
# caminhos invalida a evidência de "sem watchdog".
if (( WATCHDOG_SECONDS <= PROBE_VISIBLE_SECONDS + PROBE_MARGIN_SECONDS )); then
  echo "watchdog=${WATCHDOG_SECONDS}s não deixa margem para ${PROBE_VISIBLE_SECONDS}s visíveis + ${PROBE_MARGIN_SECONDS}s de parada SSH" >&2
  exit 2
fi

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

vt_session_id() {
  loginctl list-sessions --no-legend 2>/dev/null \
    | awk -v tty="tty$1" '{ for (i = 1; i <= NF; i++) if ($i == tty) { print $1; exit } }'
}

restore_vt() {
  local origin="$1" method='' sid
  sid="$(vt_session_id "$RESTORE_VT")"
  # Handoff coordenado pelo logind (SwitchTo) antes de chvt cru.
  if [[ -n "$sid" ]] && loginctl activate "$sid" >/dev/null 2>&1; then
    for _ in $(seq 1 100); do
      if [[ "$(fgconsole 2>/dev/null || true)" == "$RESTORE_VT" ]]; then
        method=logind_activate
        break
      fi
      sleep 0.1
    done
  fi
  if [[ -z "$method" ]] && activate_vt "$RESTORE_VT"; then
    method=chvt
  fi
  if [[ -n "$method" ]]; then
    printf 'vt_restore=ok origin=%s vt=%s method=%s\n' \
      "$origin" "$RESTORE_VT" "$method" | tee -a "$EVIDENCE/vt-restore.txt"
  else
    printf 'vt_restore=FAIL origin=%s vt=%s\n' "$origin" "$RESTORE_VT" \
      | tee -a "$EVIDENCE/vt-restore.txt" >&2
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

stop_diagnostics() {
  if [[ -n "$DIAGNOSTICS_PID" ]]; then
    kill -TERM -- "-$DIAGNOSTICS_PID" 2>/dev/null || true
    wait "$DIAGNOSTICS_PID" 2>/dev/null || true
    DIAGNOSTICS_PID=''
  fi
}

gdm_session_ids() {
  loginctl list-sessions --no-legend 2>/dev/null \
    | awk '$3 == "Debian-gdm" || $5 == "greeter" { print $1 }' \
    | sort
}

# A sonda local de 2026-11-29 só mostrou o GDM alguns segundos depois do
# retorno ao desktop. Um `result.txt` imediato não teria detectado isso.
observe_session_stability() {
  local seconds="${FW_DRM_POST_OBSERVE_SECONDS:-10}"
  local deadline=$((SECONDS + seconds))
  while (( SECONDS < deadline )); do
    local current new_ids
    current="$(gdm_session_ids)"
    new_ids="$(comm -13 \
      <(printf '%s\n' "$GDM_SESSIONS_BEFORE") \
      <(printf '%s\n' "$current") | sed '/^$/d')"
    if [[ -n "$new_ids" ]]; then
      printf 'session_stability=FAIL novas_sessoes_gdm=%s\n' \
        "$(printf '%s' "$new_ids" | tr '\n' ',')" \
        | tee -a "$EVIDENCE/progress.txt" >&2
      return 1
    fi
    sleep 0.5
  done
  printf 'session_stability=ok observation_seconds=%s\n' "$seconds" \
    | tee -a "$EVIDENCE/progress.txt"
}

# Coleta em paralelo, sem fingers crossing: VT, logind/sessões, donos de DRM,
# fds do compositor e journal do sistema durante toda a janela do ensaio.
start_diagnostics() {
  local name="$1" pid="$2"
  local log="$EVIDENCE/$name.diagnostics.log"
  local started_at
  started_at="$(date +%s)"
  : > "$log"
  setsid bash -c '
    log="$1"; pid="$2"; started_at="$3"; marker="$4"
    for sample in $(seq 0 60); do
      {
        printf "\n=== amostra %s (t+%ss) ===\n" "$sample" "$sample"
        printf "fgconsole="; fgconsole 2>&1 || true
        echo "--- sessões logind ---"
        loginctl list-sessions --no-legend 2>&1 || true
        for session in $(loginctl list-sessions --no-legend 2>/dev/null | awk "{print \$1}"); do
          loginctl show-session "$session" -p Active -p State -p TTY -p VTNr -p Type --no-pager 2>&1 || true
        done
        echo "--- backend libseat / daemon de sessão ---"
        echo "LIBSEAT_BACKEND=${LIBSEAT_BACKEND:-auto}"
        systemctl is-active seatd 2>&1 || true
        systemctl is-active systemd-logind 2>&1 || true
        ls -l /run/seatd.sock 2>&1 || true
        echo "--- proprietários de /dev/dri/card0 ---"
        fuser -v /dev/dri/card0 2>&1 || true
        echo "--- fds relevantes do compositor (pid=$pid) ---"
        lsof -nP -p "$pid" 2>/dev/null | grep -E "card0|event[0-9]|seatd|wayland|dbus" || true
        echo "--- clientes DRM (se debugfs acessível) ---"
        cat /sys/kernel/debug/dri/*/clients 2>&1 || true
        echo "--- journal do sistema (sem privileges especiais) ---"
        journalctl -q --no-pager --since "@$started_at" -o short-iso 2>&1 \
          | grep -E -i "$marker|logind|seatd|gdm|gnome-shell|drm|nvidia|vt|tty|libinput" \
          | tail -n 80 || true
        echo "--- journal systemd-logind (pode ser restrito ao usuário) ---"
        journalctl -q --no-pager --since "@$started_at" -o short-iso \
          _COMM=systemd-logind 2>&1 | tail -n 80 || true
      } >> "$log" 2>&1
      sleep 0.2
    done
    echo "diagnostics_samples_finished=61" >> "$log"
  ' _ "$log" "$pid" "$started_at" "$WATCHDOG_ARM_MARKER" &
  DIAGNOSTICS_PID=$!
  printf '%s_diagnostics_pid=%s\n' "$name" "$DIAGNOSTICS_PID" >> "$EVIDENCE/diagnostics.txt"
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
  stop_diagnostics
  if [[ "$CONTROL_DIR_CREATED" == "1" ]]; then
    rm -rf -- "$CONTROL_DIR" 2>/dev/null || true
  fi
  restore_vt cleanup || status=1
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

start_watchdog() {
  local pid="$1" control="$2" log="$3"
  setsid bash -c '
    pid="$1"; control="$2"; timeout="$3"; log="$4"; restore_vt="$5"; marker="$6"
    # Cronômetro começa no frame real do cliente, não no spawn do compositor:
    # assim a janela visível/ssh não pode ser engolida pelo watchdog.
    armed=0
    for _ in $(seq 1 400); do
      if grep -a -q "$marker" "$log" 2>/dev/null; then
        armed=1
        break
      fi
      sleep 0.05
    done
    if [[ "$armed" == "1" ]]; then
      echo "watchdog_armed_after_client_frame=1" >> "$log"
    else
      echo "watchdog_armed_without_client_frame=1" >> "$log"
    fi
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
    # O watchdog roda em setsid, sem terminal de controle: chvt falha com
    # EACCES em /dev/tty0. A restauração do VT é feita pelo runner (que tem a
    # TTY), inclusive no cleanup do timeout do launcher. Aqui apenas encerrar
    # o compositor e deixar o runner fazer chvt.
    if kill -0 "$pid" 2>/dev/null; then
      echo "watchdog_restore_vt=FAIL: compositor ainda vivo" >> "$log"
      exit 1
    fi
    echo "watchdog_restore_vt=delegated_to_runner vt=$restore_vt" >> "$log"
  ' _ "$pid" "$control" "$WATCHDOG_SECONDS" "$log" "$RESTORE_VT" "$WATCHDOG_ARM_MARKER" &
  WATCHDOG_PID=$!
  echo "watchdog_pid=$WATCHDOG_PID timeout=$WATCHDOG_SECONDS arm=apos_frame_do_cliente" >> "$log"
}

start_case() {
  local name="$1"
  activate_vt "$TEST_VT" || { echo "não foi possível reativar o VT de teste" >&2; return 1; }
  sleep 1
  CURRENT_CONTROL="$CONTROL_DIR/$name.sock"
  local log="$EVIDENCE/$name.log"
  rm -f "$CURRENT_CONTROL"
  : >"$log"
  local -a trace=() backend_env=() client_env=()
  # Terceira sessão em magenta: impossível confundir com a segunda verde.
  if [[ "$name" == "watchdog" ]]; then
    client_env+=("FW_TESTCLIENT_COLOR=ff30ff")
  fi
  if [[ "${FW_DRM_STRACE:-1}" == "1" ]]; then
    command -v strace >/dev/null || { echo "strace solicitado mas ausente" >&2; return 1; }
    trace=(strace -f -yy -s 128 -e trace=ioctl,connect,openat -o "$EVIDENCE/$name.strace")
    printf '%s_strace_wrapper=on file=%s\n' "$name" "$EVIDENCE/$name.strace" \
      >> "$EVIDENCE/progress.txt"
  fi
  # `auto` NÃO é nome de backend da libseat: exportar isso faz Seat::open
  # falhar com EINVAL. Só repassar quando explicitamente forçado.
  if [[ -n "${LIBSEAT_BACKEND:-}" ]]; then
    backend_env+=("LIBSEAT_BACKEND=$LIBSEAT_BACKEND")
  fi
  # O verde claro era o fundo padrão do compositor; hoje é só a evidência
  # visual deste ensaio ("os dois monitores verdes"), então ele é pedido
  # explicitamente em vez de depender do padrão do código.
  backend_env+=("FW_DRM_CLEAR_COLOR=${FW_DRM_CLEAR_COLOR:-1fbf1f}")
  setsid env "${backend_env[@]}" "${client_env[@]}" \
    RUST_LOG=fw_compositor=debug,smithay=info,smithay::backend::drm::device::atomic=debug,smithay::backend::session=debug,libseat=info \
    "${trace[@]}" "$BIN" --backend drm --control-socket "$CURRENT_CONTROL" \
    --command "$CLIENT" --solid >>"$log" 2>&1 &
  CURRENT_PID=$!
  start_watchdog "$CURRENT_PID" "$CURRENT_CONTROL" "$log"
  start_diagnostics "$name" "$CURRENT_PID"
}

client_frame_matches_vblank() {
  # O número do quadro correlaciona VBlank e convite de frame. Com o relógio
  # de quadros do DrmOutputManager o cliente pode confirmar o primeiro frame
  # antes do próximo convite, então a ordem estrita linha-a-linha não é
  # estável. O que importa: algum N apareceu nos dois marcadores e o cliente
  # confirmou um frame. Aceita também a ordem antiga (VBlank → convite →
  # cliente) para não regredir os ensaios anteriores.
  sed $'s/\033\\[[0-9;]*[[:alpha:]]//g' "$1" | awk '
    /VBlank DRM concluiu quadro submetido/ {
      if (match($0, /frame=[0-9]+/)) vblank[substr($0, RSTART+6, RLENGTH-6)] = 1
    }
    /callbacks do quadro DRM enviados após VBlank/ {
      if (match($0, /frame=[0-9]+/)) callback[substr($0, RSTART+6, RLENGTH-6)] = 1
    }
    /primeiro quadro do cliente confirmado pelo compositor/ { client_frame = 1 }
    END {
      for (n in vblank) if (n in callback) matched = 1
      exit(matched && client_frame ? 0 : 1)
    }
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
  stop_diagnostics
  kill -TERM -- "-$CURRENT_PID" 2>/dev/null || true
  CURRENT_PID=''
  echo "${name}_exit_status=$CASE_STATUS" >> "$EVIDENCE/progress.txt"
  [[ "$CASE_STATUS" -eq 0 ]] || { cat "$log" >&2; return 1; }
  if [[ -n "${FW_DRM_LIBSEAT_BACKEND:-}" ]]; then
    local desired="${FW_DRM_LIBSEAT_BACKEND}"
    local plain evidence=''
    local trace_file="$EVIDENCE/$name.strace"
    plain="$(sed $'s/\033\\[[0-9;]*[[:alpha:]]//g' "$log")"
    if printf '%s\n' "$plain" | grep -q "Seat opened with backend '$desired'"; then
      evidence='log:seat_opened'
    elif [[ -f "$trace_file" && "$desired" == "logind" ]] \
      && grep -a -q 'system_bus_socket' "$trace_file"; then
      evidence='strace:dbus_connect'
    elif [[ -f "$trace_file" && "$desired" == "seatd" ]] \
      && grep -a -q 'seatd.sock' "$trace_file"; then
      evidence='strace:seatd_connect'
    elif [[ "${LIBSEAT_BACKEND:-}" == "$desired" ]]; then
      #backend forçado e Seat::open prosperou; sem isso o compositor não
      #chegaria ao modeset.
      evidence='forced_env_and_successful_seat_open'
    fi
    if [[ -n "$evidence" ]]; then
      printf '%s_libseat_backend=ok desired=%s evidence=%s\n' \
        "$name" "$desired" "$evidence" >> "$EVIDENCE/progress.txt"
    else
      printf '%s_libseat_backend=FAIL desired=%s\n' "$name" "$desired" \
        >> "$EVIDENCE/progress.txt" >&2
      echo "backend libseat efetivo não comprovado como $desired" >&2
      return 1
    fi
  fi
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
  # Evidência de scanout por CRTC: com dois outputs conectados, os dois devem
  # ter apresentado ao menos um quadro antes de seguirmos para a parada.
  local scanout_crtcs
  scanout_crtcs="$(sed $'s/\033\\[[0-9;]*[[:alpha:]]//g' "$EVIDENCE/$name.log" \
    | { grep -o 'scanout ativo neste CRTC' || true; } | wc -l)"
  echo "${name}_scanout_events=${scanout_crtcs}" >> "$EVIDENCE/progress.txt"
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

printf 'tty=%s\ntest_vt=%s\nrestore_vt=%s\nssh_target=%s\ncontrol_dir=%s\nlibseat_backend=%s\nstrace=%s\n' \
  "$TTY_DEVICE" "$TEST_VT" "$RESTORE_VT" "${FW_DRM_SSH_TARGET:-}" "$CONTROL_DIR" \
  "${LIBSEAT_BACKEND:-unset}" "${FW_DRM_STRACE:-1}" \
  > "$EVIDENCE/environment.txt"
: > "$EVIDENCE/progress.txt"
: > "$EVIDENCE/vt-restore.txt"
: > "$EVIDENCE/diagnostics.txt"
GDM_SESSIONS_BEFORE="$(gdm_session_ids)"
printf 'gdm_sessions_before=%s\n' "${GDM_SESSIONS_BEFORE//$'\n'/,}" >> "$EVIDENCE/environment.txt"

if [[ "${FW_DRM_RESTORE_PROBE_ONLY:-0}" == "1" ]]; then
  printf '\nSonda de restauração: UMA tela verde por %ss, depois parada automática por SSH.\n' "$PROBE_VISIBLE_SECONDS"
  printf 'Não pressione teclas nem troque de VT; o watchdog de contingência é %ss.\n' "$WATCHDOG_SECONDS"
  sleep 5
  run_ssh_case restore-probe "$PROBE_VISIBLE_SECONDS"
  restore_vt final
  observe_session_stability || exit 1
  {
    echo "restore_probe=ok"
    echo "real_client=fw-testclient --solid"
    echo "client_frame_matching_vblank=observado"
    echo "ssh_remote_stop=ok_sem_watchdog"
    echo "kms_restore=explicit_crtc_framebuffer_ok"
    echo "kms_restore_error=ausente"
    echo "vt_restore=ok"
    echo "session_stability=ok"
    echo "diagnostics=coletados_em_paralelo (fgconsole/logind/journal/fuser/lsof)"
    echo "scope=sonda de uma sessão instrumentada; não é o aceite completo M0-08"
  } | tee "$EVIDENCE/result.txt"
  exit 0
fi

if [[ "$LOCAL_SHORTCUT_ONLY" == "1" ]]; then
  printf '\nSonda local: UMA tela verde por %ss. Ao vê-la, pressione fisicamente\n' "$PROBE_VISIBLE_SECONDS"
  printf 'Super+Shift+E. Não troque de VT nem use o mouse. Se você não pressionar,\n'
  printf 'o watchdog encerrará em %ss e restaurará o VT %s como contingência.\n' \
    "$WATCHDOG_SECONDS" "$RESTORE_VT"
  sleep 5
  start_case local-shortcut
  wait_ready local-shortcut
  echo "local-shortcut_visible_seconds=$PROBE_VISIBLE_SECONDS" >> "$EVIDENCE/progress.txt"
  sleep "$PROBE_VISIBLE_SECONDS"
  if ! kill -0 "$CURRENT_PID" 2>/dev/null; then
    echo "compositor encerrou durante a janela visível, antes do atalho" >&2
    cat "$EVIDENCE/local-shortcut.log" >&2
    exit 1
  fi
  wait_exit local-shortcut
  if ! grep -q 'atalho de emergência Super+Shift+E recebido' "$EVIDENCE/local-shortcut.log"; then
    echo "a sonda local não comprovou a saída pelo atalho físico" >&2
    exit 1
  fi
  if grep -Eq 'watchdog disparado|encerramento remoto solicitado' "$EVIDENCE/local-shortcut.log"; then
    echo "a sonda local terminou pelo watchdog/remoto, não pelo atalho" >&2
    exit 1
  fi
  restore_vt final
  observe_session_stability || exit 1
  {
    echo "local_shortcut_probe=ok"
    echo "real_client=fw-testclient --solid"
    echo "client_frame_matching_vblank=observado"
    echo "emergency_shortcut=ok"
    echo "ssh_remote_stop=nao_executado_modo_local"
    echo "kms_restore=explicit_crtc_framebuffer_ok"
    echo "kms_restore_error=ausente"
    echo "vt_restore=ok"
    echo "session_stability=ok"
    echo "diagnostics=coletados_em_paralelo (fgconsole/logind/journal/fuser/lsof)"
    echo "scope=sonda de uma sessão instrumentada; não é o aceite completo M0-08"
  } | tee "$EVIDENCE/result.txt"
  exit 0
fi

printf '\nA primeira sessão deve mostrar VERDE CLARO nos DOIS monitores (fundo verde\n'
printf '+ cliente verde). Só pressione o atalho depois que os DOIS estiverem verdes e\n'
printf 'se passaram dois segundos: Super+Shift+E. Watchdog independente em %ss.\n' \
  "$WATCHDOG_SECONDS"
printf 'As três sessões são consecutivas no VT %s: sem retorno ao GNOME entre elas.\n' "$TEST_VT"
printf 'As duas próximas telas verdes serão encerradas automaticamente por SSH e watchdog.\n'
sleep 5
start_case emergency
wait_ready emergency
wait_exit emergency
grep -q 'atalho de emergência Super+Shift+E recebido' "$EVIDENCE/emergency.log" || {
  echo "a primeira sessão não comprovou saída pelo atalho" >&2
  exit 1
}
if grep -Eq 'watchdog disparado|encerramento remoto solicitado' "$EVIDENCE/emergency.log"; then
  echo "a primeira sessão terminou pelo watchdog/remoto, não pelo atalho" >&2
  exit 1
fi
# Sem restore_vt intermediário: o retorno VT2→VT3 entre sessões estressa o
# handoff com o mutter e já provocou MODE_ATOMIC EACCES. start_case confirma
# que o VT de teste continua ativo.
run_ssh_case ssh

printf '\nA terceira sessão será MAGENTA e permanecerá por até %ss. Não pressione teclas nem troque de VT:\n' "$WATCHDOG_SECONDS"
printf 'o watchdog a encerrará e restaurará o VT %s automaticamente.\n' "$RESTORE_VT"
start_case watchdog
wait_ready watchdog
wait_exit watchdog
if ! grep -q 'watchdog disparado' "$EVIDENCE/watchdog.log"; then
  echo "a terceira sessão encerrou antes do watchdog; troca manual de VT ou perda de DRM invalida este caso" >&2
  exit 1
fi
if ! grep -q 'watchdog_armed_after_client_frame=1' "$EVIDENCE/watchdog.log"; then
  echo "o watchdog não foi armado após o frame real do cliente" >&2
  exit 1
fi
if ! grep -q 'encerramento remoto solicitado pelo socket de controle' "$EVIDENCE/watchdog.log"; then
  echo "o watchdog disparou, mas o compositor não confirmou a parada pelo socket" >&2
  exit 1
fi
if ! grep -q 'watchdog_restore_vt=delegated_to_runner' "$EVIDENCE/watchdog.log"; then
  echo "o watchdog não confirmou delegação da restauração do VT $RESTORE_VT" >&2
  exit 1
fi

restore_vt final
if ! grep -q "vt_restore=ok origin=final vt=$RESTORE_VT" "$EVIDENCE/vt-restore.txt"; then
  echo "o runner não restaurou o VT $RESTORE_VT após o watchdog" >&2
  exit 1
fi
observe_session_stability || exit 1
{
  echo "drm_tty=ok"
  echo "real_client=fw-testclient --solid"
  echo "client_frame_matching_vblank=observado_nas_três_sessões"
  echo "emergency_shortcut=ok"
  echo "ssh_remote_stop=ok_sem_watchdog"
  echo "watchdog=disparo_e_restauração_comprovados"
  echo "vt_restore=ok"
  echo "vt_handoff=final_only"
  echo "session_stability=ok"
  echo "diagnostics=coletados_em_paralelo (fgconsole/logind/journal/fuser/lsof)"
  echo "scope=ensaio de sessao/atalho/ssh/watchdog; hotplug e scanout de multi-output sao verificados separadamente"
} | tee "$EVIDENCE/result.txt"
