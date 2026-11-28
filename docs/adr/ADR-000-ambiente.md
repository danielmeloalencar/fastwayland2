# ADR-000 — Ambiente Debian trixie

- Status: aceito
- Data: 2026-11-28
- Tarefa: M0-03
- Fonte: inventário gerado por `fw doctor --markdown`

## Decisão
O host de referência é Debian trixie. O shell usará WebKitGTK 6.0 em processo separado; WPE permanece alternativa para o spike M0-10. Nenhum pacote é instalado pelo diagnóstico. A toolchain só muda por ADR após compilar o grafo Smithay completo.

## Resumo das verificações

| Resultado | Área | Item | Detalhes |
|---|---|---|---|
| OK | Sistema | Debian trixie | Debian GNU/Linux 13 (trixie) |
| OK | Ferramentas | rustc | rustc 1.85.1 (4eb161250 2025-03-15) (built from a source tarball) (mínimo 1.85.1) |
| OK | Ferramentas | cargo | cargo 1.85.1 (d73d2caf9 2024-12-31) (mínimo 1.85.1) |
| OK | Ferramentas | node | v20.19.2 (mínimo 20.19.0) |
| OK | Ferramentas | pnpm | 12.23.0 (mínimo 12.0.0) |
| OK | Ferramentas | python3 | Python 3.13.5 (mínimo 3.11.0) |
| OK | Pacotes | build-essential | ii  12.12 |
| OK | Pacotes | pkg-config | ii  1.8.1-4 |
| OK | Pacotes | rustc | ii  1.85.1+dfsg1-1+deb13u1 |
| OK | Pacotes | cargo | ii  1.85.1+dfsg1-1+deb13u1 |
| OK | Pacotes | libwayland-dev | ii  1.23.1-3 |
| OK | Pacotes | wayland-protocols | ii  1.44-1 |
| OK | Pacotes | libinput-dev | ii  1.28.1-1+deb13u1 |
| OK | Pacotes | libseat-dev | ii  0.9.1-1 |
| OK | Pacotes | libudev-dev | ii  257.13-1~deb13u1 |
| OK | Pacotes | libgbm-dev | ii  25.0.7-2+deb13u1 |
| OK | Pacotes | libdrm-dev | ii  2.4.124-2 |
| OK | Pacotes | libegl-dev | ii  1.7.0-1+b2 |
| OK | Pacotes | libgles-dev | ii  1.7.0-1+b2 |
| OK | Pacotes | libxkbcommon-dev | ii  1.7.0-2 |
| OK | Pacotes | libgtk-4-dev | ii  4.18.6+ds-2 |
| OK | Pacotes | libwebkitgtk-6.0-dev | ii  2.54.3-1~deb13u1 |
| OK | Pacotes | libwpe-1.0-dev | ii  1.16.2-1 |
| OK | Pacotes | libwpewebkit-2.0-dev | ii  2.48.3-1 |
| OK | Pacotes | mesa-vulkan-drivers | ii  25.0.7-2+deb13u1 |
| OK | Pacotes | xwayland | ii  2:24.1.6-1 |
| AVISO | Pacotes | wayland-utils | un |
| AVISO | Pacotes | vulkan-tools | un |
| OK | Pacotes | mesa-utils | ii  9.0.0-2+b2 |
| AVISO | Pacotes | wpewebkit-driver | não instalado (dpkg-query: nenhum pacote encontrado correspondente a wpewebkit-driver) |
| OK | Pacotes | gnome-text-editor | ii  48.3-3 |
| OK | Pacotes | kate | ii  4:25.04.3-2 |
| AVISO | Pacotes | mousepad | não instalado (dpkg-query: nenhum pacote encontrado correspondente a mousepad) |
| OK | Pacotes | firefox-esr | ii  153.8.0esr-1~deb13u1 |
| AVISO | Pacotes | chromium | un |
| OK | pkg-config | wayland-client | 1.23.1 |
| OK | pkg-config | wayland-server | 1.23.1 |
| OK | pkg-config | wayland-egl | 18.1.0 |
| OK | pkg-config | wayland-cursor | 1.23.1 |
| OK | pkg-config | xkbcommon | 1.7.0 |
| OK | pkg-config | libinput | 1.28.1 |
| OK | pkg-config | libseat | 0.9.1 |
| OK | pkg-config | libudev | 257 |
| OK | pkg-config | gbm | 25.0.7-2+deb13u1 |
| OK | pkg-config | libdrm | 2.4.124 |
| OK | pkg-config | egl | 1.5 |
| OK | pkg-config | glesv2 | 3.2 |
| OK | pkg-config | gtk4 | 4.18.6 |
| OK | pkg-config | webkitgtk-6.0 | 2.54.3 |
| OK | pkg-config | wpe-1.0 | 1.16.2 |
| OK | pkg-config | wpe-webkit-2.0 | 2.48.3 |
| OK | Wayland | inventário de protocolos | 55 XMLs em /usr/share/wayland-protocols |
| AVISO | Rust | Smithay | 0.7.0 planejado (MSRV declarado 1.80.1); o grafo será fixado e compilado na M0-04 |

## Hardware e sessão

| Item | Valor |
|---|---|
| Kernel | Linux 6.12.118+deb13-amd64 x86_64 GNU/Linux |
| CPUs | 16 |
| CPU | AMD Ryzen 7 5700X 8-Core Processor |
| Memória | Mem.: 46Gi 7,7Gi 21Gi 138Mi 17Gi 39Gi |
| GPU | 07:00.0 VGA compatible controller [0300]: NVIDIA Corporation GA106 [GeForce RTX 3060 Lite Hash Rate] [10de:2504] (rev a1) |
| /dev/dri | card0 renderD128 |
| Sessão atual | XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME WAYLAND_DISPLAY=wayland-0 |

## `apt-cache policy`

```text
build-essential:
  Instalado: 12.12
  Candidato: 12.12
  Tabela de versão:
 *** 12.12 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
pkg-config:
  Instalado: 1.8.1-4
  Candidato: 1.8.1-4
  Tabela de versão:
 *** 1.8.1-4 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
rustc:
  Instalado: 1.85.1+dfsg1-1+deb13u1
  Candidato: 1.85.1+dfsg1-1+deb13u1
  Tabela de versão:
 *** 1.85.1+dfsg1-1+deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
cargo:
  Instalado: 1.85.1+dfsg1-1+deb13u1
  Candidato: 1.85.1+dfsg1-1+deb13u1
  Tabela de versão:
 *** 1.85.1+dfsg1-1+deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libwayland-dev:
  Instalado: 1.23.1-3
  Candidato: 1.23.1-3
  Tabela de versão:
 *** 1.23.1-3 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
wayland-protocols:
  Instalado: 1.44-1
  Candidato: 1.44-1
  Tabela de versão:
 *** 1.44-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libinput-dev:
  Instalado: 1.28.1-1+deb13u1
  Candidato: 1.28.1-1+deb13u1
  Tabela de versão:
 *** 1.28.1-1+deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        500 http://security.debian.org stable-security/main amd64 Packages
        100 /var/lib/dpkg/status
libseat-dev:
  Instalado: 0.9.1-1
  Candidato: 0.9.1-1
  Tabela de versão:
 *** 0.9.1-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libudev-dev:
  Instalado: 257.13-1~deb13u1
  Candidato: 257.13-1~deb13u1
  Tabela de versão:
 *** 257.13-1~deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libgbm-dev:
  Instalado: 25.0.7-2+deb13u1
  Candidato: 25.0.7-2+deb13u1
  Tabela de versão:
 *** 25.0.7-2+deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libdrm-dev:
  Instalado: 2.4.124-2
  Candidato: 2.4.124-2
  Tabela de versão:
 *** 2.4.124-2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libegl-dev:
  Instalado: 1.7.0-1+b2
  Candidato: 1.7.0-1+b2
  Tabela de versão:
 *** 1.7.0-1+b2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libgles-dev:
  Instalado: 1.7.0-1+b2
  Candidato: 1.7.0-1+b2
  Tabela de versão:
 *** 1.7.0-1+b2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libxkbcommon-dev:
  Instalado: 1.7.0-2
  Candidato: 1.7.0-2
  Tabela de versão:
 *** 1.7.0-2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libgtk-4-dev:
  Instalado: 4.18.6+ds-2
  Candidato: 4.18.6+ds-2
  Tabela de versão:
 *** 4.18.6+ds-2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libwebkitgtk-6.0-dev:
  Instalado: 2.54.3-1~deb13u1
  Candidato: 2.54.3-1~deb13u1
  Tabela de versão:
 *** 2.54.3-1~deb13u1 500
        500 http://security.debian.org stable-security/main amd64 Packages
        100 /var/lib/dpkg/status
     2.52.6-1~deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
libwpe-1.0-dev:
  Instalado: 1.16.2-1
  Candidato: 1.16.2-1
  Tabela de versão:
 *** 1.16.2-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
libwpewebkit-2.0-dev:
  Instalado: 2.48.3-1
  Candidato: 2.48.3-1
  Tabela de versão:
 *** 2.48.3-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
mesa-vulkan-drivers:
  Instalado: 25.0.7-2+deb13u1
  Candidato: 25.0.7-2+deb13u1
  Tabela de versão:
 *** 25.0.7-2+deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
xwayland:
  Instalado: 2:24.1.6-1
  Candidato: 2:24.1.6-1
  Tabela de versão:
 *** 2:24.1.6-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
wayland-utils:
  Instalado: (nenhum)
  Candidato: 1.2.0-2
  Tabela de versão:
     1.2.0-2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
vulkan-tools:
  Instalado: (nenhum)
  Candidato: 1.4.304.0+dfsg1-1
  Tabela de versão:
     1.4.304.0+dfsg1-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
mesa-utils:
  Instalado: 9.0.0-2+b2
  Candidato: 9.0.0-2+b2
  Tabela de versão:
 *** 9.0.0-2+b2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
wpewebkit-driver:
  Instalado: (nenhum)
  Candidato: 2.48.3-1
  Tabela de versão:
     2.48.3-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
gnome-text-editor:
  Instalado: 48.3-3
  Candidato: 48.3-3
  Tabela de versão:
 *** 48.3-3 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
kate:
  Instalado: 4:25.04.3-2
  Candidato: 4:25.04.3-2
  Tabela de versão:
 *** 4:25.04.3-2 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
mousepad:
  Instalado: (nenhum)
  Candidato: 0.6.3-1
  Tabela de versão:
     0.6.3-1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
firefox-esr:
  Instalado: 153.8.0esr-1~deb13u1
  Candidato: 153.8.0esr-1~deb13u1
  Tabela de versão:
 *** 153.8.0esr-1~deb13u1 500
        500 http://security.debian.org stable-security/main amd64 Packages
        100 /var/lib/dpkg/status
     153.5.1esr-1~deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
chromium:
  Instalado: (nenhum)
  Candidato: 156.0.8078.114-1~deb13u1
  Tabela de versão:
     156.0.8078.114-1~deb13u1 500
        500 http://security.debian.org stable-security/main amd64 Packages
     156.0.8078.79-1~deb13u1 500
        500 http://mirror.ufscar.br/debian stable/main amd64 Packages
```

## Inventário de `/usr/share/wayland-protocols`

55 XMLs encontrados:

```text
stable/linux-dmabuf/linux-dmabuf-v1.xml
stable/presentation-time/presentation-time.xml
stable/tablet/tablet-v2.xml
stable/viewporter/viewporter.xml
stable/xdg-shell/xdg-shell.xml
staging/alpha-modifier/alpha-modifier-v1.xml
staging/color-management/color-management-v1.xml
staging/color-representation/color-representation-v1.xml
staging/commit-timing/commit-timing-v1.xml
staging/content-type/content-type-v1.xml
staging/cursor-shape/cursor-shape-v1.xml
staging/drm-lease/drm-lease-v1.xml
staging/ext-data-control/ext-data-control-v1.xml
staging/ext-foreign-toplevel-list/ext-foreign-toplevel-list-v1.xml
staging/ext-idle-notify/ext-idle-notify-v1.xml
staging/ext-image-capture-source/ext-image-capture-source-v1.xml
staging/ext-image-copy-capture/ext-image-copy-capture-v1.xml
staging/ext-session-lock/ext-session-lock-v1.xml
staging/ext-transient-seat/ext-transient-seat-v1.xml
staging/ext-workspace/ext-workspace-v1.xml
staging/fifo/fifo-v1.xml
staging/fractional-scale/fractional-scale-v1.xml
staging/linux-drm-syncobj/linux-drm-syncobj-v1.xml
staging/security-context/security-context-v1.xml
staging/single-pixel-buffer/single-pixel-buffer-v1.xml
staging/tearing-control/tearing-control-v1.xml
staging/xdg-activation/xdg-activation-v1.xml
staging/xdg-dialog/xdg-dialog-v1.xml
staging/xdg-system-bell/xdg-system-bell-v1.xml
staging/xdg-toplevel-drag/xdg-toplevel-drag-v1.xml
staging/xdg-toplevel-icon/xdg-toplevel-icon-v1.xml
staging/xdg-toplevel-tag/xdg-toplevel-tag-v1.xml
staging/xwayland-shell/xwayland-shell-v1.xml
unstable/fullscreen-shell/fullscreen-shell-unstable-v1.xml
unstable/idle-inhibit/idle-inhibit-unstable-v1.xml
unstable/input-method/input-method-unstable-v1.xml
unstable/input-timestamps/input-timestamps-unstable-v1.xml
unstable/keyboard-shortcuts-inhibit/keyboard-shortcuts-inhibit-unstable-v1.xml
unstable/linux-dmabuf/linux-dmabuf-unstable-v1.xml
unstable/linux-explicit-synchronization/linux-explicit-synchronization-unstable-v1.xml
unstable/pointer-constraints/pointer-constraints-unstable-v1.xml
unstable/pointer-gestures/pointer-gestures-unstable-v1.xml
unstable/primary-selection/primary-selection-unstable-v1.xml
unstable/relative-pointer/relative-pointer-unstable-v1.xml
unstable/tablet/tablet-unstable-v1.xml
unstable/tablet/tablet-unstable-v2.xml
unstable/text-input/text-input-unstable-v1.xml
unstable/text-input/text-input-unstable-v3.xml
unstable/xdg-decoration/xdg-decoration-unstable-v1.xml
unstable/xdg-foreign/xdg-foreign-unstable-v1.xml
unstable/xdg-foreign/xdg-foreign-unstable-v2.xml
unstable/xdg-output/xdg-output-unstable-v1.xml
unstable/xdg-shell/xdg-shell-unstable-v5.xml
unstable/xdg-shell/xdg-shell-unstable-v6.xml
unstable/xwayland-keyboard-grab/xwayland-keyboard-grab-unstable-v1.xml
```
