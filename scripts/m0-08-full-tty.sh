#!/usr/bin/env bash
# Ensaio completo M0-08 na TTY física. Não executa fora de uma TTY real.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SSH_TARGET="${1:-daniel@192.168.1.8}"
RESTORE_VT="${2:-2}"

usage() {
  cat <<'EOF'
Uso (na TTY3 física):
  scripts/m0-08-full-tty.sh [usuario@IP-deste-host] [VT-do-desktop]

Padrão: daniel@192.168.1.8 e VT2. Exige TTY física, sshd ativo, GNOME ativo
no VT de restauração, strace e confirmação explícita "SIM".

Antes de entrar na TTY, no host (via SSH same-host), inicie o monitor:
  scripts/m0-08-host-monitor.sh start
Ao terminar: scripts/m0-08-host-monitor.sh stop
EOF
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  usage
  exit 0
fi
if [[ $# -gt 2 ]]; then
  usage >&2
  exit 2
fi

TTY_DEVICE="$(tty 2>/dev/null || true)"
if [[ ! "$TTY_DEVICE" =~ ^/dev/tty[0-9]+$ ]]; then
  cat >&2 <<'EOF'
Este script só corre em uma TTY física livre. Pressione Ctrl+Alt+F3, faça login
e execute-o novamente. Nenhum VT foi trocado e nenhum DRM foi aberto.
EOF
  exit 1
fi
for command in ssh strace loginctl systemctl; do
  command -v "$command" >/dev/null || { echo "dependência ausente: $command" >&2; exit 1; }
done
[[ "$(systemctl is-active ssh 2>/dev/null || true)" == "active" ]] || {
  echo "sshd não está ativo; sem saída remota o ensaio não é seguro" >&2
  exit 1
}
session_id="$(loginctl list-sessions --no-legend 2>/dev/null \
  | awk -v tty="tty$RESTORE_VT" '{ for (i = 1; i <= NF; i++) if ($i == tty) { print $1; exit } }')"
session_state="$(loginctl show-session "$session_id" -p State --value 2>/dev/null || true)"
session_active="$(loginctl show-session "$session_id" -p Active --value 2>/dev/null || true)"
# Na TTY de teste a sessão do desktop é Active=no (a VT atual é outra); o que
# importa é que ela exista e não esteja fechando.
if [[ -z "$session_id" || -z "$session_state" || "$session_state" == closing ]]; then
  echo "sessão do VT$RESTORE_VT não confirmada como viva (id=${session_id:-ausente} State=${session_state:-ausente})" >&2
  exit 1
fi
printf 'sessao VT%s: id=%s State=%s Active=%s (Active=no é esperado na TTY de teste)\n' \
  "$RESTORE_VT" "$session_id" "$session_state" "$session_active"
monitor_dir="$(readlink -f target/m0-08-monitor/latest 2>/dev/null || true)"
if [[ -z "$monitor_dir" || ! -f "$monitor_dir/journal.log" ]]; then
  echo "AVISO: monitor do host não detectado. Inicie scripts/m0-08-host-monitor.sh start antes do ensaio." >&2
fi

printf '\nEnsaio completo M0-08 — TTY %s, restauração VT%s, SSH %s\n' \
  "$TTY_DEVICE" "$RESTORE_VT" "$SSH_TARGET"
printf 'Backend libseat: logind (forçado). Strace ampliado é o padrão.\n'
printf 'Na 1ª tela verde: aguarde ~2s e pressione APENAS Ctrl+Alt+Shift+Esc.\n'
printf 'Não troque de VT manualmente: são três sessões consecutivas, sem retorno ao GNOME.\n'
read -r -p 'Digite SIM para iniciar as três sessões: ' confirm
[[ "$confirm" == "SIM" ]] || { echo "cancelado; nada foi executado" >&2; exit 1; }

cd "$ROOT"
FW_DRM_SSH_TARGET="$SSH_TARGET" \
FW_DRM_LIBSEAT_BACKEND=logind \
FW_DRM_LIBSEAT_LOG_LEVEL="${FW_DRM_LIBSEAT_LOG_LEVEL:-info}" \
FW_DRM_TTY_FULL=1 \
  bash "$ROOT/scripts/test-m0-08-tty.sh" --full "$SSH_TARGET" "$RESTORE_VT"
