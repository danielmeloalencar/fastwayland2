# PROTOCOLS — cobertura de protocolos Wayland

Meta: **suportar todos os protocolos estáveis, staging e unstable com adoção real**, o mais cedo possível. Nomes/versões devem ser confirmados contra os XML locais (`ls /usr/share/wayland-protocols`) e contra a versão pinada do Smithay (M0-03). Se o Smithay não cobrir, implementar em `crates/fw-protocols`.
Um protocolo vira `[x]` com: implementação + teste de conformidade (`scripts/conformance.sh`) + exposição no SDK quando aplicável (coluna SDK).

> M0-09 instrumentou `xdg-decoration (unstable-v1)` e `org_kde_kwin_server_decoration` em modo de spike (`FW_CSD_SPIKE=1`) e mediu negociação com GTK4/GTK3/Qt6/Chromium (COMPAT.md, ADR-005). Isso **não** marca os protocolos como `[x]`: faltam implementação de produção, caso em `scripts/conformance.sh` e exposição no SDK (M1-06/M1-07).

| ✓ | Protocolo | Marco | Por quê / SDK |
|---|---|---|---|
| [ ] | wl_compositor, wl_subcompositor, wl_shm, wl_output, wl_seat, wl_data_device_manager | M1 | base |
| [ ] | xdg-shell (v6+: wm_capabilities, configure_bounds, tiled/suspended/constrained) | M1 | janelas; `WindowState` |
| [ ] | xdg-decoration (unstable-v1) | M1 | SSD/CSD; `win.decorations` |
| [ ] | org_kde_kwin_server_decoration | M1 | Qt/KDE legado |
| [ ] | xdg-output (unstable-v1) | M3 | nomes/geometria de outputs |
| [ ] | cursor-shape-v1 | M1 | cursor sem temas por cliente |
| [ ] | viewporter, fractional-scale-v1 | M3 | HiDPI fracionário |
| [ ] | linux-dmabuf-v1 | M3 | GL/Vulkan/vídeo |
| [ ] | linux-drm-syncobj-v1 (explicit sync) | M3 | GPUs modernas/Vulkan |
| [ ] | presentation-time | M3 | vídeo/jogos |
| [ ] | single-pixel-buffer-v1, alpha-modifier-v1, content-type-v1 | M3 | toolkits modernos |
| [ ] | commit-timing-v1, fifo-v1, tearing-control-v1 | M3 | jogos/latência |
| [ ] | xdg-activation-v1 | M3 | foco/urgência; `win.urgent` |
| [ ] | xdg-dialog-v1 | M2 | modais; `win.modal` |
| [ ] | xdg-foreign (unstable-v2) | M3 | portais, diálogos filhos |
| [ ] | xdg-toplevel-drag-v1 | M3 | arrastar abas para fora |
| [ ] | xdg-toplevel-icon-v1, xdg-toplevel-tag-v1 | M3 | ícones/tags de janela |
| [ ] | xdg-system-bell-v1 | M3 | sino do sistema |
| [ ] | data-device (clipboard, DnD), primary-selection (unstable-v1) | M3 | `useClipboard` |
| [ ] | ext-data-control-v1, zwlr_data_control_manager_v1 | M3 | gerenciadores de clipboard |
| [ ] | pointer-constraints, relative-pointer, pointer-gestures (unstable-v1) | M3 | jogos, touchpads |
| [ ] | pointer-warp-v1 | M3 | apps que reposicionam o ponteiro |
| [ ] | keyboard-shortcuts-inhibit, idle-inhibit (unstable-v1) | M3 | VMs, vídeo |
| [ ] | ext-idle-notify-v1 | M3 | `useIdle` |
| [ ] | ext-session-lock-v1 | M3 | plano `<Lock>`; `useSession` |
| [ ] | wlr-layer-shell-unstable-v1 | M3 | clientes de painel/overlay externos |
| [ ] | ext-foreign-toplevel-list-v1, zwlr_foreign_toplevel_management_v1 | M3 | listas de janelas externas |
| [ ] | security-context-v1 | M3 | sandbox (Flatpak) |
| [ ] | xwayland-shell-v1, xwayland-keyboard-grab (unstable-v1) + XWayland | M3 | apps X11 |
| [ ] | tablet (unstable-v2) | M3 | canetas/mesas |
| [ ] | text-input (unstable-v3), input-method (unstable-v2), zwp_virtual_keyboard | M3 | IME/teclado virtual |
| [ ] | zwlr_virtual_pointer_manager_v1, ext-transient-seat-v1 | M5 | automação/acessibilidade |
| [ ] | zwlr_output_management, zwlr_output_power_management | M5 | `useOutputs` (config de telas) |
| [ ] | zwlr_gamma_control | M5 | luz noturna |
| [ ] | ext-image-capture-source-v1, ext-image-copy-capture-v1, zwlr_screencopy, zwlr_export_dmabuf | M5 | screenshots/screencast; `useScreenshot` |
| [ ] | color-management-v1, color-representation-v1 | M5 | cor/HDR |
| [ ] | drm-lease-v1 | M5 | VR |
| [ ] | ext-workspace-v1 | M5 | pagers externos |
| [ ] | ext-background-effect-v1, org_kde_kwin_blur | M5 | blur pedido por clientes |
| [ ] | wl_fixes e demais staging surgidos | M5 | revisão trimestral de `/usr/share/wayland-protocols` |

Regra: ao fim de M3 e M5, rodar `wayland-info` (pacote wayland-utils) e comparar com esta tabela; divergências viram tarefas.
