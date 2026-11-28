#!/usr/bin/env bash
# Verifica e, somente com --install, instala as dependências de build no Debian trixie.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

REQUIRED_PACKAGES=(
  build-essential pkg-config rustc cargo
  libwayland-dev wayland-protocols libinput-dev libseat-dev libudev-dev
  libgbm-dev libdrm-dev libegl-dev libgles-dev libxkbcommon-dev
  libgtk-4-dev libwebkitgtk-6.0-dev libwpe-1.0-dev libwpewebkit-2.0-dev
  mesa-vulkan-drivers xwayland
)
OPTIONAL_PACKAGES=(
  wayland-utils vulkan-tools mesa-utils wpewebkit-driver
  gnome-text-editor kate mousepad firefox-esr chromium
)

usage() {
  cat <<'EOF'
Uso: scripts/bootstrap-trixie.sh [--check | --install]

--check (padrão)  Verifica sistema, candidatos APT e pacotes instalados; não altera o host.
--install         Instala somente os pacotes obrigatórios ausentes via apt-get.
                  Requer root ou sudo e faz `apt-get update` antes da instalação.

O inventário completo é gerado separadamente por:
  cargo run -p fw-cli -- doctor --markdown > docs/adr/ADR-000-ambiente.md
EOF
}

mode=check
case "${1:-}" in
  --check|"") ;;
  --install) mode=install ;;
  --help|-h) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac
if [[ $# -gt 1 ]]; then
  usage >&2
  exit 2
fi

if [[ ! -r /etc/os-release ]]; then
  echo "bootstrap: /etc/os-release não encontrado" >&2
  exit 1
fi
# shellcheck disable=SC1091
source /etc/os-release
if [[ "${ID:-}" != debian || "${VERSION_ID:-}" != 13 ]]; then
  echo "bootstrap: host não suportado: ${PRETTY_NAME:-desconhecido}; exige Debian 13 (trixie)" >&2
  exit 1
fi

missing=()
unavailable=()
for package in "${REQUIRED_PACKAGES[@]}"; do
  candidate="$(apt-cache policy "$package" | sed -n 's/^[[:space:]]*Candidato:[[:space:]]*//p')"
  if [[ -z "$candidate" || "$candidate" == "(nenhum)" ]]; then
    unavailable+=("$package")
    continue
  fi
  if ! dpkg-query -W -f='${db:Status-Abbrev}' "$package" 2>/dev/null | grep -q '^ii'; then
    missing+=("$package")
  fi
done

if [[ ${#unavailable[@]} -gt 0 ]]; then
  printf 'bootstrap: pacote(s) sem candidato APT: %s\n' "${unavailable[*]}" >&2
  exit 1
fi
if [[ ${#missing[@]} -eq 0 ]]; then
  echo "bootstrap: todas as ${#REQUIRED_PACKAGES[@]} dependências obrigatórias estão instaladas."
else
  printf 'bootstrap: dependências ausentes: %s\n' "${missing[*]}"
fi

if [[ "$mode" == install ]]; then
  if [[ ${#missing[@]} -eq 0 ]]; then
    exit 0
  fi
  if [[ $EUID -eq 0 ]]; then
    apt=(apt-get)
  elif command -v sudo >/dev/null 2>&1; then
    apt=(sudo apt-get)
  else
    echo "bootstrap: --install exige root ou sudo" >&2
    exit 1
  fi
  "${apt[@]}" update
  "${apt[@]}" install --no-install-recommends "${missing[@]}"
elif [[ ${#missing[@]} -gt 0 ]]; then
  echo "bootstrap: execute scripts/bootstrap-trixie.sh --install para instalá-las." >&2
  exit 1
fi

cargo run --manifest-path "$ROOT/Cargo.toml" -p fw-cli -- doctor
printf 'Pacotes opcionais (não necessários para o build): %s\n' "${OPTIONAL_PACKAGES[*]}"
