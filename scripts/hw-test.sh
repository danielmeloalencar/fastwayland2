#!/usr/bin/env bash
# Testes que exigem hardware real. Cada teste em tests/hardware/*.sh é isolado por timeout.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/suite.sh
source "$ROOT/scripts/lib/suite.sh"
TEST_DIR="$ROOT/tests/hardware"

usage() {
  cat <<'EOF'
Uso: scripts/hw-test.sh [--list]

Executa todos os testes de hardware em tests/hardware/*.sh, em ordem lexical.
Cada teste recebe FW_SUITE_LOG_DIR e FW_SUITE_TEST_NAME e deve retornar 0 no sucesso.
Retorno 77 registra SKIP explícito, sem fingir cobertura nem falhar a suíte.
Logs e resultados ficam em target/hw-test/<execução>/.

Variáveis:
  FW_HW_TIMEOUT       Timeout por teste (padrão: 15m; sintaxe do timeout GNU).
  FW_COMPOSITOR_BIN   Binário do compositor (padrão: target/debug/fw-compositor).
  FW_TESTCLIENT_BIN   Cliente de teste (padrão: target/debug/fw-testclient).
  FW_SHELL_HOST_BIN   Host do shell (padrão: target/debug/fw-shell-host).

Segurança: só execute em TTY com watchdog e Ctrl+Alt+Shift+Esc ou acesso SSH ativos.
EOF
}

case "${1:-}" in
  --help|-h) usage; exit 0 ;;
  --list) suite_list "$TEST_DIR"; exit 0 ;;
  "") ;;
  *) usage >&2; exit 2 ;;
esac

export FW_COMPOSITOR_BIN="${FW_COMPOSITOR_BIN:-$ROOT/target/debug/fw-compositor}"
export FW_TESTCLIENT_BIN="${FW_TESTCLIENT_BIN:-$ROOT/target/debug/fw-testclient}"
export FW_SHELL_HOST_BIN="${FW_SHELL_HOST_BIN:-$ROOT/target/debug/fw-shell-host}"
if compgen -G "$TEST_DIR/*.sh" >/dev/null; then
  cargo build -p fw-compositor -p fw-testclient -p fw-shell-host
fi
suite_run "hw-test" "$TEST_DIR" "${FW_HW_TIMEOUT:-15m}"
