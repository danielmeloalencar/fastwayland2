#!/usr/bin/env bash
# Launcher guiado do aceite real M0-08. Não executa fora de uma TTY física.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
  cat <<'EOF'
Uso (padrão = sonda de uma sessão):
  scripts/test-m0-08-tty.sh --local-shortcut [VT-do-desktop]
  scripts/test-m0-08-tty.sh --restore-probe [usuario@IP-deste-computador] [VT-do-desktop]

Ensaio completo (3 sessões) exige DUPLA confirmação:
  FW_DRM_TTY_FULL=1 scripts/test-m0-08-tty.sh --full [usuario@IP] [VT-do-desktop]
  Recomendado: FW_DRM_LIBSEAT_BACKEND=logind FW_DRM_TTY_FULL=1 ... --full ...

  --local-shortcut  sem SSH: ao ver a tela verde, pressione Ctrl+Alt+Shift+Esc.
  --restore-probe   encerra automaticamente por SSH; exige destino neste host.
  --full            modo completo; não funciona sem FW_DRM_TTY_FULL=1.

Execute depois de entrar em uma TTY livre (por exemplo, Ctrl+Alt+F3).
O VT de restauração padrão é 2. Sondas verificam frame/VBlank, saída e
restauração KMS; o modo completo cobre atalho, SSH e watchdog. O feedback
fica em target/m0-08-tty/latest.tar.gz.
EOF
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  usage
  exit 0
fi
MODE=restore-probe
case "${1:-}" in
  --restore-probe) MODE=restore-probe; shift ;;
  --local-shortcut) MODE=local-shortcut; shift ;;
  --full) MODE=full; shift ;;
esac
if [[ "${FW_DRM_TTY_FULL:-0}" == "1" && "$MODE" != "full" ]]; then
  echo "FW_DRM_TTY_FULL=1 sem --full; use --full ou desmarque a variável" >&2
  exit 2
fi
if [[ "$MODE" == "full" && "${FW_DRM_TTY_FULL:-0}" != "1" ]]; then
  cat >&2 <<'EOF'
O modo completo exige dupla confirmação: --full E FW_DRM_TTY_FULL=1.
Sem isso o default é a sonda de uma sessão. Nada foi executado.
EOF
  exit 1
fi
max_args=2
[[ "$MODE" == "local-shortcut" ]] && max_args=1
if [[ $# -gt $max_args ]]; then
  usage >&2
  exit 2
fi
if [[ "$MODE" == "full" ]]; then
  # Aceita o destino como argumento ou via FW_DRM_SSH_TARGET; o script da TTY
  # usa o argumento posicional.
  if [[ $# -lt 1 && -z "${FW_DRM_SSH_TARGET:-}" ]]; then
    echo "o modo completo exige o destino SSH deste host" >&2
    exit 2
  fi
elif [[ "$MODE" == "restore-probe" ]]; then
  :
else
  if [[ $# -gt 1 ]]; then
    echo "a sonda local aceita apenas o VT de restauração" >&2
    exit 2
  fi
fi

TTY_DEVICE="$(tty 2>/dev/null || true)"
if [[ ! "$TTY_DEVICE" =~ ^/dev/tty[0-9]+$ ]]; then
  cat >&2 <<'EOF'
Este launcher só pode ser executado em uma TTY física livre.
1. Pressione Ctrl+Alt+F3 e faça login.
2. Vá até o repositório e execute, por exemplo:
   scripts/test-m0-08-tty.sh --local-shortcut 2
   (sem outra máquina: pressione Ctrl+Alt+Shift+Esc ao ver a tela verde)
   ou, se houver SSH, --restore-probe usuario@IP-deste-computador 2
   Modo completo: FW_DRM_TTY_FULL=1 ... --full usuario@IP 2
Use --help para mais detalhes. Nada foi alterado nem nenhum VT foi trocado.
EOF
  exit 1
fi

for command in cargo ssh socat setsid chvt fgconsole timeout tar mktemp strace; do
  command -v "$command" >/dev/null || {
    echo "dependência ausente: $command" >&2
    exit 1
  }
done

SSH_TARGET=''
SSH_CONTROL_DIR=''
SSH_CONTROL_PATH=''
SSH_MASTER_STARTED=0
KBD_ORIGINAL=''
if [[ "$MODE" == "local-shortcut" ]]; then
  RESTORE_VT="${1:-${FW_DRM_RESTORE_VT:-2}}"
else
  SSH_TARGET="${1:-${FW_DRM_SSH_TARGET:-}}"
  RESTORE_VT="${2:-${FW_DRM_RESTORE_VT:-2}}"
  if [[ -z "$SSH_TARGET" ]]; then
    read -r -p "Destino SSH DESTE computador (ex.: $(id -un)@192.168.1.20): " SSH_TARGET
  fi
  if [[ -z "$SSH_TARGET" ]]; then
    echo "é necessário informar um destino SSH válido" >&2
    exit 2
  fi
fi
if [[ ! "$RESTORE_VT" =~ ^[0-9]+$ ]]; then
  echo "o VT do desktop deve ser numérico, por exemplo 2" >&2
  exit 2
fi
if [[ -n "${FW_DRM_LIBSEAT_BACKEND:-}" ]]; then
  case "$FW_DRM_LIBSEAT_BACKEND" in
    logind|seatd|builtin) ;;
    *)
      echo "FW_DRM_LIBSEAT_BACKEND deve ser logind, seatd ou builtin (não 'auto')" >&2
      exit 2
      ;;
  esac
fi

RUN_ID="$(date -u +%Y%m%dT%H%M%SZ)-$$"
RUN_ROOT="$ROOT/target/m0-08-tty"
RUN_DIR="$RUN_ROOT/$RUN_ID"
ARCHIVE="$RUN_ROOT/$RUN_ID.tar.gz"
RESULT="$RUN_DIR/m0-08-drm-tty/result.txt"
# Modelo terminado em X funciona em GNU/BSD mktemp. O diretório curto serve
# tanto ao ControlPath do OpenSSH quanto ao socket Unix do compositor: caminhos
# longos estouram SUN_LEN (108 bytes) e derrubam o compositor antes do DRM.
SOCKET_TMP_BASE="${TMPDIR:-/tmp}"
[[ -d "$SOCKET_TMP_BASE" && -w "$SOCKET_TMP_BASE" ]] || SOCKET_TMP_BASE=/tmp
if [[ -d /tmp/opencode && -w /tmp/opencode ]]; then
  SOCKET_TMP_BASE=/tmp/opencode
fi
SSH_CONTROL_DIR="$(mktemp -d "$SOCKET_TMP_BASE/fw-m0-08.XXXXXXXX")"
SSH_MASTER_STARTED=0
if [[ "$MODE" == "local-shortcut" ]]; then
  SSH_CONTROL_PATH=''
else
  SSH_CONTROL_PATH="$SSH_CONTROL_DIR/s"
  # OpenSSH acrescenta 16 bytes ao ControlPath; o limite é 108 incluindo NUL.
  if (( ${#SSH_CONTROL_PATH} > 91 )); then
    echo "ControlPath longo demais (${#SSH_CONTROL_PATH} bytes) para o OpenSSH" >&2
    exit 2
  fi
fi
longest="$SSH_CONTROL_DIR/local-shortcut.sock"
if (( ${#longest} > 107 )); then
  echo "caminho do socket de controle longo demais (${#longest} bytes)" >&2
  exit 2
fi
mkdir -p "$RUN_DIR"
chmod 0700 "$RUN_DIR" "$SSH_CONTROL_DIR"

stop_ssh_master() {
  if [[ "$SSH_MASTER_STARTED" == "1" ]]; then
    ssh -o BatchMode=yes -o ConnectTimeout=5 \
      -o "ControlPath=$SSH_CONTROL_PATH" -O exit "$SSH_TARGET" \
      >"$RUN_DIR/ssh-master-stop.log" 2>&1 || true
    SSH_MASTER_STARTED=0
  fi
  if [[ -n "$SSH_CONTROL_PATH" ]]; then
    rm -f -- "$SSH_CONTROL_PATH" 2>/dev/null || true
  fi
  if [[ -n "$SSH_CONTROL_DIR" ]]; then
    rmdir -- "$SSH_CONTROL_DIR" 2>/dev/null || true
  fi
}

restore_kbd() {
  if [[ -n "$KBD_ORIGINAL" ]]; then
    sudo -n python3 "$ROOT/scripts/m0-08-kbdmode.py" set "$KBD_ORIGINAL" \
      >"$RUN_DIR/kbd-restore.log" 2>&1 || true
    KBD_ORIGINAL=''
  fi
}

finalize() {
  local status=$?
  trap - EXIT INT TERM
  set +e
  restore_kbd
  stop_ssh_master
  [[ "$status" -ne 0 || -f "$RESULT" ]] || status=1
  tar -czf "$ARCHIVE" -C "$RUN_ROOT" "$RUN_ID" || status=1
  ln -sfnT "$RUN_ID" "$RUN_ROOT/latest" || status=1
  ln -sfnT "$RUN_ID.tar.gz" "$RUN_ROOT/latest.tar.gz" || status=1
  printf '\n============================================================\n'
  if [[ "$status" -eq 0 && -f "$RESULT" ]]; then
    if [[ "$MODE" == "full" ]]; then
      echo "M0-08: ENSAIO COMPLETO PASSOU (atalho + SSH + watchdog)."
    elif [[ "$MODE" == "local-shortcut" ]]; then
      echo "M0-08: SONDA LOCAL COM ATALHO PASSOU; o ensaio completo continua bloqueado."
    else
      echo "M0-08: SONDA DE RESTAURAÇÃO PASSOU; o ensaio completo continua bloqueado."
    fi
    echo "Envie as evidências para revisão antes de qualquer outra sessão TTY."
    cat "$RESULT"
  else
    echo "M0-08: sonda não passou (status $status). A tarefa continua bloqueada."
    echo "Não tente o ensaio completo; envie as evidências para diagnóstico."
  fi
  echo "Arquivo para feedback: $RUN_ROOT/latest.tar.gz"
  echo "Log principal:         $RUN_ROOT/latest/console.log"
  printf '============================================================\n'
  exit "$status"
}
trap finalize EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

{
  echo "run_id=$RUN_ID"
  echo "tty=$TTY_DEVICE"
  echo "ssh_target=$SSH_TARGET"
  echo "restore_vt=$RESTORE_VT"
  echo "mode=$MODE"
  echo "watchdog_seconds=${FW_DRM_WATCHDOG_SECONDS:-10}"
  echo "strace=${FW_DRM_STRACE:-1}"
  echo "libseat_backend=${FW_DRM_LIBSEAT_BACKEND:-unset}"
  cargo build -p fw-compositor -p fw-testclient
} 2>&1 | tee "$RUN_DIR/build.log"

if [[ "$MODE" == "local-shortcut" ]]; then
  cat <<EOF

Modo local: sem SSH e sem outra máquina. A saída de emergência é o atalho
físico Ctrl+Alt+Shift+Esc; o watchdog independente restaurará o VT $RESTORE_VT
se você não pressionar. Nenhum DRM foi aberto e nenhum VT foi trocado ainda.
EOF
else
  cat <<EOF

Autenticação SSH em $SSH_TARGET.
Digite a senha e/ou confirme a chave do host se solicitado. A conexão autenticada
será reutilizada pelo ensaio; nenhum DRM foi aberto e nenhum VT foi trocado ainda.
EOF
  if ! ssh -o ControlMaster=yes -o ControlPersist=no -o ConnectTimeout=10 \
    -o ServerAliveInterval=5 -o ServerAliveCountMax=3 \
    -o "ControlPath=$SSH_CONTROL_PATH" -f -N "$SSH_TARGET" \
    2>&1 | tee "$RUN_DIR/ssh-auth.log"; then
    echo "Falha na autenticação SSH; o ensaio foi interrompido antes de abrir DRM." >&2
    echo "Confira usuário, senha e destino. Teste no desktop: ssh $SSH_TARGET true" >&2
    exit 1
  fi
  SSH_MASTER_STARTED=1
  if ! ssh -o BatchMode=yes -o ControlMaster=no -o ConnectTimeout=5 \
    -o "ControlPath=$SSH_CONTROL_PATH" "$SSH_TARGET" true; then
    echo "A conexão SSH persistente não pôde ser reutilizada; DRM não será aberto." >&2
    exit 1
  fi
  echo "ssh_control_master=ok" | tee "$RUN_DIR/ssh-auth-ok.txt"
fi

if [[ "$MODE" == "full" ]]; then
  cat <<EOF

MODO COMPLETO começa em 5 segundos: TRÊS sessões consecutivas no VT de teste.
Ctrl+C cancela antes de abrir DRM. Na 1ª tela verde, aguarde ~2s e pressione
APENAS Ctrl+Alt+Shift+Esc. Não troque de VT manualmente, mesmo se apagarem.
Nas próximas duas sessões não toque nada: SSH e watchdog encerram automaticamente.
Não há retorno ao GNOME entre sessões; VT2 é restaurado uma única vez no final.
Se algo falhar, pare e envie os logs.
EOF
elif [[ "$MODE" == "local-shortcut" ]]; then
  cat <<EOF

A sonda local começará em 5 segundos. Ctrl+C cancela antes de abrir DRM.
- Haverá UMA única tela verde por cerca de ${FW_DRM_PROBE_VISIBLE_SECONDS:-3}s.
- Ao vê-la, pressione fisicamente Ctrl+Alt+Shift+Esc. Não use o mouse nem troque de VT.
- Se você não pressionar, o watchdog de ${FW_DRM_WATCHDOG_SECONDS:-10}s encerrará
  e restaurará o VT $RESTORE_VT como contingência.
- Aguarde a mensagem final antes de voltar ao desktop.
EOF
else
  cat <<EOF

A sonda real começará em 5 segundos. Ctrl+C cancela antes de abrir DRM.
- Haverá UMA única tela verde por cerca de ${FW_DRM_PROBE_VISIBLE_SECONDS:-3}s,
  encerrada automaticamente por SSH.
- Não pressione teclas, não use o mouse e não alterne VTs manualmente.
- O watchdog de ${FW_DRM_WATCHDOG_SECONDS:-10}s é a contingência.
- O VT $RESTORE_VT será restaurado automaticamente; aguarde a mensagem final.
EOF
fi
sleep 5

# Modos que usam atalho físico precisam K_OFF: sem isso o console do kernel
# também vê Ctrl+Alt+Shift+Esc e o logind interpreta como SAK, iniciando o GDM.
if [[ "$MODE" == "full" || "$MODE" == "local-shortcut" ]]; then
  command -v sudo >/dev/null || { echo "sudo ausente (necessário para K_OFF)" >&2; exit 1; }
  command -v python3 >/dev/null || { echo "python3 ausente (necessário para K_OFF)" >&2; exit 1; }
  sudo -v || { echo "sudo interativo falhou; K_OFF não aplicado" >&2; exit 1; }
  KBD_ORIGINAL="$(sudo python3 "$ROOT/scripts/m0-08-kbdmode.py" get)" || {
    echo "não foi possível ler o modo de teclado do console" >&2
    exit 1
  }
  printf 'kbd_mode_before=%s\n' "$KBD_ORIGINAL" | tee "$RUN_DIR/kbd-mode.txt"
  sudo python3 "$ROOT/scripts/m0-08-kbdmode.py" off \
    >>"$RUN_DIR/kbd-mode.txt" 2>&1 || {
      echo "não foi possível aplicar K_OFF" >&2
      exit 1
    }
fi

set +e
RUNNER_ENV=(
  "FW_DRM_TTY_TEST=1"
  "FW_DRM_RESTORE_VT=$RESTORE_VT"
  "FW_DRM_WATCHDOG_SECONDS=${FW_DRM_WATCHDOG_SECONDS:-10}"
  "FW_DRM_PROBE_VISIBLE_SECONDS=${FW_DRM_PROBE_VISIBLE_SECONDS:-3}"
  "FW_DRM_CONTROL_DIR=$SSH_CONTROL_DIR"
  "FW_SUITE_LOG_DIR=$RUN_DIR"
  "FW_SUITE_TEST_NAME=m0-08-drm-tty.sh"
)
if [[ "$MODE" == "full" ]]; then
  RUNNER_ENV+=(
    "FW_DRM_TTY_FULL=1"
    "FW_DRM_SSH_TARGET=$SSH_TARGET"
    "FW_DRM_SSH_CONTROL_PATH=$SSH_CONTROL_PATH"
  )
elif [[ "$MODE" == "local-shortcut" ]]; then
  RUNNER_ENV+=("FW_DRM_LOCAL_SHORTCUT_ONLY=1")
else
  RUNNER_ENV+=(
    "FW_DRM_RESTORE_PROBE_ONLY=1"
    "FW_DRM_SSH_TARGET=$SSH_TARGET"
    "FW_DRM_SSH_CONTROL_PATH=$SSH_CONTROL_PATH"
  )
fi
# Forçar backend libseat muda o comportamento e exige decisão explícita.
if [[ -n "${FW_DRM_LIBSEAT_BACKEND:-}" ]]; then
  RUNNER_ENV+=("LIBSEAT_BACKEND=$FW_DRM_LIBSEAT_BACKEND")
fi
if [[ -n "${FW_DRM_LIBSEAT_LOG_LEVEL:-}" ]]; then
  RUNNER_ENV+=("LIBSEAT_LOG_LEVEL=$FW_DRM_LIBSEAT_LOG_LEVEL")
fi
if [[ -n "${FW_DRM_STRACE:-}" ]]; then
  RUNNER_ENV+=("FW_DRM_STRACE=$FW_DRM_STRACE")
fi
env "${RUNNER_ENV[@]}" \
  timeout --signal=TERM --kill-after=15s 12m \
  bash "$ROOT/tests/hardware/m0-08-drm-tty.sh" 2>&1 | tee "$RUN_DIR/console.log"
status=${PIPESTATUS[0]}
set -e
exit "$status"
