# ROADMAP — fonte única de verdade das tarefas

Legenda: `[ ]` pendente · `[~ @id data]` em andamento · `[x]` feito · `[!]` bloqueado. Camadas: **[C]** compositor/Rust · **[S]** SDK JS + mock + docs · **[E]** exemplo (north-star/win11).
Formato (validado por `scripts/status.py --check`): `- [ ] ID · título [camadas] · deps: IDs ou — · aceite: …`.
Princípio: **fatias verticais**. SDK e desktop de exemplo crescem junto com o compositor desde M1; protocolos entram o quanto antes (`PROTOCOLS.md`); compatibilidade com GNOME/Qt/X11 é verificada a cada marco (`COMPAT.md`).

**Gates:** G0 arquitetura congelada (M0) · G1 esqueleto vertical no hardware real (M1) · G2 gestão de janelas + CSD/SSD corretos, north-star roda (M2) · G3 protocolos da onda 1 + serviços, uso diário (M3+M4) · G4 protocolos da onda 2 + desktop com paridade Win11 (M5+M6) · G5 v1.0 (M7+M8).

---
## M0 — Repositório, ambiente e spikes
- [x] M0-01 · Esqueleto do repo: Cargo workspace (crates vazios compiláveis), pnpm workspace (core, react, vue, vanilla, fw-mock, north-star como pacote de typecheck), `rust-toolchain.toml`, `.editorconfig`, licenças [S] · deps: — · aceite: `scripts/check.sh` verde; `pnpm -r typecheck` roda (north-star pode falhar apenas por tipos do SDK ainda ausentes — registrar em stubs `.d.ts` temporários em packages/react)
- [x] M0-02 · Completar scripts: `hw-test.sh` e `conformance.sh` com estrutura real, `status.py` integrado ao `check.sh` · deps: M0-01 · aceite: scripts documentados e executáveis; STATUS regenerado
- [x] M0-03 · `bootstrap-trixie.sh` + `fw doctor`: instalar e verificar deps; registrar hardware e versões (WebKitGTK, WPE, Mesa, libinput, wayland-protocols, rustc, Smithay) [C] · deps: M0-01 · aceite: ADR-000-ambiente.md com `apt-cache policy` dos pacotes e inventário de `/usr/share/wayland-protocols`
- [x] M0-04 · Spike S1: compositor Smithay mínimo (winit) com xdg-shell abrindo apps GNOME e Qt, teclado+mouse [C] · deps: M0-03 · aceite: gnome-text-editor e kate abertos e focáveis; notas no JOURNAL
- [x] M0-05 · Spike S2: `fw-shell-host` com WebKitGTK 6.0 transparente fullscreen como cliente privilegiado; medir alpha, `set_input_region`, FPS, RSS [C] · deps: M0-04 · aceite: HTML translúcido sobre cliente; medições registradas; rascunho ADR-001
- [x] M0-06 · Spike S3: buracos + recorte de oclusão + hit-test (3 janelas sobrepostas + overlay) [C][S] · deps: M0-05 · aceite: z-order correto em captura; ponteiro vai ao alvo certo; ADR-004
- [x] M0-07 · Spike S4: transação de geometria (ack) em arrasto contínuo [C][S] · deps: M0-06 · aceite: sem desalinhamento em captura quadro a quadro; latência medida; ADR-003
- [x] M0-08 · Spike S5: backend DRM/KMS + libseat + libinput no hardware real com watchdog e saída de emergência [C] · deps: M0-04 · aceite: sessão TTY sobe, desenha, sai por atalho, SSH e watchdog com restauração segura
- [x] M0-09 · Spike S6: semântica CSD/SSD — GTK4/libadwaita, GTK3, Qt6, Chromium: geometry/insets, move/resize/show_window_menu, estados tiled/maximized, negociação de decoração [C] · deps: M0-04 · aceite: matriz preenchida em COMPAT.md; ADR-005 (decoração)
- [x] M0-10 · Spike S7: comparar B (host separado) × A (WPE embutido): RSS, latência, estabilidade em 30 min [C] · deps: M0-07 · aceite: tabela no ADR-001 + decisão
- [x] M0-11 · **Gate G0** — congelar arquitetura: ADR-001..005 finais, ARCHITECTURE atualizado, riscos reavaliados [C][S] · deps: M0-10, M0-08, M0-09, M0-02 · aceite: revisão registrada no JOURNAL

## M1 — Esqueleto vertical (compositor + shell + SDK mínimo + desktop mínimo)
- [x] M1-01 · `fw-compositor` base: loop calloop, estado, tracing, backends winit e DRM selecionáveis, config [C] · deps: M0-11 · aceite: `fw-compositor --help`; sobe nos dois backends
- [x] M1-02 · `fw-ipc` v1 (snapshot/patch/command/event/holes/ack) + geração de tipos TS integrada ao check [C][S] · deps: M0-11 · aceite: roundtrip testado; diff de tipos gerados falha o check
- [x] M1-03 · `fw-shell-host` produtivo: 1 por output, cliente privilegiado, `fw://` + CSP, ponte JS, reinício automático [C] · deps: M1-01, M1-02 · aceite: matar o host recupera a UI < 2 s com janelas abertas
- [x] M1-04 · SDK mínimo (core+react): `Shell`, `Outputs`, `Desktop`, `Layer`, `WindowLayer`, `Window.Frame/Surface`, `TitleBar`, `WindowIcon/Title/Button`, `ResizeHandles`, `useWindows/useWindow/useOutput/useWorkArea`, `fw-mock` [S] · deps: M1-02 · aceite: trechos do north-star (AppWindow, Taskbar básica) rodam no mock em vitest; stubs `.d.ts` temporários da M0-01 removidos
- [x] M1-05 · Buracos e recorte de oclusão em produção (conforme ADR-003/004) [C][S] · deps: M1-03, M1-04 · aceite: critérios de M0-06 e M0-07 em produção
- [x] M1-06 · xdg-shell completo + xdg-decoration + KDE server decoration + política `decorations` [C][S] · deps: M1-01, M1-04 · aceite: GNOME app → `client`, Qt app → `server`; `win.decorations` correto no SDK
- [x] M1-07 · Corretude CSD: window geometry/insets, input regions, pedidos move/resize/show_window_menu/min/max/fullscreen → eventos e política [C][S] · deps: M1-06 · aceite: libadwaita e Qt-CSD movem/redimensionam/abrem menu; eventos chegam ao mock
- [x] M1-08 · Seat: libinput, keymaps (ABNT2/US), repeat, cursor-shape, cursor do shell via CSS [C] · deps: M1-01 · aceite: digitar/mover em clientes e no shell
- [x] M1-09 · Backend DRM/KMS produtivo: libseat, hotplug, multi-output, watchdog, atalho de emergência, sessão `.desktop` [C] · deps: M0-08, M1-01 · aceite: sessão iniciável do display manager e encerrável; hotplug sem crash
- [x] M1-10 · `examples/win11` nasce: cópia do north-star + wallpaper, taskbar listando janelas, decoração com `Window.Frame` [E] · deps: M1-05, M1-06 · aceite: roda em `fw dev` com 3 apps (GNOME, Qt, GTK3)
- [x] M1-11 · **Gate G1** — esqueleto vertical no hardware real com matriz COMPAT nível 1 (abrir/fechar/mover/redimensionar) [C][S][E] · deps: M1-07, M1-08, M1-09, M1-10, M1-13, M1-14 · aceite: COMPAT atualizado; demonstração registrada (reaberta em 2026-12-01 e reensaiada: ponteiro invisível e decoração SSD apagada durante move/resize corrigidos; TTY `20261202T014924Z-327812` com `cursor=ok` e matriz verde nas 4 classes; hotplug físico verde em `20261202T014653Z-324441`; `GL_INVALID_VALUE` observado num arrasto SSD vai para M1-15)
- [x] M1-12 · Correções de UI do shell: lock, região de input e posicionamento das layers [C][S][E] · deps: M1-13 · aceite: sessão aninhada mostra o desktop com 3 apps visíveis, taskbar na base e input funcional no shell
- [x] M1-13 · Composição por regiões do shell: fundo, clientes+molduras e overlays; oclusão no compositor (ADR-007) [C][S][E] · deps: M1-10 · aceite: arrastar janelas sobrepostas sem recorte defasado nem repaint global; 3 apps e SSD Qt visíveis; taskbar/input corretos em captura sequencial
- [x] M1-14 · Registro de dívidas do SDK e hardening inerte pré-G1 [S] · deps: M1-13 · aceite: launch corrigido + stubs avisando + testes + check verde + diff não toca maquinaria visual
- [ ] M1-15 · Raiz do `GL_INVALID_VALUE` (size/offset out of range) no grab congelado em DRM [C] · deps: M1-11 · aceite: marcador `gl_errors=N` no `m1_11_tty.py markers` somando ao resultado; log de uma rodada de TTY com `gl_errors=0` durante os arrastos SSD, ou causa upstream (Smithay/Mesa) identificada no JOURNAL com workaround registrado

## M2 — Gestão de janelas e decoração (SSD+CSD) — o coração do SDK
- [ ] M2-01 · Grabs de mover/redimensionar (SSD e CSD) + `useWindowGrab` [C][S] · deps: M1-11 · aceite: eventos start/move/end/cancel; arrasto fluido nos 4 lados e 4 cantos
- [ ] M2-02 · Comandos de geometria e estados `tiled` + `setGeometry`, constraints, seriais de configure [C][S] · deps: M2-01 · aceite: GTK remove sombras ao snap; Qt respeita min/max
- [ ] M2-03 · Maximizar/fullscreen/minimizar: pedidos como eventos + `onWindowRequest` + restauração; scanout em fullscreen [C][S] · deps: M2-02 · aceite: botões do CSD e da moldura SSD coerentes; política substituível
- [ ] M2-04 · Menu de janela: `show_window_menu`, `win.showMenu`, `useWindowMenuRequests` [C][S][E] · deps: M2-03 · aceite: CSD e SSD abrem o mesmo menu no ponto correto; ações funcionam
- [ ] M2-05 · Foco, raise, urgência, always-on-top, diálogos/modal/parentesco (xdg-dialog), popups xdg com grab e ajuste [C][S] · deps: M2-03 · aceite: menus de apps GTK/Qt corretos sobre o shell
- [ ] M2-06 · Workspaces por output + `moveToWorkspace/Output` + `useWorkspaces/useActiveWorkspace/useShell().workspaces` [C][S][E] · deps: M2-03 · aceite: WorkspaceBar do north-star funciona
- [ ] M2-07 · Keybinds no compositor + `useKeybind` (combos, faixas, `Super` sozinho, bloqueio) [C][S] · deps: M1-11 · aceite: atalhos funcionam com app focado e com shell travado
- [ ] M2-08 · Layouts (`floating`, `tiling`, `bsp`, `defineLayout`) e `fast-wayland/snap` (layouts, zonas, `zoneAt`) [S] · deps: M2-02 · aceite: testes de propriedade (sem sobreposição, respeita gaps/work area)
- [ ] M2-09 · `usePersistedState` e `useSharedState` com broadcast multi-output [C][S] · deps: M1-11 · aceite: sobrevive a recarga do host e a crash
- [ ] M2-10 · `<Backdrop>`: blur (dual-Kawase), raio, tint no compositor [C][S] · deps: M1-05, M2-15 · aceite: blur sob painel translúcido a 60 fps
- [ ] M2-11 · `Window.Preview` e `WindowLayer scale` (mirror holes) [C][S] · deps: M1-05 · aceite: miniatura ao vivo em escala
- [ ] M2-12 · win11: moldura (Mica, cantos, botões), Snap Layouts, Snap Assist, `Super+setas`, workspaces, visão de tarefas [E] · deps: M2-04, M2-06, M2-08, M2-10, M2-11 · aceite: funciona com apps GNOME (CSD), Qt (SSD) e X11
- [ ] M2-13 · **Gate G2** — north-star compila contra o SDK e roda; matriz COMPAT nível 2 (mover/redimensionar/maximizar/menu/snap) verde para GNOME, GTK3, Qt, navegadores [C][S][E] · deps: M2-05, M2-07, M2-09, M2-12 · aceite: COMPAT atualizado; gravação registrada
- [ ] M2-14 · Autoridade única do Rust para moveToWorkspace/moveToOutput/setAlwaysOnTop/restore; store por fatia separado do mock; ids estáveis e publicação incremental [S][C] · deps: M1-11 · aceite: testes + ensaio visual aninhado reconfirmando TODOS os pontos M1-13 (arrasto SSD/CSD sem fantasma, minimize/restore pela taskbar e ShowDesktopCorner, preview, cantos, maximize/restore) com aceite do usuário + medição de publish com N janelas
- [ ] M2-15 · Envelope v2 para sombra/blur/transform e mecanismo correspondente no compositor [C][S] · deps: M1-11 · aceite: blur/sombra/animação sem crop errado + ensaio visual

## M3 — Protocolos onda 1 + XWayland + entrada avançada
- [ ] M3-01 · data-device, primary-selection, data-control (ext/wlr), `useClipboard`, DnD, `xdg_toplevel_drag` [C][S] · deps: M2-13 · aceite: copiar/colar e DnD entre GTK, Qt e X11; histórico no mock
- [ ] M3-02 · Gráficos: dmabuf, drm-syncobj, viewporter, fractional-scale, presentation-time, single-pixel, alpha-modifier, content-type, commit-timing, fifo, tearing-control [C] · deps: M2-13 · aceite: GL/Vulkan/vídeo sem artefatos em 1.25/1.5/2
- [ ] M3-03 · Ponteiro/teclado: pointer-constraints, relative-pointer, gestures, pointer-warp, shortcuts-inhibit, idle-inhibit, idle-notify + `useIdle` [C][S] · deps: M2-13 · aceite: jogo captura mouse; vídeo inibe idle
- [ ] M3-04 · Janelas: xdg-activation, xdg-foreign, xdg-system-bell, xdg-toplevel-icon/tag, xdg-output, foreign-toplevel (ext+wlr) [C][S] · deps: M2-13 · aceite: portais parentam diálogos; urgência funciona
- [ ] M3-05 · layer-shell (clientes externos), security-context, ext-session-lock + `<Lock>` + PAM + `useSession().lock/unlock` [C][S][E] · deps: M2-13 · aceite: lock não vaza conteúdo; desbloqueio por senha; painel externo usa layer-shell
- [ ] M3-06 · XWayland completo: WM X11, override-redirect, `_NET_WM_*`, clipboard/DnD, xwayland-shell, keyboard-grab, escala [C][S] · deps: M2-13 · aceite: xterm, gimp(x11), Steam abrem e funcionam
- [ ] M3-07 · tablet-v2, text-input-v3, input-method-v2, virtual-keyboard [C][S] · deps: M2-13 · aceite: IME (fcitx5/ibus) digita em GTK/Qt
- [ ] M3-08 · `crates/fw-testclient` + `scripts/conformance.sh` cobrindo PROTOCOLS onda 1 [C] · deps: M3-01, M3-02, M3-03, M3-04, M3-05 · aceite: suíte verde; PROTOCOLS atualizado
- [ ] M3-09 · win11: tela de bloqueio, painel de clipboard, indicadores de urgência [E] · deps: M3-05, M3-01 · aceite: usável com PAM real

## M4 — Serviços de desktop, portais e integração de sessão
- [ ] M4-01 · Integração de sessão: target systemd --user, env (GTK/Qt/XDG), dbus activation env, keyring, agente polkit, a11y bus [C] · deps: M3-08 · aceite: apps GNOME/Qt e Flatpak abrem sem avisos de ambiente
- [ ] M4-02 · Apps: índice .desktop, ícones do tema, fuzzy, recentes, lançamento via scope systemd; `useApps/useApp/useRecentApps`, `shell.launch` [C][S] · deps: M3-08 · aceite: 8 resultados fuzzy < 30 ms
- [ ] M4-03 · Tray (StatusNotifierItem + dbusmenu) + `useTray` [C][S] · deps: M3-08 · aceite: ícones e menus de apps reais
- [ ] M4-04 · Notificações (org.freedesktop.Notifications) com ações, urgência, DND + `useNotifications` [C][S] · deps: M3-08 · aceite: `notify-send` com ações; GNOME/Qt notificam
- [ ] M4-05 · Settings portal: `color-scheme`, `accent-color`, cursor/fontes + `useSystemAppearance` + gsettings/xsettings [C][S] · deps: M4-01 · aceite: alternar escuro/claro muda GTK/libadwaita, Qt e X11
- [ ] M4-06 · Portais próprios: Screenshot, ScreenCast, Inhibit, Background; demais via GTK [C][S] · deps: M4-01 · aceite: file chooser e screenshot em apps Flatpak e nativos
- [ ] M4-07 · Serviços como hooks: `useAudio`, `useBrightness`, `useNetwork`, `useBluetooth`, `useBattery`, `useMedia`, `useKeyboardLayout`, `useClipboard` completo [C][S] · deps: M3-08 · aceite: hooks tipados, no mock e em hardware real
- [ ] M4-08 · Sessão: logout/suspender/reiniciar/desligar (logind), idle→lock [C][S] · deps: M3-05 · aceite: fluxos reais sem perder estado
- [ ] M4-09 · win11: menu iniciar, bandeja, central de notificações/calendário, toasts, configurações rápidas, painel de widgets, widgets de desktop [E] · deps: M4-02, M4-03, M4-04, M4-05, M4-07, M4-08 · aceite: paridade funcional com north-star
- [ ] M4-10 · **Gate G3** — uso diário por 1 semana no hardware real; COMPAT nível 3 completo [C][S][E] · deps: M4-09, M4-06, M3-06, M3-07, M3-09 · aceite: relatório no JOURNAL

## M5 — Protocolos onda 2
- [ ] M5-01 · output-management + `useOutputs` com mutações (escala, modo, posição, espelhar, principal), perfis persistidos [C][S] · deps: M4-10 · aceite: configurar monitores pela UI e sobreviver a hotplug
- [ ] M5-02 · Captura: ext-image-capture/copy, screencopy, export-dmabuf + `useScreenshot` [C][S] · deps: M4-10 · aceite: região/janela/tela; screencast no navegador
- [ ] M5-03 · gamma-control (luz noturna), output-power-management, VRR, color-management, color-representation [C][S] · deps: M4-10 · aceite: luz noturna e economia de energia por tela
- [ ] M5-04 · drm-lease, ext-transient-seat, virtual-pointer, ext-workspace, ext-background-effect, KDE blur [C] · deps: M4-10 · aceite: conformance verde
- [ ] M5-05 · Multi-GPU, HiDPI misto, scanout direto em planes [C] · deps: M4-10 · aceite: matriz de hardware registrada
- [ ] M5-06 · Conformance onda 2 e revisão de `/usr/share/wayland-protocols` [C] · deps: M5-01, M5-02, M5-03, M5-04 · aceite: PROTOCOLS 100% marcado ou justificado
- [ ] M5-07 · win11: configurações de tela, ferramenta de captura, luz noturna, teclado virtual [E] · deps: M5-01, M5-02, M5-03 · aceite: usáveis em hardware real

## M6 — win11: paridade visual e funcional
Regras: sem marcas/logos/assets da Microsoft. Fonte: Selawik (OFL) ou Inter; ícones: Fluent UI System Icons (MIT); confirmar em `docs/adr/ADR-licencas.md`.
- [ ] W11-01 · Design tokens (claro/escuro, destaque), tipografia, raios, elevação, página de showcase [E] · deps: M2-12 · aceite: showcase navegável
- [ ] W11-02 · Animações de janela (abrir/fechar/minimizar/maximizar/snap) e transições de painéis [E] · deps: W11-01, M2-15 · aceite: 60 fps em hardware real
- [ ] W11-03 · Snap Groups (agrupamento lembrado na barra, restaura junto) + multi-monitor [E] · deps: M2-12 · aceite: grupos persistem
- [ ] W11-04 · Barra de tarefas completa: centralizada, fixados, indicadores, prévias ao hover, jump lists, reordenar por DnD, canto "mostrar desktop" [E] · deps: M4-09 · aceite: paridade
- [ ] W11-05 · Menu iniciar completo (fixados reordenáveis, recomendados, pastas, busca de apps/arquivos/configurações) [E] · deps: M4-09 · aceite: navegável por teclado
- [ ] W11-06 · Visão de tarefas + áreas de trabalho virtuais com barra de desktops e DnD [E] · deps: M2-12 · aceite: mover janelas entre desktops
- [ ] W11-07 · Alt+Tab com miniaturas ao vivo [E] · deps: M2-11 · aceite: fluido
- [ ] W11-08 · Área de trabalho: ícones, arrastar/soltar arquivos, menu de contexto Fluent, papel de parede/slideshow por monitor [E] · deps: M4-09 · aceite: persistência
- [ ] W11-09 · Menus de contexto Fluent universais (janela, bandeja, desktop) e foco por teclado [E] · deps: W11-01 · aceite: consistência visual
- [ ] W11-10 · Acessibilidade: navegação por teclado, contraste, leitor de tela (AT-SPI no host) [E][C] · deps: W11-05 · aceite: checklist
- [ ] W11-11 · **Gate G4** — uso diário por 1 semana, lista de bugs zerada/registrada [E] · deps: W11-02, W11-03, W11-04, W11-06, W11-07, W11-08, W11-09, W11-10, M5-06, M5-07 · aceite: relatório no JOURNAL

## M7 — DX e empacotamento
- [ ] M7-01 · `create-fast-wayland` (templates react/vue/vanilla) e CLI `fw` (new/dev/run/build/doctor/install-session) [S] · deps: W11-11 · aceite: `npm create fast-wayland` → `fw dev` funciona
- [ ] M7-02 · `@fast-wayland/vue` e `@fast-wayland/vanilla` com a mesma superfície do React + exemplos mínimos [S][E] · deps: W11-11 · aceite: mini-desktop em cada um
- [ ] M7-03 · `examples/minimal-wm` (≤ 60 linhas de TSX) [E] · deps: M2-13 · aceite: tiling + atalhos + SSD/CSD
- [ ] M7-04 · Pacotes `.deb` (compositor, host, cli, sessão, portal) + sessão no GDM/SDDM/greetd [C] · deps: W11-11 · aceite: instala em trixie limpo
- [ ] M7-05 · Docs: guia "primeiro desktop em 15 min", referência TypeDoc, cookbook (layouts, snap, decoração), FAQ [S] · deps: W11-11 · aceite: agente "novato" segue o guia sem ajuda
- [ ] M7-06 · CI: build, testes, lint, tipos gerados, conformance, empacotamento [C][S] · deps: M0-02 · aceite: pipeline verde

## M8 — Endurecimento
- [ ] M8-01 · Fuzzing do IPC e dos comandos [C] · deps: W11-11 · aceite: sem panics em 1 h
- [ ] M8-02 · Resiliência: matar host, loop infinito no JS, OOM do WebProcess, cliente malicioso [C] · deps: W11-11 · aceite: compositor intacto
- [ ] M8-03 · Orçamentos (ARCHITECTURE §12) medidos com regressão automatizada [C][S] · deps: W11-11 · aceite: relatório
- [ ] M8-04 · Soak 24 h com a matriz COMPAT inteira [C] · deps: M8-02 · aceite: sem vazamentos de memória/fd
- [ ] M8-05 · Auditoria de segurança (clientes privilegiados, CSP, permissões, lock) [C][S] · deps: W11-11 · aceite: achados corrigidos
- [ ] M8-06 · **Gate G5** — release 1.0 [C][S][E] · deps: M7-01, M7-02, M7-03, M7-04, M7-05, M7-06, M8-01, M8-03, M8-04, M8-05 · aceite: checklist de release no JOURNAL
