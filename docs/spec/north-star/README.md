# north-star — o desktop-alvo escrito com fast-wayland

Um desktop **completo e funcional** em React: moldura de janelas (SSD **e** CSD), barra de tarefas, menu iniciar, workspaces, bandeja, notificações, configurações rápidas, calendário, widgets, bloqueio, visão de tarefas, snap, menu de janela e atalhos. É o **contrato de DX** do SDK: o código abaixo é como um dev (até júnior) escreve um desktop. `examples/win11` parte daqui.

## Regras para agentes
1. **O SDK se adapta ao exemplo, não o contrário.** Faltou API? Implemente no SDK (e documente em `../SDK-API.md`). Mudar o exemplo exige ADR.
2. Este diretório é typechecado contra o SDK (`pnpm -r typecheck`).
3. Nenhuma lógica de Wayland aqui. Só React, hooks e CSS comuns (DOM e CSS completos do WebKit).
4. Policy no JS, mecanismo no Rust: snap, layouts, painéis, atalhos e menus são código deste exemplo; mover/redimensionar/foco/geometria efetiva são do compositor.

## Mapa de arquivos → conceitos do SDK
| Arquivo | O que demonstra |
|---|---|
| `src/desktop.config.ts` | `defineDesktop`: política de decoração, pedidos, permissões |
| `src/main.tsx` | `Shell.mount` (1 página por output) |
| `src/state/DesktopContext.tsx` | **Context API**: painéis, layout, pinned, tema, menu de janela; `usePersistedState`, `useSystemAppearance`, `useWindowMenuRequests` |
| `src/Desktop.tsx` | a árvore **é** o desktop: `Outputs`, `Desktop`, `WindowLayer`, `Layer`, `Lock` |
| `src/windows/AppWindow.tsx` | decoração: SSD com `Window.Frame`/`TitleBar`/botões/`Backdrop`; **CSD** devolve só `Window.Surface`; diálogos; snap flyout |
| `src/shell/Snap.tsx` | `useWindowGrab`, `fast-wayland/snap`, preview, `Super+setas` |
| `src/shell/Taskbar.tsx` | `useWindows`, `useApp`, `Window.Preview`, `useWindowDrag`, bandeja, relógio |
| `src/shell/Workspaces.tsx` | `useWorkspaces`, `useWindowDrop`, `WindowLayer scale` (mirror) |
| `src/shell/Tray.tsx` | `useTray`, `getMenu` |
| `src/shell/StartMenu.tsx` | `useApps`, `useRecentApps`, `useSession`, `Overlay`, `Backdrop` |
| `src/shell/QuickSettings.tsx` | `useAudio`, `useBrightness`, `useNetwork`, `useBluetooth`, `useBattery`, `useMedia`, `useSystemAppearance` |
| `src/shell/Notifications.tsx` | `useNotifications`, toasts, calendário |
| `src/shell/Widgets.tsx` | `Desktop` wallpaper, `Widget`, painel de widgets, `usePersistedState` |
| `src/shell/Overlays.tsx` | `Lock`+`useSession`, visão de tarefas, menu de janela |
| `src/shell/Shortcuts.tsx` | `useKeybind` (inclui `Super` sozinho e faixa `1..9`) |
| `src/theme.css` | CSS completo (flex/grid/variáveis); blur real via `<Backdrop>` |

## Como CSD e SSD aparecem aqui
`AppWindow` lê `win.decorations`. `"client"` (apps GNOME/libadwaita, Chromium) → só `<Window.Surface/>`: o cliente desenha barra e botões; mover/redimensionar/menu chegam por `useWindowGrab` e `useWindowMenuRequests`, então **snap e menu funcionam igual**. `"server"` (apps Qt, X11 sem decoração) → moldura React.
