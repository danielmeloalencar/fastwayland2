#!/usr/bin/env bash
# Launcher guiado do aceite real M0-08. Não executa fora de uma TTY física.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
  cat <<'EOF'
Uso:
  scripts/test-m0-08-tty.sh --restore-probe [usuario@IP-deste-computador] [VT-do-desktop]
  scripts/test-m0-08-tty.sh [usuario@IP-deste-computador] [VT-do-desktop]

Exemplo da sonda limitada de uma sessão:
  scripts/test-m0-08-tty.sh --restore-probe daniel@192.168.1.20 2

Execute depois de entrar em uma TTY livre (por exemplo, Ctrl+Alt+F3).
Se o destino SSH for omitido, o script pergunta. O VT de restauração padrão é 2.
A sonda abre uma única sessão DRM, encerra automaticamente por SSH e verifica
a restauração KMS. O ensaio completo permanece bloqueado até revisão da sonda.
O feedback fica em target/m0-08-tty/latest.tar.gz.
EOF
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  usage
  exit 0
fi
MODE=full
if [[ "${1:-}" == "--restore-probe" ]]; then
  MODE=restore-probe
  shift
fi
if [[ $# -gt 2 ]]; then
  usage >&2
  exit 2
fi
if [[ "$MODE" != "restore-probe" ]]; then
  cat >&2 <<'EOF'
O ensaio completo M0-08 continua bloqueado. Execute primeiro somente a sonda:
  scripts/test-m0-08-tty.sh --restore-probe usuario@IP-deste-computador 2
Ela usa uma sessão, sai automaticamente por SSH e não exige atalho físico.
Nenhum build, autenticação, DRM ou troca de VT foi executado.
EOF
  exit 1
fi

TTY_DEVICE="$(tty 2>/dev/null || true)"
if [[ ! "$TTY_DEVICE" =~ ^/dev/tty[0-9]+$ ]]; then
  cat >&2 <<'EOF'
Este launcher só pode ser executado em uma TTY física livre.
1. No desktop, configure e valide o SSH deste computador.
2. Pressione Ctrl+Alt+F3 e faça login.
3. Vá até o repositório e execute, por exemplo:
   scripts/test-m0-08-tty.sh --restore-probe daniel@192.168.1.20 2
Use --help para mais detalhes. Nada foi alterado nem nenhum VT foi trocado.
EOF
  exit 1
fi

for command in cargo ssh socat setsid chvt fgconsole timeout tar mktemp; do
  command -v "$command" >/dev/null || {
    echo "dependência ausente: $command" >&2
    exit 1
  }
done

SSH_TARGET="${1:-${FW_DRM_SSH_TARGET:-}}"
RESTORE_VT="${2:-${FW_DRM_RESTORE_VT:-2}}"
if [[ -z "$SSH_TARGET" ]]; then
  read -r -p "Destino SSH DESTE computador (ex.: $(id -un)@192.168.1.20): " SSH_TARGET
fi
if [[ -z "$SSH_TARGET" ]]; then
  echo "é necessário informar um destino SSH válido" >&2
  exit 2
fi
if [[ ! "$RESTORE_VT" =~ ^[0-9]+$ ]]; then
  echo "o VT do desktop deve ser numérico, por exemplo 2" >&2
  exit 2
fi

RUN_ID="$(date -u +%Y%m%dT%H%M%SZ)-$$"
RUN_ROOT="$ROOT/target/m0-08-tty"
RUN_DIR="$RUN_ROOT/$RUN_ID"
ARCHIVE="$RUN_ROOT/$RUN_ID.tar.gz"
RESULT="$RUN_DIR/m0-08-drm-tty/result.txt"
SSH_CONTROL_DIR="$(mktemp -d /tmp/opencode/fw-m0-08.XXXXXXXX)"
SSH_CONTROL_PATH="$SSH_CONTROL_DIR/s"
SSH_MASTER_STARTED=0
mkdir -p "$RUN_DIR"
chmod 0700 "$RUN_DIR" "$SSH_CONTROL_DIR"

stop_ssh_master() {
  if [[ "$SSH_MASTER_STARTED" == "1" ]]; then
    ssh -o BatchMode=yes -o ConnectTimeout=5 \
      -o "ControlPath=$SSH_CONTROL_PATH" -O exit "$SSH_TARGET" \
      >"$RUN_DIR/ssh-master-stop.log" 2>&1 || true
    SSH_MASTER_STARTED=0
  fi
  rm -f -- "$SSH_CONTROL_PATH" 2>/dev/null || true
  rmdir -- "$SSH_CONTROL_DIR" 2>/dev/null || true
}

finalize() {
  local status=$?
  trap - EXIT INT TERM
  set +e
  stop_ssh_master
  [[ "$status" -ne 0 || -f "$RESULT" ]] || status=1
  tar -czf "$ARCHIVE" -C "$RUN_ROOT" "$RUN_ID" || status=1
  ln -sfnT "$RUN_ID" "$RUN_ROOT/latest" || status=1
  ln -sfnT "$RUN_ID.tar.gz" "$RUN_ROOT/latest.tar.gz" || status=1
  printf '\n============================================================\n'
  if [[ "$status" -eq 0 && -f "$RESULT" ]]; then
    echo "M0-08: SONDA DE RESTAURAÇÃO PASSOU; o ensaio completo continua bloqueado."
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
  cargo build -p fw-compositor -p fw-testclient
} 2>&1 | tee "$RUN_DIR/build.log"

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

cat <<EOF

A sonda real começará em 5 segundos. Ctrl+C cancela antes de abrir DRM.
- Haverá UMA única tela verde por cerca de 3s, encerrada automaticamente por SSH.
- Não pressione teclas, não use o mouse e não alterne VTs manualmente.
- O watchdog de ${FW_DRM_WATCHDOG_SECONDS:-10}s é a contingência.
- O VT $RESTORE_VT será restaurado automaticamente; aguarde a mensagem final.
- Se algo travar, não continue tentando: use o SSH de outra máquina e envie os logs.
EOF
sleep 5

set +e
FW_DRM_TTY_TEST=1 \
FW_DRM_RESTORE_PROBE_ONLY=1 \
FW_DRM_SSH_TARGET="$SSH_TARGET" \
FW_DRM_SSH_CONTROL_PATH="$SSH_CONTROL_PATH" \
FW_DRM_RESTORE_VT="$RESTORE_VT" \
FW_DRM_WATCHDOG_SECONDS="${FW_DRM_WATCHDOG_SECONDS:-10}" \
FW_SUITE_LOG_DIR="$RUN_DIR" \
FW_SUITE_TEST_NAME="m0-08-drm-tty.sh" \
timeout --signal=TERM --kill-after=15s 12m \
  bash "$ROOT/tests/hardware/m0-08-drm-tty.sh" 2>&1 | tee "$RUN_DIR/console.log"
status=${PIPESTATUS[0]}
set -e
exit "$status"
