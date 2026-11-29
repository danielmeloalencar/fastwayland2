#!/usr/bin/env bash
# Coletores do host para o ensaio completo M0-08. Rodar via SSH same-host.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUN_ROOT="$ROOT/target/m0-08-monitor"

usage() {
  cat <<'EOF'
Uso:
  scripts/m0-08-host-monitor.sh start
  scripts/m0-08-host-monitor.sh stop [diretorio]
  scripts/m0-08-host-monitor.sh validate [diretorio]

start inicia, em segundo plano:
  journal.log  -> journalctl -f -u systemd-logind -u gdm
  sampler.log  -> VT, /sys/kernel/debug/dri/0/clients e sessões a cada 0,2s
stop encerra os grupo de processos e mantém os logs.

O diretório mais recente fica em target/m0-08-monitor/latest.
O sampler root exige sudo não interativo; sem ele, apenas o journal é iniciado.
EOF
}

ACTION="${1:-}"
case "$ACTION" in
  start)
    command -v journalctl >/dev/null || { echo "journalctl ausente" >&2; exit 1; }
    mkdir -p "$RUN_ROOT"
    RUN_DIR="$RUN_ROOT/$(date -u +%Y%m%dT%H%M%SZ)-$$"
    mkdir -p "$RUN_DIR"
    chmod 0700 "$RUN_DIR"

    journal_cmd=(journalctl -f -u systemd-logind -u gdm --output=short-precise)
    # O sampler precisa de root para /sys/kernel/debug/dri/0/clients. Sem sudo
    # a prova ficaria incompleta, então falhar agora é melhor que capturar
    # apenas "uma senha é necessária" nos arquivos de evidência.
    if ! sudo -v; then
      echo "sudo interativo falhou; execute este script em um terminal SSH interativo" >&2
      exit 1
    fi
    sudo_ok=1
    journal_cmd=(sudo -n "${journal_cmd[@]}")
    # Sem setsid: o timestamp do sudo é por TTY. Em background comum o filho
    # herda o TTY e `sudo -n` funciona; setsid quebraria essa associação.
    "${journal_cmd[@]}" > "$RUN_DIR/journal.log" 2>&1 &
    journal_pid=$!

    sampler_pid=0
    if [[ "$sudo_ok" == "1" ]]; then
      sudo -n sh -c '
        while sleep 0.2; do
          date +%s.%N
          printf "fgconsole="; fgconsole 2>&1 || true
          echo "--- dri/0/clients ---"
          cat /sys/kernel/debug/dri/0/clients 2>&1 || true
          echo "--- loginctl ---"
          loginctl list-sessions --no-legend 2>&1 || true
        done
      ' > "$RUN_DIR/sampler.log" 2>&1 &
      sampler_pid=$!
    else
      echo "AVISO: sudo -n indisponível; sampler root não iniciado" >&2
    fi

    printf 'journal_pid=%s\nsampler_pid=%s\n' "$journal_pid" "$sampler_pid" \
      > "$RUN_DIR/pids.txt"
    ln -sfnT "$RUN_DIR" "$RUN_ROOT/latest"
    echo "monitor_started=ok dir=$RUN_DIR"
    echo "journal.log=$RUN_DIR/journal.log"
    echo "sampler.log=$RUN_DIR/sampler.log (pid=$sampler_pid)"
    ;;
  validate)
    target="${2:-$RUN_ROOT/latest}"
    for name in journal.log sampler.log; do
      file="$target/$name"
      [[ -s "$file" ]] || { echo "validate=FAIL $file vazio/ausente" >&2; exit 1; }
      if grep -q 'sudo: uma senha' "$file"; then
        echo "validate=FAIL $file contém erro de sudo" >&2
        exit 1
      fi
    done
    grep -q -i -E 'logind|gdm|seat' "$target/journal.log" || {
      echo "validate=FAIL journal.log sem linhas reais de logind/gdm" >&2
      exit 1
    }
    grep -q '^--- dri/0/clients ---' "$target/sampler.log" || {
      echo "validate=FAIL sampler.log sem amostras de dri/0/clients" >&2
      exit 1
    }
    grep -q -E '^[0-9]+\.[0-9]+$' "$target/sampler.log" || {
      echo "validate=FAIL sampler.log sem timestamps" >&2
      exit 1
    }
    echo "monitor_validation=ok dir=$target"
    ;;
  stop)
    target="${2:-$RUN_ROOT/latest}"
    [[ -f "$target/pids.txt" ]] || { echo "pids.txt não encontrado em $target" >&2; exit 1; }
    journal_pid="$(awk -F= '$1 == "journal_pid" { print $2 }' "$target/pids.txt")"
    sampler_pid="$(awk -F= '$1 == "sampler_pid" { print $2 }' "$target/pids.txt")"
    for pid in "$journal_pid" "$sampler_pid"; do
      [[ "$pid" =~ ^[0-9]+$ && "$pid" -gt 1 ]] || continue
      kill -TERM "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    done
    echo "monitor_stopped=ok dir=$target"
    ;;
  --help|-h|help|"")
    usage
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac
