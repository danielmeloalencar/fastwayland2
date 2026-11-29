# ARCHITECTURE — fast-wayland

> Itens 🔬 são hipóteses a validar nos spikes de M0; o resultado vira ADR em `docs/adr/` e este documento é atualizado.

## 1. Princípios
1. **SDK, não compositor em JS.** Rust: Wayland, input, DRM/KMS, composição, efeitos. JS/HTML/CSS: aparência e política (layout, snap, foco, atalhos, painéis).
2. **Mecanismo no Rust, política no JS.** Rust sabe mover/redimensionar e emite eventos; o JS decide que arrastar até a borda mostra preview e qual geometria aplicar.
3. **Criar > customizar.** Sem "chaves de tema". Tudo é componente. Layouts são funções puras.
4. **Estabilidade:** falha do JS/WebKit não derruba a sessão; sem JS o compositor roda com política padrão (decoração do cliente, floating).
5. **DX de júnior:** o `north-star` é o alvo.
6. **Compatibilidade total de clientes:** GNOME/GTK, Qt, XWayland, qualquer cliente; CSD e SSD de primeira classe.
7. **Protocolos o mais cedo possível** (`PROTOCOLS.md`) e **SDK + desktop de exemplo crescendo juntos** (fatias verticais).
8. WebKit do Debian trixie, nunca embutido/vendorizado.

## 2. Modelo de processos (ADR-001 🔬)
```
fw-compositor (Rust, Smithay) — autoridade do estado, único dono de DRM/libinput
  │ Wayland (fd privado, cliente "privilegiado")        │ socket Unix privado (fw-ipc)
  ▼                                                     ▼
fw-shell-host ×N (1 por output) — GTK4 + WebKitGTK 6.0, WebView transparente fullscreen
  └─ WebProcess: página do desktop (React/Vue/vanilla) + SDK JS
clientes Wayland (GNOME, Qt, …) → xdg-shell;  clientes X11 → XWayland (compositor atua como WM X11)
```
- **Hipótese padrão (B):** `fw-shell-host` é processo separado, iniciado pelo compositor com um fd Wayland marcado *privilegiado*. Seu `xdg_toplevel` fullscreen sem decoração é reconhecido como **plano do shell** (fora da lista de janelas). Ganho: isolamento de crash; compositor não linka WebKit.
- **Alternativa (A):** WPE WebKit em processo, exportando dmabuf. Só se B falhar em latência/sincronia (M0-10).
- Pacotes trixie para WebKitGTK 6.0 / WPE: **verificar** (`apt-cache policy`) em M0-03.
- 1 página por output. `useState` é **por output**; `usePersistedState` (disco + todas as páginas) e `useSharedState` (memória + todas as páginas) compartilham. Atalhos globais são entregues à página do **output focado**.

## 3. Composição: buracos (holes) + recorte de oclusão 🔬
Ordem por output, de baixo para cima:
1. Fundo e *backdrop effects* (blur) pedidos pelo shell.
2. **Superfícies de clientes** (z-order do compositor) + holes `mirror` (cópias escaladas para previews/overview).
3. **Plano do shell** (textura WebKit com alpha). `<Window.Surface/>` é um buraco transparente.
4. Popups xdg, ícones de DnD.
5. Plano de **lock** (ext-session-lock; só ele é visível quando travado) e cursor.

Problema: com o shell acima das superfícies, a moldura da janela B (abaixo) cobriria a superfície de A (acima). **Solução padrão:** o SDK gera, em cada `Window.Frame`, um recorte (`clip-path`) subtraindo o retângulo **opaco** (moldura+buraco, sem sombra) das janelas acima. Sombras ficam intactas; o empilhamento do DOM resolve sombra de A sobre B. Para janelas CSD o retângulo opaco é a `geometry` (sem sombras do cliente); limitação conhecida: sombra CSD de A pode ficar sob a moldura SSD de B (registrar em COMPAT; tarefa de refino).
Fullscreen opaco: shell do output oculto ⇒ scanout direto. Critérios: M0-06.

## 4. Decoração: SSD e CSD (crítico para GNOME/Qt) 🔬
Cada janela tem `decorations: "server" | "client" | "none"`, decidido por negociação + política (`defineDesktop({ decorations })`: `"auto"` respeita o cliente, `"server"`/`"client"` expressam preferência, honrada só se o cliente suportar).

| Situação | Cliente | Compositor | O que o JS vê |
|---|---|---|---|
| Cliente desenha a própria moldura (libadwaita/GTK4, Chromium, muitos Qt) | CSD | respeita; não forçar | `decorations:"client"`; `AppWindow` renderiza só `<Window.Surface/>` |
| Cliente aceita moldura do servidor (xdg-decoration; `org_kde_kwin_server_decoration` p/ Qt/KDE legado) | SSD | anuncia SSD conforme política | `decorations:"server"`; JS desenha `Window.Frame` |
| Janela X11 | `_MOTIF_WM_HINTS`/`_NET_WM_*` | compositor atua como WM X11 | `kind:"x11"`, decoração conforme hints |

Requisitos para CSD funcionar **completo**:
- **Geometria:** respeitar `xdg_surface.set_window_geometry`. `win.geometry` = área visível (sem sombras); `win.bufferInsets` = sombras. O compositor posiciona o buffer em `geometry − insets`. Regiões de input do cliente (margens invisíveis de resize) são respeitadas.
- **Mover:** `xdg_toplevel.move(seat, serial)` inicia grab no compositor e emite eventos `grab` ao JS — **snap/preview funcionam também para janelas CSD**.
- **Redimensionar:** `xdg_toplevel.resize(edge)` idem.
- **Menu de janela:** `xdg_toplevel.show_window_menu(x,y)` ⇒ evento `window-menu` (ponto em coords do output) ⇒ `useWindowMenuRequests`. Clique direito/Alt+Espaço na moldura SSD chama `win.showMenu()` (mesmo evento).
- **Botões do CSD:** `set_minimized`, `set_maximized/unset_maximized`, `set_fullscreen/unset_fullscreen` chegam como **pedidos** (política padrão: aceitar; o desktop pode interceptar via `onWindowRequest`). `close` é tratado pelo cliente (`xdg_toplevel.close` enviado pelo compositor quando `win.close()`).
- **Estados enviados nos `configure`:** `activated`, `maximized`, `fullscreen`, `resizing`, `tiled_left/right/top/bottom`, `suspended`, `constrained`; `configure_bounds`; `wm_capabilities` (window_menu, maximize, fullscreen, minimize). Snap com `setGeometry(rect,{tiled})` faz GTK remover sombras/cantos.
- **Restrições:** `min/max size` do cliente em `win.constraints`.
- **Diálogos/modal:** `xdg_dialog`, `parent`, `modal`; centralizar sobre o pai por padrão.
- **Arrastar de maximizada:** padrão restaura mantendo a proporção do ponteiro (política substituível).
- **Tab drag (`xdg_toplevel_drag`)**, ícones (`xdg_toplevel_icon`/app_id→.desktop), `xdg_activation`, `xdg_foreign` (portais).
- **Cursor:** cliente via cursor-shape/`set_cursor`; áreas do shell via CSS `cursor` (o host o traduz).
Validação: M0-09 (matriz CSD/SSD com GTK4/libadwaita, GTK3, Qt6 e Chromium em `COMPAT.md`; decisão final em ADR-005). XWayland segue para M3-06. Correção descoberta no spike: o configure inicial deve ser enviado em `new_toplevel`, não no primeiro commit, senão o Qt nunca desenha.

## 5. Input 🔬
- **Teclado:** `useKeybind` registra no compositor (interceptado antes de qualquer cliente; suporta `Super` sozinho na soltura, faixas `1..9`, bloqueio quando travado). Foco de teclado: cliente da janela focada, ou o host quando um Overlay/Layer `keyboard="exclusive"|"on-demand"` pede.
- **Ponteiro:** o SDK reporta a lista ordenada de regiões de buraco visíveis (descontadas oclusões por regiões que capturam: `Layer`/`Overlay`/`Widget` medem só os descendentes interativos). Dentro de buraco ⇒ cliente; fora ⇒ host. `set_input_region` do plano atualizado atomicamente com o commit sempre que possível.
- **Grabs:** `startMove/startResize` ou pedidos do cliente ⇒ eventos `grab` (`start/move/end/cancel`) com ponteiro em coords do output.

## 6. Sincronia de geometria (ADR-003 🔬)
Moldura (DOM, 1–2 frames de latência) e superfície (compositor) devem mover juntas. **Transação:** JS envia `setGeometry(id, rect, serial)`; compositor guarda como pendente; JS aplica no DOM e, em `requestAnimationFrame`, envia `ack(serial)`; o compositor aplica no **próximo commit do plano do shell** após o ack. Custo típico: ~2 frames no arrasto, sem desalinhamento; a latência observada e seus limites estão no ADR-003. Otimização futura: *sprite proxy*. Aceite: M0-07.

## 7. IPC e estado (`fw-ipc`)
- Canal: socket Unix `SOCK_SEQPACKET` privado compositor↔host; host↔JS via `WebKitUserContentManager` e `evaluate_javascript`.
- Mensagens: `snapshot`, `patch` (por slice: windows, workspaces, outputs, tray, notifications, apps, session, audio, network…), `command` (com id/resultado), `event` (grab, keybind, window-menu, window-request, hotplug…), `holes`, `ack`.
- JSON inicialmente; tipos em Rust (`serde`) → **gerados para TS**. MessagePack só se medições pedirem.
- Store JS: imutável, assinatura por slice/selector (`useWindows(selector)`), compatível com `useSyncExternalStore`; comandos otimistas com rollback.
- Persistência: `$XDG_STATE_HOME/fast-wayland/<desktop-id>/state.json`, escrita atômica, broadcast.
- Permissões: allowlist por desktop (`defineDesktop({ permissions })`) para `launch`, `power`, `session`, `screenshot`…

## 8. Pacotes do SDK
`fast-wayland` (re-export de core+react) · `@fast-wayland/core` (store, IPC, layouts, snap, oclusão, tipos gerados; sem framework) · `@fast-wayland/react` · `@fast-wayland/vue` · `@fast-wayland/vanilla` (Custom Elements) · `fw-mock` (compositor falso p/ testes) · `create-fast-wayland` + CLI `fw` (`new`, `dev`, `run`, `build`, `doctor`, `install-session`). API completa: `docs/spec/SDK-API.md`.

## 9. Crates Rust
`fw-compositor` (Smithay; backends udev/DRM e winit; z-order, foco, grabs, efeitos) · `fw-protocols` (protocolos ausentes no Smithay) · `fw-ipc` · `fw-shell-host` (GTK4+WebKitGTK, `fw://`, CSP, reinício) · `fw-services` (apps, tray SNI, notificações, UPower, NetworkManager, PipeWire/Pulse, BlueZ, MPRIS, logind, PAM, portais, settings portal) · `fw-cli` · `fw-testclient` (clientes de conformidade).

## 10. Sessão e integração com apps GNOME/Qt/X11
- Sessão: `/usr/share/wayland-sessions/fast-wayland.desktop`, `fast-wayland-session.target` (systemd --user), `XDG_CURRENT_DESKTOP=fast-wayland`, `XDG_SESSION_TYPE=wayland`, `GDK_BACKEND=wayland,x11`, `QT_QPA_PLATFORM=wayland;xcb`, `dbus-update-activation-environment --systemd`.
- **Portais:** backend próprio (`fast-wayland.portal` + `fast-wayland-portals.conf`): Settings (`org.freedesktop.appearance`: `color-scheme`, `accent-color`), Screenshot, ScreenCast, Inhibit, Background; demais delegam ao portal GTK. `useSystemAppearance()` altera o esquema claro/escuro para GTK/libadwaita e Qt (+ gsettings/xsettings para X11).
- Serviços de sessão: keyring (secret-service), agente polkit, barramento de acessibilidade, XWayland (Smithay), clipboard/DnD ponte X11↔Wayland, IME.

## 11. Dev loop
`fw dev`: compositor via winit numa janela + host carregando o dev server (HMR). `fw run`: sessão real, bundle `fw://`. Em dev no hardware: sempre com watchdog e saída de emergência.

## 12. Orçamentos (medidos em M8)
Ocioso ~0% CPU (sem dano, sem repaint). Arrasto: ≤ 3 frames de latência. Host ≤ ~250 MB RSS/output (medir em M0). Recuperação de crash do host < 2 s.

## 13. Riscos
| ID | Risco | Mitigação |
|---|---|---|
| R1 | Dessincronia moldura×superfície | transação+ack (§6); M0-07 |
| R2 | Alpha/input-region no WebKitGTK/GTK4 | M0-05; plano A |
| R3 | Blur de fundo só existe no compositor | `<Backdrop>` + efeito Rust (M2-10) |
| R4 | Popups de clientes sobre o shell | plano de popups (§3) |
| R5 | Memória do WebKit por output | M0-10; avaliar alternativas |
| R6 | DRM/KMS no hardware real | M0-08 cedo; watchdog; SSH |
| R7 | Mudanças na API do Smithay | pin + tarefa de upgrade |
| R8 | Semântica CSD divergente entre toolkits | matriz COMPAT desde M0-09 |
| R9 | Protocolos staging mudam | verificar XML local; versionar suporte |

## 14. Glossário
**Plano do shell**: superfície única do host por output. **Buraco/hole**: região transparente onde o compositor mostra uma superfície. **Mirror hole**: cópia escalada de janela. **SSD/CSD**: decoração no servidor/cliente. **Grab**: operação interativa de mover/redimensionar. **Output**: monitor.
