#!/usr/bin/env bash
# Verificação única para agentes e CI. Cresce junto com o repositório.
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== roadmap";  python3 scripts/status.py --check
if [ -f Cargo.toml ]; then
  echo "== rust"; cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
fi
if [ -f pnpm-workspace.yaml ]; then
  echo "== js (inclui docs/spec/north-star)"; pnpm -r typecheck; pnpm -r test
fi
echo "OK"
