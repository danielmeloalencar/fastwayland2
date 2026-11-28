#!/usr/bin/env bash
# Conformidade Wayland: testes em tests/conformance/*.sh controlam compositor e clientes.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/suite.sh
source "$ROOT/scripts/lib/suite.sh"
TEST_DIR="$ROOT/tests/conformance"

usage() {
  cat <<'EOF'
Uso: scripts/conformance.sh [--list]

Executa todos os testes de conformidade em tests/conformance/*.sh, em ordem lexical.
Cada teste recebe FW_SUITE_LOG_DIR, FW_SUITE_TEST_NAME, FW_COMPOSITOR_BIN e
FW_TESTCLIENT_BIN, e deve retornar 0 no sucesso. Logs ficam em
target/conformance/<execução>/.

Variáveis:
  FW_CONFORMANCE_TIMEOUT  Timeout por teste (padrão: 5m).
  FW_COMPOSITOR_BIN       Binário do compositor.
  FW_TESTCLIENT_BIN       Cliente de conformidade.

Um protocolo só pode ser marcado em PROTOCOLS.md com implementação e evidência real.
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
if compgen -G "$TEST_DIR/*.sh" >/dev/null; then
  cargo build -p fw-compositor -p fw-testclient
fi
suite_run "conformance" "$TEST_DIR" "${FW_CONFORMANCE_TIMEOUT:-5m}"
