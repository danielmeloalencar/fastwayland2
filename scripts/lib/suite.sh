#!/usr/bin/env bash
# Runner compartilhado pelos testes de hardware e conformidade.

suite_list() {
  local tests_dir="$1"
  local -a tests=("$tests_dir"/*.sh)
  if [[ ! -e "${tests[0]}" ]]; then
    printf '(nenhum teste registrado)\n'
    return
  fi
  local test
  for test in "${tests[@]}"; do
    basename "$test"
  done
}

suite_run() {
  local suite_name="$1"
  local tests_dir="$2"
  local timeout="$3"
  shift 3
  local -a tests=("$tests_dir"/*.sh)

  if [[ ! -e "${tests[0]}" ]]; then
    printf '%s: nenhum teste registrado; estrutura pronta.\n' "$suite_name"
    return 0
  fi
  if ! command -v timeout >/dev/null 2>&1; then
    printf '%s: comando obrigatório não encontrado: timeout\n' "$suite_name" >&2
    return 1
  fi

  local run_id log_dir
  run_id="$(date -u +%Y%m%dT%H%M%SZ)-$$"
  log_dir="$ROOT/target/$suite_name/$run_id"
  mkdir -p "$log_dir"
  printf '%s: %d teste(s); logs em %s\n' "$suite_name" "${#tests[@]}" "$log_dir"

  local failed=0 skipped=0 passed=0 test name status
  for test in "${tests[@]}"; do
    name="$(basename "$test")"
    printf '\n== %s: %s (timeout %s)\n' "$suite_name" "$name" "$timeout"
    set +e
    (
      cd "$ROOT"
      export FW_SUITE_LOG_DIR="$log_dir"
      export FW_SUITE_TEST_NAME="$name"
      timeout --signal=TERM --kill-after=10s "$timeout" bash "$test"
    ) 2>&1 | tee "$log_dir/$name.log"
    status=${PIPESTATUS[0]}
    set -e
    if [[ $status -eq 77 ]]; then
      printf 'SKIP: %s (pré-requisito explícito ausente)\n' "$name" | tee "$log_dir/$name.result"
      ((skipped += 1))
    elif [[ $status -eq 124 || $status -eq 137 ]]; then
      printf 'TIMEOUT: %s (%s)\n' "$name" "$status" | tee "$log_dir/$name.result"
      failed=1
    elif [[ $status -ne 0 ]]; then
      printf 'FAIL: %s (%s)\n' "$name" "$status" | tee "$log_dir/$name.result"
      failed=1
    else
      printf 'PASS: %s\n' "$name" | tee "$log_dir/$name.result"
      ((passed += 1))
    fi
  done

  if [[ $failed -ne 0 ]]; then
    printf '\n%s: FALHOU; evidências em %s\n' "$suite_name" "$log_dir" >&2
    return 1
  fi
  if [[ $skipped -gt 0 ]]; then
    printf '\n%s: PASSOU COM SKIPS (%d passaram, %d pularam); cobertura pulada NÃO validada; evidências em %s\n' \
      "$suite_name" "$passed" "$skipped" "$log_dir"
  else
    printf '\n%s: PASSOU (%d testes); evidências em %s\n' "$suite_name" "$passed" "$log_dir"
  fi
}
