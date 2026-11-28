# SDK-API — superfície pública do fast-wayland

Contrato entre o SDK e os desktops. O exemplo `docs/spec/north-star/` usa **toda** esta API. Mudou algo aqui ⇒ ADR + atualizar o north-star. Importações: `import { … } from "fast-wayland"` (React); `fast-wayland/layouts`, `fast-wayland/snap`. Coordenadas são **lógicas, em pixels do output**.

## 1. Montagem e política
```ts
Shell.mount(app: ReactNode, options?: DesktopOptions): void   // monta 1 página por output
defineDesktop(o: DesktopOptions): DesktopOptions
interface DesktopOptions {
  id: string; name: string;
  decorations?(win: WindowState): "auto" | "server" | "client";   // preferência; honrada se o cliente suportar
  onWindowRequest?(win: WindowState, req: WindowRequest): "accept" | "deny";  // padrão: accept
  permissions?: { commands: ("launch"|"session"|"power"|"screenshot"|"input")[]; launchAllowlist?: string[] };
}
type WindowRequest =
  | { kind: "minimize" } | { kind: "maximize" | "unmaximize" }
  | { kind: "fullscreen" | "unfullscreen"; outputId?: string }
  | { kind: "move" | "resize"; edge?: Edge } | { kind: "activate" };
```
Sem página JS ativa, o compositor usa política padrão (aceita pedidos, respeita decoração do cliente, floating).

## 2. Tipos centrais
```ts
type Point = { x: number; y: number };  type Rect = Point & { width: number; height: number };
type Edge = "top"|"bottom"|"left"|"right"|"top-left"|"top-right"|"bottom-left"|"bottom-right";
type Insets = { top: number; right: number; bottom: number; left: number };

interface WindowState {
  id: string; appId: string; title: string; icon: string; pid: number;
  kind: "toplevel" | "dialog" | "x11"; parentId?: string; modal: boolean;
  workspaceId: string; outputId: string;
  geometry: Rect;               // área visível (sem sombras CSD)
  bufferInsets: Insets;         // sombras desenhadas pelo cliente (CSD)
  restoreGeometry: Rect | null; // geometria antes de maximizar/snap
  constraints: { minWidth: number; minHeight: number; maxWidth?: number; maxHeight?: number };
  focused: boolean; minimized: boolean; maximized: boolean; fullscreen: boolean;
  floating: boolean; urgent: boolean; alwaysOnTop: boolean;
  tiled: { left: boolean; right: boolean; top: boolean; bottom: boolean };
  decorations: "server" | "client" | "none";
  capabilities: { minimize: boolean; maximize: boolean; fullscreen: boolean; windowMenu: boolean };
  // comandos (assíncronos, otimistas)
  focus(): void; raise(): void; close(): void; minimize(): void; restore(): void;
  toggleMaximize(): void; toggleFullscreen(): void;
  moveToWorkspace(id: string): void; moveToOutput(id: string): void;
  setGeometry(r: Rect, o?: { tiled?: Partial<WindowState["tiled"]>; anchor?: Point }): void;
  setAlwaysOnTop(v: boolean): void;
  startMove(): void; startResize(edge: Edge): void; showMenu(at?: Point): void;
}
interface Workspace { id: string; index: number; name?: string; outputId: string; focus(): void; rename(n: string): void; remove(): void }
interface Output {
  id: string; name: string; make?: string; model?: string; x: number; y: number;
  width: number; height: number; scale: number; refreshRate: number; transform: number;
  primary: boolean; enabled: boolean; focused: boolean;
  setScale(s: number): void; setMode(w: number, h: number, hz?: number): void;
  setPosition(x: number, y: number): void; setPrimary(): void; setEnabled(v: boolean): void;
}
```

## 3. Componentes
| Componente | Função |
|---|---|
| `Outputs` | fornece o `Output` da página atual (`useOutput`); filhos renderizados uma vez por página |
| `Desktop` | plano do fundo. Props: `onDropFiles(files: string[])`, `onContextMenu(e)` |
| `WindowLayer` | `layout`, `decoration: Component`, `workspace?`, `filter?`. Com `scale ≠ 1` entra em **modo mirror**: janelas do workspace escaladas dentro da caixa pai, sem decoração, com `interactive={false}` |
| `Window.Frame` | moldura do servidor. Props: `className`, `radius`, `shadow: "none"|"sm"|"md"|"lg"|string`, `enter`/`exit: {scale?,opacity?,duration}`. **Aplica sozinho o recorte de oclusão** |
| `Window.Surface` | buraco onde o compositor encaixa o cliente |
| `Window.Preview` | buraco `mirror` ao vivo da janela (`window: id`), preenche a caixa em modo `contain` |
| `TitleBar` | inicia mover ao arrastar; duplo clique = `toggleMaximize`; clique direito = `showMenu`; props `onDoubleClick`, `onContextMenu` sobrescrevem |
| `WindowIcon`, `WindowTitle` | ícone e título da janela do contexto |
| `WindowButton` | `action: "minimize"|"maximize"|"restore"|"fullscreen"|"close"`; executa a ação por padrão |
| `ResizeHandles` | `thickness`; bordas/cantos que chamam `startResize` |
| `Layer` | região do plano do shell. `position: "bottom"|"top"|"left"|"right"|"fill"|"center"|"overlay"`, `exclusiveZone?: number`, `keyboard?: "none"|"on-demand"|"exclusive"`, `passthrough?: boolean`. Captura ponteiro só nas caixas dos descendentes interativos; filhos podem transbordar |
| `Overlay` | camada modal cobrindo o output: captura ponteiro, `Esc`/clique fora ⇒ `onDismiss`, teclado exclusivo enquanto montado. Props: `onDismiss`, `dim?: boolean` |
| `Lock` | filhos renderizados **no plano de lock** (ext-session-lock) só enquanto a sessão está travada |
| `Widget` | elemento posicionável/arrastável: `position`, `onMove` |
| `Backdrop` | blur real do fundo (inclui janelas de clientes): `blur`, `tint`, `radius`, `className`; renderiza um `div` |
| `Icon` | ícone do tema freedesktop: `name`, `size` |
| `Glyph` | glifos simbólicos embutidos (Fluent UI System Icons, MIT): `name`, `size` |

Dados de layout: `Layout = (ctx: { windows: WindowState[]; area: Rect; output: Output }) => Record<string, Rect>`. `fast-wayland/layouts`: `floating()`, `tiling({ gaps })`, `bsp({ gaps, ratio })`, `defineLayout(fn)`.

## 4. Hooks — janelas, workspaces, outputs
`useWindows(selector?)` · `useWindow()` (dentro de `decoration`) · `useActiveWindow()` · `useWorkspaces()` (do output atual) · `useActiveWorkspace()` · `useOutputs()` · `useOutput()` · `useWorkArea(): Rect` (output menos `exclusiveZone`s) ·
`useWindowGrab({ onStart?, onMove?, onEnd? })` — evento `{ window, kind: "move"|"resize", edge?, pointer: Point, outputId, cancelled? }` (inclui janelas CSD) ·
`useWindowMenuRequests((window, at: Point) => void)` — `show_window_menu` do cliente ou `win.showMenu()` ·
`useWindowDrag(win)` → props DOM (`draggable`, `onDragStart`) · `useWindowDrop(fn)` → props DOM (`onDragOver`, `onDrop`) para soltar janelas em alvos (workspaces, etc.).
`useShell()`: `launch(appIdOrCommand: string)`, `exec(argv: string[])`, `activeWindow`, `focusNext()`, `focusPrev()`, `workspaces: { all, add(), nth(n), next(), prev() }`.

## 5. Hooks — estado, entrada, serviços
- Estado: `usePersistedState(key, initial)` (disco + todas as páginas) · `useSharedState(key, initial)` (memória + todas as páginas) · `useState` do React é **por output**.
- `useKeybind(combo, handler, opts?)` — `"Super+Shift+Left"`, `"Super+1..9"` (handler recebe `n`), `"Super"` sozinho dispara na soltura; opts `{ whenLocked?: boolean; repeat?: boolean }`. Registrado no compositor; entregue à página do output focado.
- `useClock(ms)` · `useIdle(seconds)` · `useKeyboardLayout()` `{ layouts, current, set(i), next() }`.
- `useSystemAppearance()` `{ colorScheme: "light"|"dark", setColorScheme, accent, setAccent, cursorTheme, cursorSize, fontName }` — propaga a GTK/libadwaita, Qt e X11.
- `useApps({ query?, limit?, category? })` · `useApp(id)` · `useRecentApps(n)` — `App { id, name, genericName?, icon, comment?, categories, actions[], launch() }`.
- `useTray()` — `TrayItem { id, title, icon, status, activate(at?), secondaryActivate(at?), getMenu(): Promise<MenuNode[]> }`, `MenuNode { id, label, icon?, enabled, checked?, separator?, children?, activate() }`.
- `useNotifications()` — `{ all, popups, unread, dismiss(id), clear(), doNotDisturb, setDoNotDisturb(v) }`; `Notification { id, appName, appIcon, summary, body, image?, urgency, timestamp, actions: {key,label,invoke()}[], invokeDefault() }`.
- `useSession()` — `{ locked, lock(), unlock(password): Promise<boolean>, user: {name, fullName, avatar?}, logout(), suspend(), reboot(), powerOff() }`.
- `useAudio()` `{ volume, muted, setVolume, setMuted, outputs, inputs, setDefaultOutput }` · `useBrightness()` `{ value, setValue, available }` · `useNetwork()` `{ wifi: { enabled, connected, ssid?, strength?, networks, setEnabled, connect }, ethernet: { connected } }` · `useBluetooth()` `{ enabled, setEnabled, devices }` · `useBattery()` `{ present, percent, charging, timeToEmpty?, profile, setProfile }` · `useMedia()` `{ player?, title?, artist?, art?, playing, play/pause/next/previous }` · `useClipboard()` `{ history, copy(text), clear() }` · `useScreenshot()` `{ capture({ target: "region"|"window"|"output", copyToClipboard? }): Promise<string> }`.

## 6. `fast-wayland/snap`
```ts
interface SnapZone { id: string; frac: Rect /* 0..1 */; tiled: WindowState["tiled"] }
interface SnapLayout { id: string; zones: SnapZone[] }
snapLayouts: SnapLayout[]          // halves, main-left, main-right, thirds, half-and-stack, quarters
zoneById(id: string): SnapZone     // "halves/left", "quarters/top-right", …
resolveZone(z: SnapZone, area: Rect, gap?: number): Rect
type SnapTarget = { kind: "zone"; zone: SnapZone } | { kind: "maximize" } | null
zoneAt(pointer: Point, area: Rect, o?: { edge?: number; corner?: number }): SnapTarget
```
Aplicar: `win.setGeometry(resolveZone(z, area), { tiled: z.tiled })`.

## 7. Eventos de grab e política padrão
Ao iniciar mover uma janela maximizada/snapped, o compositor a restaura mantendo a proporção do ponteiro (substituível chamando `setGeometry(..., { anchor })` em `onStart`). Em `onEnd`, o desktop decide snap. Tudo é entregue igualmente para janelas SSD e CSD.

## 8. Garantias para quem escreve desktops
Páginas travadas/quebradas nunca bloqueiam o compositor; comandos negados retornam erro tipado; todos os tipos acima são gerados a partir do Rust (`packages/core/src/generated`); `fw-mock` implementa esta API completa para testes sem Wayland.
