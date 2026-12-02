# COMPAT — matriz de compatibilidade de apps

Todo marco que mexe em janelas/input roda a matriz relevante. Marque: `✓` ok · `✗ #tarefa` falha · `–` não testado · `n/a`.

## Comportamentos (colunas)
Abrir/fechar · Mover pela barra (CSD/SSD) · Redimensionar (bordas/cantos) · Maximizar/Restaurar (botão + duplo clique) · Minimizar · Fullscreen (F11) · Menu de janela · Diálogo modal · Menus/popups/tooltips · Clipboard · DnD (arquivos/texto) · Arrastar aba para fora · HiDPI 1.25/1.5/2 · IME · Esquema escuro · Snap (layouts/assist) · Notificações · Tray · File chooser (portal) · Compartilhar tela · Layout de teclado · Áudio

## Apps de referência
| Classe | App (pacote Debian) | Decoração esperada | Status |
|---|---|---|---|
| GNOME/GTK4+libadwaita | gnome-text-editor, nautilus, gnome-calculator, gnome-control-center, gnome-system-monitor, loupe | CSD | M0-04: gnome-text-editor abrir/foco ✓; M0-09: gnome-text-editor CSD, `set_window_geometry(61,55,1280,800)` ✓, estados no configure ✓, negociação só via KDE manager (sem objeto xdg-decoration); move/menu não observados por sobreposição de janelas –; M1-07: `move` do headerbar com serial válido ⇒ grab `start`/`move`/`end` e evento entregue ao shell ✓ (`target/m1-07/real1/`); menu neste app –. **Nautilus:** janela mapeia em compositor com xdg-shell; ativação single-instance via D-Bus pode encaminhar para a sessão GNOME; requer gvfs/portais para funções completas (diagnóstico abaixo) –; demais apps – |
| GTK3 | mousepad, evince/papers, gimp, inkscape | CSD/SSD | M0-09: evince CSD, `org_kde_kwin_server_decoration` com `request_mode(Client)` ✓, `set_window_geometry(26,23,600,600)` ✓, `move` e `show_window_menu` com serial/grab válidos ✓; quando forçamos `ServerSide`, GTK3 repete `request_mode` em loop (ver ADR-005) ✗ M0-09 (loop); mousepad/gimp/inkscape não instalados – |
| Qt6/Qt5 | kate, dolphin, vlc, qterminal, okular | SSD (xdg-decoration/KDE) ou CSD fallback | M0-04: kate abrir/foco ✓; M0-09: kate anuncia `zxdg_toplevel_decoration_v1` ✓ e recebe `ServerSide` ✓, configure inicial enviado pelo compositor ✓; `WAYLAND_DEBUG` do kate ficou vazio, então geometria/insets e eventos de configure não foram medidos no cliente –; M1-07 (com `decorations:"client"`): `resize` na borda gera grab `start`/`move`/`end` e evento no shell ✓ (`target/m1-07/real2/`); demais apps – |
| Navegadores | firefox-esr, chromium/google-chrome | CSD (com opção SSD) | M0-09: google-chrome `zxdg_decoration_manager_v1` ✓, `request_mode(ClientSide)` ✓, `set_window_geometry(12,10,1026,755)` ✓, 9 eventos de configure ✓; move/menu não disparados na janela do navegador –; firefox-esr – |
| Office | libreoffice (gtk3 / qt6 / kf6) | SSD/CSD | – |
| Terminais/X11 | xterm, xeyes, xclock | X11 | – |
| Mídia/jogos | mpv, glxgears, vkcube (XWayland e nativo), Steam (XWayland) | n/a / fullscreen | – |
| Sandbox | apps Flatpak (security-context) | conforme app | – |

## Matriz CSD/SSD medida no spike M0-09
Evidência: `target/m0-09/final2/` (`matrix.md`, `result.txt`, logs `compositor-plain.log`, `gnome-text-editor.log`, `evince.log`, `kate.log`, `google-chrome.log`). Comando: `FW_SUITE_LOG_DIR=target/m0-09/final2 tests/hardware/m0-09-csd-ssd.sh`. O compositor roda aninhado (winit) com instrumentação opt-in `FW_CSD_SPIKE=1`; **não** é implementação de produção de decoração (M1-06/M1-07).

| App | Negociação observada | Modo pedido pelo cliente | `set_window_geometry(x,y,w,h)` | Estados no configure | Pedidos recebidos pelo compositor | Erros de protocolo |
|---|---|---|---|---|---|---|
| GTK4 · gnome-text-editor | bind de `org_kde_kwin_server_decoration_manager`, sem objeto de decoração | — | `61, 55, 1280, 800` | `maximized` | — | 0 |
| GTK3 · evince | cria `org_kde_kwin_server_decoration` | `Client` (repetido quando respondemos `Server`) | `26, 23, 600, 600` | `tiled_left`, `none` | `move` e `show_window_menu` (serial com grab e foco válidos) | 0 |
| Qt6 · kate | cria `zxdg_toplevel_decoration_v1` | — (recebe `ServerSide`) | – (log do cliente vazio) | `maximized`, `tiled_left` enviados pelo compositor | — | 0 |
| Chromium · google-chrome | cria `zxdg_toplevel_decoration_v1` | `ClientSide` | `12, 10, 1026, 755` | `maximized`, `tiled_left`, `none` | — | 0 |

Marcadores agregados: `apps=4`, `decoration_xdg=2`, `decoration_kde=3`, `geometry=3`, `states=maximized,none,tiled_left`, `configure_events=16`, `requests=menu,move`, `protocol_errors=0`.

### VS Code — alvo-âncora (M0-09, diagnóstico não bloqueante)
Evidência: `target/m0-09/vscode-ozone/` (primeira execução) e `target/m0-09/vscode-ozone-interact/` (estados + ponteiro); baseline X11 em `target/m0-09/vscode-x11-baseline/`.

| Execução | Resultado | Interpretação |
|---|---|---|
| Nativa Ozone/Wayland (`code --enable-features=UseOzonePlatform --ozone-platform=wayland --no-sandbox --disable-gpu-sandbox`) | `toplevel mapeado` com `app_id="com.microsoft.VSCode"`; `configure inicial` enviado; foco de teclado no cliente; `zxdg_toplevel_decoration_v1` criado com `request_mode(ClientSide)`; nenhum erro de protocolo Wayland | **Milestone:** Electron desenhou janela no compositor Wayland nativo, não em XWayland. A janela recebeu `Maximized`, `TiledLeft` e `None` via configure; injeção de ponteiro com botão esquerdo/direito chegou ao cliente (`app_id="com.microsoft.VSCode"`) |
| X11/Ozone (`--ozone-platform=x11`, `DISPLAY` removido) | nenhum toplevel mapeado; sem log útil do cliente | Baseline **não executável**: o compositor ainda não tem XWayland (M3-06). Com `DISPLAY=:0` o teste mediria o X do host, não o compositor — por isso não foi usado |

**Backlog identificado (não é falha do spike):** o compositor ainda não implementa `zwp-primary-selection-v1`, data-control, `wp-cursor-shape-v1`, `xdg-activation-v1` e `text-input-v3` (ver PROTOCOLS.md, ondas M1/M3). `xdg-decoration` já foi negociado no teste; decoração, clipboard primário, DnD de arquivos externos e IME/acentuação dependem dos protocolos faltantes e viram trabalho de M1/M2/M3. `WAYLAND_DEBUG=1` do Electron não apareceu no arquivo capturado (o `code` CLI delega ao processo filho), então a lista de globals bindados pelo VS Code não pôde ser lida diretamente; o que afirma acima vem do log do compositor.

### Diagnóstico do Nautilus (M0-09)
Evidência: `target/m0-09/nautilus-diagnostic/` (`nautilus.log`, `compositor-plain.log`). Comando: compositor aninhado com `WAYLAND_DEBUG=1 GDK_BACKEND=wayland dbus-run-session -- nautilus --new-window`.

- O Nautilus **binda** `wl_compositor`, `wl_subcompositor`, `xdg_wm_base` v6, `wl_shm`, `wl_data_device_manager`, `wl_seat`, `wl_output` e `zxdg_output_manager_v1` — não há protocolo Wayland exclusivo do GNOME. Não apareceu nenhum `wl_display.error`.
- **Não mapeou toplevel** nessa execução isolada. O log explica por serviços, não por protocolo: `Failed to initialize display server connection: ... org.gnome.Mutter.ServiceChannel sem um dono`, `fusermount3: failed to access mountpoint /run/user/1000/gvfs: Permission denied` e `xdg-desktop-portal-WARNING ... ServiceUnknown`.
- Com o barramento da sessão GNOME, uma `GApplication` single-instance encaminha a ativação para a instância já registrada e a janela aparece no GNOME, não no compositor — como observado na M0-04 com portais. Isso é D-Bus, não Wayland. Para testar de verdade é preciso isolar o barramento **e** prover gvfs/portais (fora do escopo do spike).
- Conclusão: Nautilus é alvo de compatibilidade com caveats e **não bloqueia** o aceite da M0-09; gtk_shell/xdg_foreign não são requisito para abrir a janela.

**Limitações do spike:** cada janela é mapeada no mesmo output e se sobrepõe; a injeção de ponteiro atingiu a janela no topo (evince/Chrome), então move/menu só foram comprovados nela — ausência nos demais não significa falha do toolkit. O `WAYLAND_DEBUG` do kate não produziu saída, então atributos lidos somente do cliente (geometria, arrays de estados) ficaram sem evidência para Qt. Os valores de geometria são os argumentos brutos de `set_window_geometry` (origem da geometria dentro do buffer); insets exatos por toolkit exigem correlação com o tamanho do buffer e ficam para M1-07. Nenhum teste de XWayland, HiDPI, DnD, IME ou snap foi feito aqui.

## Gate G1 (M1-11) — matriz nível 1 aninhada
Evidência: `target/m1-11/g1-nested-driverfix4/result.txt` (harness `tests/hardware/m1-11-g1.sh`, winit, apps reais). Cada classe roda em sessão própria; resultado honesto por operação (`ok`/`fail`/`kill_fallback`).

| Classe | Abrir | Mover | Redimensionar | Fechar |
|---|---|---|---|---|
| GTK4 · gnome-text-editor (CSD) | ok | ok | ok | ok |
| GTK3 · evince (CSD) | ok | ok | ok | ok |
| Qt6 · kate (SSD) | ok | ok | ok | ok |
| Chrome (CSD) | ok | ok | ok | ok |

Aceite visual do encolhimento SSD (2026-12-01, sessão `target/m1-11/interactive-resize/`, kate + foot): sem rastro, flicker ou borrado; o compositor captura a página sem a moldura e usa como fundo limpo nas faixas expostas. Aceite visual do nível 1 CSD (2026-12-01, sessão `target/m1-11/interactive-csd/`, evince + Chrome): **move, resize e fechar perfeitos**. Os `resize=fail` anteriores do harness eram falsos negativos de preparação da janela (alça fora do output, serial de geometria duplicado); corrigido o harness, a matriz automática também ficou verde nas 4 classes (`target/m1-11/g1-nested-harnessfix/result.txt`: `matriz_nested=ok`, `fail=0`). A evidência do gate em hardware real está na seção abaixo.

## Gate G1 (M1-11) — hardware real (DRM/TTY)
**Evidência de fechamento:** `target/m1-11/g1-tty/20261201T232320Z-207505/` (20:23–20:26 local, `result.txt` com `fail=0`). Duas execuções anteriores do mesmo runner servem de histórico: `20261201T173100Z-34247` (incompleta — o `pgrep -f` do runner não achava host vivo e o atalho de emergência encerrou a sessão antes da matriz) e `20261201T230733Z-197732` (confirmou a correção dos destinos IPC mortos, mas o cabo não foi mexido: `hotplug=not_tested`). Comando na TTY física: `FW_G1_WATCHDOG_SECONDS=900 FW_G1_TTY_FULL=1 tests/hardware/m1-11-g1-tty.sh 2`, com o hotplug do cabo executado pelo usuário. Input dirigido pelo socket de controle sobre o seat físico (libinput), estado lido pelo IPC de geometria.

| Classe | Abrir | Mover | Redimensionar | Fechar |
|---|---|---|---|---|
| GTK4 · gnome-text-editor (CSD) | ok | ok | ok | ok |
| Qt6 · kate (SSD) | ok | ok | ok | ok |
| GTK3 · evince (CSD) | ok | ok | ok | ok |
| Chrome (CSD) | ok | ok | ok | ok |

`matrix.txt` da execução de fechamento, `kill_fallback=0` (nenhuma classe precisou de `SIGTERM`) e stderr dos drivers vazio nas 4 classes. Grabs registrados pelo compositor durante a matriz (não por log de shell): 27 linhas de `kind=Move`/`kind=Resize edge=BottomRight` com `org.gnome.TextEditor`, `org.gnome.Evince` e `google-chrome` — o handshake do fundo limpo (`Snapshot`→`Resume`) rodou no DRM.

Hardware comprovado nesta execução:
- `outputs_reais=ok` — 2 outputs com nome de conector real: DP-3 em `(0,0)` e HDMI-A-1 em `(1920,0)`, 1920×1080 cada.
- `hotplug=ok` — cabo do conector HDMI-A-1 removido às 23:23:32Z (`fw_compositor::drm: output removido no hotplug reason=udev alterou`) → host daquele output encerrado → readicionado às 23:23:47Z → host recriado, com as janelas dos clientes abertas. Pendeência da M1-09 encerrada aqui.
- `scanouts=2` + `host_por_output=ok` — 2 CRTCs apresentando simultaneamente (Handles 72 e 91) e exatamente 1 `fw-shell-host` por output (`hosts_vivos=2`).
- `host_crash_restart=ok` — `kill -KILL` num host: supervisor reiniciou em `host_restart_ms=460` (< 2 s) e `clientes_preservados=ok` (4 janelas no snapshot pré e pós-crash). Na saída, `CRTC/framebuffer anterior restaurado` nos dois CRTCs e `estado KMS anterior restaurado explicitamente via CRTC/framebuffer`; nenhum `atalho de emergência` foi necessário — o VT voltou sozinho.
- `captura_drm=ok` — 213 PPMs de readback de quadros composicionados (subdiretórios por output), dos quais **`capturas_durante_matriz=102` durante os arrastos**; 9 quadros caem na janela do resize do Chrome (23:26:05–23:26:11Z). Janela de captura do runner: `every=150, max=260`.
- `ipc_limpo=ok` — 199 conexões de IPC de geometria aceitas, 197 removidas, `ipc_pendentes=2` (exatamente os 2 hosts vivos) e 23 avisos de entrega transitórios, contra os 38.987 da execução vazada.

Pendências registradas no fechamento do gate:
- **Menu de janela em GTK4/Chrome**: `–` não testado (o menu é do cliente; a matriz do gate é nível 1 — abrir/mover/redimensionar/fechar).
- **Snap em CSD** e **bitmap pós-resize de cliente real**: continuam `–` (M2-01/M2-14).
- **Churn do IPC de geometria**: o shell abre e fecha conexões curtas a cada rodada de comandos (199 em ~3 min, cada uma removida corretamente). Não é vazamento, mas é trabalho candidato a otimizar (conexão longa por host) — registrado no JOURNAL, sem tarefa própria no ROADMAP por não afetar capacidade.

### Reabertura do gate (2026-12-01) — dois defeitos visíveis na sessão DRM
O aceite do usuário confirmou os pontos da tabela acima **quanto a protocolo**, e apontou dois defeitos visíveis na mesma sessão. A tabela acima continua válida para abrir/fechar e para o ciclo de grab; as células "Mover"/"Redimensionar" de Qt6 (SSD) descrevem o protocolo, não a aparência durante o arrasto.

| Defeito | Causa confirmada | Correção | Evidência automática |
|---|---|---|---|
| Ponteiro invisível na sessão DRM | Nenhum elemento de cursor existia: `SeatHandler::cursor_image` só logava o nome, e Smithay 0.7 não traz `DrawCursorElement`. No winit o cursor é do hospedeiro, então a lacuna nunca apareceu aninhada. | `fw-compositor/src/cursor.rs` (tema XCursor por `XCURSOR_THEME`/`XCURSOR_SIZE` com fallbacks do freedesktop) + `scene::pointer_cursor_element`, desenhando a superfície do cliente com hotspot ou o ícone do tema, no índice 0 da lista front-to-back. DRM sempre; winit opt-in por `FW_COMPOSITOR_DRAW_CURSOR`. | `tests/hardware/m1-11-cursor-nested.sh` → `target/m1-11/cursor-nested/`: `cursor_640_300=ok bright=46`, `cursor_900_620=ok bright=46`, `cursor_theme_load=ok`. Em `target/m1-11/cursor-over-page/`, com o win11 pintado (papel de parede azul ao lado), o sprite aparece nas 3 posições injetadas — composto por cima da página do shell. Unitários de `cursor::tests` (tema Adwaita real, cache, sizes, animação). |
| Decoração SSD apagada durante move/resize (fundo verde no lugar) | `capture_grab_shell` não filtrava pelo output da janela: o primeiro output a compor consumia a pendência do outro, copiava a própria página, a origem do recorte saía `0×0` e nada era desenhado durante o arrasto. Log da execução de fechamento: kate (SSD, DP-3) com `moldura copiada` e sem `fundo limpo do resize capturado`/resume; classes CSD com tudo. | Pendência virou `(window, from_grab, output)` nos 4 sítios, com `output_of_window_id` e `grab_pending_for`. Cor de limpeza do DRM deixa de ser o verde de instrumentação da M1-08 (escuro neutro; `FW_DRM_CLEAR_COLOR`) e o ensaio M1-08 pede o verde explicitamente. | `scene::tests::pendencia_de_copia_serve_o_output_da_janela`; regressões `m1-07-csd.sh` (`grab_move=ok`, `grab_resize=ok`, `window_menu=ok`) e `m1-06-decorations.sh`. |

O ensaio de TTY passou a checar o ponteiro: `m1_11_tty.py markers` reporta `cursor_loads`/`cursor_missing` e o runner marca `cursor=ok|partial|fail` somando ao resultado. **Gate reensaiado e fechado em 2026-12-01** (`target/m1-11/g1-tty/20261202T014924Z-327812/`): `cursor=ok` (`cursor_loads=10`, `cursor_missing=0` — o usuário confirmou a mudança de forma sobre editor de texto e durante o resize), matriz nível 1 verde nas 4 classes, `ssd-qt` com `moldura copiada` **e** `fundo limpo do resize capturado` durante o arrasto, 2 CRTCs com 1 host por output, restart do host em 376 ms com 4 janelas preservadas, 236 PPMs (`capturas_durante_matriz=103`), `ipc_limpo=ok`. `fail=1` nessa execução vem de `hotplug=not_tested` (o cabo não foi mexido na rodada); o hotplug físico com janelas abertas está verde em `20261202T014653Z-324441` (`hotplug=ok`) e na execução original (`20261201T232320Z-207505`), e nada da correção toca hotplug/udev.

Achados de log dessa rodada, registrados sem bloquear o gate: (1) 27 `GL_INVALID_VALUE ... Size and/or offset out of range` concentrados num único arrasto de resize SSD (kate), zero nos outros arrastos da execução e nas execuções anteriores — sem sintoma visual, investigado em **M1-15**; (2) na execução das 01:46 (`20261202T014653Z-324441`) o `org.gnome.TextEditor` desapareceu durante o `move` injetado, derrubando os passos seguintes de `csd-gtk4` e `csd-gtk3` — a execução seguinte, com o mesmo binário, tem as 4 classes verdes com o mesmo app sobrevivendo ao ciclo completo.

## Casos de borda obrigatórios
## Backend DRM/KMS (M1-09)
Evidência real: `target/m0-08-tty/20261129T184519Z-402789/m0-08-drm-tty/result.txt` com `drm_tty=ok`, três sessões consecutivas (`emergency_shortcut=ok`, `ssh_remote_stop=ok_sem_watchdog`, `watchdog=disparo_e_restauração_comprovados`), `ssh_scanout_events=2` (HDMI-A-1 e DP-3 apresentando simultaneamente), `session_stability=ok` e `vt_restore=ok origin=final`. Backend libseat logind; sem `EACCES` de modeset e sem Drop atômico inesperado no teardown.

Pendência de hardware **encerrada na M1-11**: hotplug físico (desconectar/reconectar cabo de monitor durante uma sessão DRM com janelas abertas) executado em `target/m1-11/g1-tty/20261201T232320Z-207505/` — `fw_compositor::drm: output removido no hotplug` → host do output encerrado → `output adicionado no hotplug` → host recriado, com 2 CRTCs continuando a apresentar (`scanouts=2`).

## Corretude CSD em produção (M1-07)
Evidência: `target/m1-07/csd8/result.txt` (teste `tests/hardware/m1-07-csd.sh`, cliente `fw-testclient --csd` com window geometry deslocada) e `target/m1-07/real1/`, `target/m1-07/real2/` (apps reais). `csd_geometry=ok`, `csd_insets=20/15/20/15`, `grab_move=ok`, `grab_resize=ok`, `window_menu=ok`, `state_requests=ok`, `events_in_shell=ok`. Em gnome-text-editor (GTK4/libadwaita) o `move` do headerbar gerou `grab` start/move/end entregues ao shell; no kate com `decorations:"client"` o `resize` na borda gerou o mesmo ciclo. O cliente sintético cobriu ainda `show_window_menu` e os cinco pedidos de estado (maximize/unmaximize/fullscreen/unfullscreen/minimize), todos recebidos como `window-request` pelo host. O compositor responde ao `minimize` com configure (xdg-shell não tem estado minimizado), marca o sinal no snapshot e ignora janelas minimizadas no hit-test; não desmapea a janela (política visual fica para M2). `win.geometry` é a window geometry (sem sombra) e `win.bufferInsets` vem da diferença até o bbox do buffer.

Pendências medidas/abertas: o cliente sintético não realoca o buffer após o configure de resize, então a evidência de tamanho é o configure enviado (`width=360 height=260`), não um novo bitmap; o deny assíncrono de `onWindowRequest` ainda não tem ack para o compositor; a matriz nível 1 em hardware real foi executada no Gate G1 (seção "Gate G1 — hardware real"). Continuam `–`: menu de janela em GTK4/Chrome, snap em CSD e o bitmap pós-resize de um cliente real.

CSD com sombras grandes sobrepondo janela SSD · maximizar CSD (sombras somem via `tiled`/`maximized`) · snap em CSD · modal sobre pai maximizado · popup que ultrapassa o output · janela com `min/max size` fixos · mover janela maximizada · fullscreen com scanout direto · múltiplos monitores com escalas diferentes · hotplug com janelas abertas · crash do shell-host com janelas abertas.
