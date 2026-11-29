#!/usr/bin/env bash
# Verificação única para agentes e CI. Cresce junto com o repositório.
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== roadmap + STATUS"; python3 scripts/status.py --check
echo "== scripts"; python3 -m unittest discover -s scripts/tests -p '*_test.py'
if [ -f Cargo.toml ]; then
  echo "== rust"; cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  echo "== tipos gerados (fw-ipc)"
  cargo run -q -p fw-ipc --bin generate_types -- packages/core/src/generated/ipc.d.ts --check
fi
if [ -f pnpm-workspace.yaml ]; then
  echo "== js (inclui docs/spec/north-star)"; pnpm -r typecheck; pnpm -r test
fi
echo "OK"
