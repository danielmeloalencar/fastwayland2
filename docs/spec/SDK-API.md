# SDK-API — superfície pública do fast-wayland

Contrato entre o SDK e os desktops. O exemplo `docs/spec/north-star/` usa **toda** esta API. Mudou algo aqui ⇒ ADR + atualizar o north-star. Importações: `import { … } from "fast-wayland"` (React); `fast-wayland/layouts`, `fast-wayland/snap`. Coordenadas são **lógicas, em pixels do output**.

## 1. Montagem e política
```ts
Shell.mount(app: ReactNode, options?: DesktopOptions): void   // monta 1 página por output; cria `#fw-root` no documento e renderiza com ReactDOM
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
  // comandos (assíncronos, otimistas). No runtime fw://, todos são enviados
  // ao compositor como `ShellMessage::Command`; `onCommand` continua vendo
  // o mesmo comando para testes/política.
  focus(): void; raise(): void; close(): void; minimize(): void; restore(): void;
  toggleMaximize(): void; toggleFullscreen(): void;
  moveToWorkspace(id: string): void; moveToOutput(id: string): void;
  setGeometry(r: Rect, o?: { tiled?: Partial<WindowState["tiled"]>; anchor?: Point }): void;
  setAlwaysOnTop(v: boolean): void;
  startMove(): void; startResize(edge: Edge): void; showMenu(at?: Point): void;
}
interface Workspace { id: string; index: number; name?: string; outputId: string; active?: boolean; focus(): void; rename(n: string): void; remove(): void }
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
| `WindowLayer` | `layout?`, `decoration?: Component`, `workspace?`, `filter?`. Com `scale ≠ 1` entra em **modo mirror**: janelas do workspace escaladas dentro da caixa pai, sem decoração, com `interactive={false}`; nesse modo `layout` e `decoration` podem ser omitidos |
| `Window.Frame` | moldura do servidor. Props: `className`, `radius`, `shadow: "none"|"sm"|"md"|"lg"|string`, `enter`/`exit: {scale?,opacity?,duration}`. Publica uma região associada ao cliente; a oclusão é resolvida pela z-order do compositor (ADR-007) |
| `Window.Surface` | área transparente associada ao cliente; o compositor posiciona a surface nessa geometria |
| `Window.Preview` | buraco `mirror` ao vivo da janela (`window: id`), preenche a caixa em modo `contain`; aceita `className`, `style` e demais props de `HTMLAttributes<HTMLDivElement>`. A cor/opacidade do cartão é pintada pelo compositor abaixo do espelho, cobrindo as sobras do `contain` |
| `TitleBar` | inicia mover ao arrastar; duplo clique = `toggleMaximize`; clique direito = `showMenu`; props `onDoubleClick`, `onContextMenu` sobrescrevem |
| `WindowIcon`, `WindowTitle` | ícone e título da janela do contexto |
| `WindowButton` | `action: "minimize"|"maximize"|"restore"|"fullscreen"|"close"`; executa a ação por padrão, desenha um glifo quando `children` é omitido e não repassa o `pointerdown` para o `TitleBar` (evita arrasto ao clicar) |
| `ResizeHandles` | `thickness` (padrão 6); bordas/cantos que chamam `startResize`. Cada alça publica região de moldura `hit_only` (`resize:<janela>:<borda>`): o hit-test do compositor dá precedência a ela sobre o buraco da superfície, e a alça não é pintada |
| `Layer` | região overlay do shell, acima das janelas. `position: "bottom"|"top"|"left"|"right"|"fill"|"center"|"overlay"`, `exclusiveZone?: number`, `keyboard?: "none"|"on-demand"|"exclusive"`, `passthrough?: boolean`. Captura ponteiro só nas caixas dos descendentes interativos; filhos podem transbordar |
| `Overlay` | camada modal cobrindo o output: captura ponteiro, `Esc`/clique fora ⇒ `onDismiss`, teclado exclusivo enquanto montado. Props: `onDismiss`, `dim?: boolean` |
| `Lock` | filhos renderizados **no plano de lock** (ext-session-lock) só enquanto a sessão está travada |
| `Widget` | elemento posicionável/arrastável: `position`, `onMove` |
| `Backdrop` | blur real do fundo (inclui janelas de clientes): `blur`, `tint`, `radius`, `className`; renderiza um `div` |
| `Icon` | ícone do tema freedesktop: `name`, `size` |
| `Glyph` | glifos simbólicos embutidos (Fluent UI System Icons, MIT): `name`, `size` |

Dados de layout: `Layout = (ctx: { windows: WindowState[]; area: Rect; output: Output }) => Record<string, Rect>`. `fast-wayland/layouts`: `floating()`, `tiling({ gaps: number })`, `bsp({ gaps: number, ratio?: number })`, `defineLayout(fn: Layout): Layout`.

### 3.1 Contrato TypeScript dos componentes e utilitários
`Window` é um valor composto importável de `fast-wayland`, com `Frame`, `Surface` e `Preview`. Componentes com conteúdo aceitam `children?: ReactNode`; os componentes baseados em DOM aceitam as props HTML correspondentes, inclusive `className`. As props específicas são:

```ts
interface WindowLayerProps {
  layout?: Layout; decoration?: ComponentType; workspace?: string;
  filter?: (window: WindowState) => boolean;
  scale?: number; interactive?: boolean;
}
interface WindowAnimation { scale?: number; opacity?: number; duration?: number }
interface WindowFrameProps extends HTMLAttributes<HTMLDivElement> {
  radius?: number; shadow?: "none" | "sm" | "md" | "lg" | string;
  enter?: WindowAnimation; exit?: WindowAnimation;
}
interface WindowPreviewProps extends HTMLAttributes<HTMLDivElement> { window: string }
interface WindowButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  action: "minimize" | "maximize" | "restore" | "fullscreen" | "close";
}
interface DesktopProps extends HTMLAttributes<HTMLDivElement> {
  onDropFiles?(files: string[]): void;
}
interface LayerProps extends HTMLAttributes<HTMLDivElement> {
  position: "bottom" | "top" | "left" | "right" | "fill" | "center" | "overlay";
  exclusiveZone?: number; keyboard?: "none" | "on-demand" | "exclusive";
  passthrough?: boolean;
}
interface OverlayProps { children?: ReactNode; onDismiss(): void; dim?: boolean }
interface WidgetProps { children?: ReactNode; position: Point; onMove(position: Point): void }
interface BackdropProps extends HTMLAttributes<HTMLDivElement> {
  blur?: number; tint?: string; radius?: number;
}
```

`TitleBar` usa `HTMLAttributes<HTMLDivElement>`; `WindowTitle` usa `HTMLAttributes<HTMLSpanElement>`; `WindowIcon`, `Icon` e `Glyph` usam props de `HTMLElement`. `WindowIcon.size?`, `Icon.size`, `Glyph.size` e `ResizeHandles.thickness?` são números. `Icon` e `Glyph` exigem `name: string`; `Window.Surface` aceita `HTMLAttributes<HTMLDivElement>`. `Outputs` e `Lock` aceitam `children?: ReactNode`.

```ts
function cx(...values: Array<string | false | null | undefined>): string;
```

### 3.2 Utilitários de baixo nível — regiões e hit-test

Estes utilitários puros, disponíveis em `@fast-wayland/core` e reexportados por `fw-mock`, servem previews, mirrors e casos especiais de recorte/hit-test. Eles não mudam as props dos componentes nem exigem uso direto pelos desktops. **Desde a ADR-007 não são mais o mecanismo normal de oclusão de `Window.Frame`/`Desktop`:** o compositor resolve janelas e molduras pela z-order e recorta as regiões publicadas pelo adapter.

```ts
interface HitTestTarget {
  rect: Rect;
  inputRects?: readonly Rect[];
  passthrough?: boolean;
}
function subtractRect(rect: Rect, cutout: Rect): Rect[];
function visibleRegions(frame: Rect, opaqueAbove: readonly Rect[]): Rect[];
function regionsToClipPath(regions: readonly Rect[]): string;
function hitTest<T extends HitTestTarget>(point: Point, targets: readonly T[]): T | null;
```

`subtractRect` devolve até quatro retângulos disjuntos, na ordem topo, base, esquerda e direita. `visibleRegions` aplica as subtrações sequencialmente, usando os retângulos opacos das janelas acima, e nunca produz regiões sobrepostas. `regionsToClipPath` reúne as regiões em `path(evenodd, "...")`; sem regiões visíveis, retorna `path(evenodd, "M0 0Z")`, um recorte válido que não pinta pixels.

`hitTest` percorre `targets` já ordenados do topo para a base e retorna o próprio alvo atingido. Sem `inputRects`, usa `rect`; com `inputRects` (inclusive vazio), usa somente essas regiões, nas mesmas coordenadas lógicas do output. `passthrough: true` ignora o alvo e continua a busca. Retângulos usam intervalos semiabertos: as bordas esquerda/superior pertencem à região, e as direita/inferior não.

### 3.3 Publicação de regiões (ADR-007)

`Shell.mount` marca automaticamente `Desktop`, `Window.Frame`, `Window.Surface`, `Layer` e `Overlay` com metadados DOM e publica a lista completa por output após cada layout. Não é necessário chamá-la diretamente em desktops escritos com o SDK.

```ts
function publishRegions(): void;                 // recalcula e envia todas as regiões do output
/** @deprecated ADR-007: permanece apenas como alias de publishRegions(). */
function publishHoles(): void;
```

Cada região tem `id` estável, `kind: "background" | "frame" | "overlay"`, `rect` em coordenadas locais do output, `window?` com o id Wayland do cliente associado e `passthrough`. `Window.Surface` é publicada como região `frame` com `passthrough: true`: ela não desenha nem captura ponteiro, permitindo que o cliente receba o input dentro da moldura SSD. O compositor recorta o buffer WebKit já commitado, mantém os ids entre quadros e interpola as regiões de moldura com a geometria atual do cliente durante grabs; o JS continua responsável apenas pela aparência e pela política.

O mesmo envelope `regions` carrega `work_area` (`Rect` opcional). A política calcula essa área no DOM subtraindo as bordas reservadas por `<Layer exclusiveZone>` e o compositor a usa como limite de maximize/snap e a devolve no snapshot como `Snapshot.workArea`. Sem publicação, o output inteiro é usado. Assim, a taskbar reserva 48 px sem exigir que o cliente saiba da barra.

### 3.4 Transações de geometria

`GeometryTransactionQueue`, disponível no core e no `fw-mock`, é o equivalente determinístico da fila do compositor usada por `win.setGeometry()`:

```ts
interface GeometryRequest { serial: number; windowId: string; rect: Rect }
class GeometryTransactionQueue {
  readonly size: number;
  request(windowId: string, rect: Rect, serial?: number): GeometryRequest;
  acknowledge(serial: number): boolean;
  commitShell(): GeometryRequest[];
}
```

`request` apenas registra a geometria pendente. `acknowledge` confirma que o DOM foi atualizado; `commitShell` devolve e remove somente as transações confirmadas, em ordem crescente de serial. Assim, uma mudança iniciada pelo JS não se torna visível antes do par DOM+ack e do commit da região do shell. Seriais devem ser inteiros positivos únicos; ack desconhecido é ignorado e retorna `false`. Grabs nativos seguem a ADR-007: o compositor move cliente e moldura associada na mesma atualização, sem aguardar esse ciclo.

## 4. Hooks — janelas, workspaces, outputs
```ts
function useWindows<T = WindowState[]>(selector?: (windows: WindowState[]) => T): T;
function useWindow(): WindowState;             // dentro de decoration
function useActiveWindow(): WindowState | null;
function useWorkspaces(): Workspace[];          // do output atual
function useActiveWorkspace(): Workspace;
function useOutputs(): Output[];
function useOutput(): Output;
function useWorkArea(): Rect;                   // output menos exclusiveZones
```

`useWorkArea()` lê `workArea` do snapshot publicado pelo compositor; as mudanças também chegam ao `WindowState.geometry` após maximize/snap.

`useWindowGrab({ onStart?, onMove?, onEnd? })` — evento `{ window: WindowState, kind: "move"|"resize", edge?: Edge, pointer: Point, outputId: string, cancelled?: boolean }` (inclui janelas CSD).
`useWindowMenuRequests(handler: (window: WindowState, at: Point) => void): void` — `show_window_menu` do cliente ou `win.showMenu()`.
`useWindowDrag(win)` → props DOM (`draggable`, `onDragStart`). `useWindowDrop(handler: (window: WindowState) => void)` → props DOM (`onDragOver`, `onDrop`) para soltar janelas em alvos (workspaces, etc.), utilizáveis em qualquer `HTMLElement`.

```ts
interface ShellApi {
  launch(appIdOrCommand: string): void;
  exec(argv: string[]): void;
  activeWindow: WindowState | null;
  focusNext(): void; focusPrev(): void;
  workspaces: {
    all: Workspace[];
    add(): Workspace; nth(n: number): Workspace;
    next(): Workspace; prev(): Workspace;
  };
}
function useShell(): ShellApi;
```

## 5. Hooks — estado, entrada, serviços
### 5.1 Estado e entrada
`usePersistedState` usa disco + todas as páginas; `useSharedState` usa memória + todas as páginas; `useState` do React é **por output**. Ambos os setters aceitam valor direto ou função atualizadora:

```ts
function usePersistedState<T>(key: string, initial: T): [T, Dispatch<SetStateAction<T>>];
function useSharedState<T>(key: string, initial: T): [T, Dispatch<SetStateAction<T>>];
```

`useKeybind` é registrado no compositor e entregue à página do output focado. `"Super"` sozinho dispara na soltura. As sobrecargas preservam o argumento `n` das faixas:

```ts
interface KeybindOptions { whenLocked?: boolean; repeat?: boolean }
function useKeybind(combo: `${string}1..9`, handler: (n: number) => void, opts?: KeybindOptions): void;
function useKeybind(combo: string, handler: () => void, opts?: KeybindOptions): void;
function useClock(ms: number): Date;
```

`useIdle(seconds): boolean` informa ociosidade; `useKeyboardLayout()` retorna `{ layouts, current, set(i: number), next() }`. `useSystemAppearance()` retorna `{ colorScheme: "light"|"dark", setColorScheme(scheme: "light"|"dark"), accent, setAccent(accent: string), cursorTheme, cursorSize, fontName }` e propaga a GTK/libadwaita, Qt e X11.

### 5.2 Apps, tray e notificações
Estes tipos são exportados de `fast-wayland`:

```ts
interface App {
  id: string; name: string; genericName?: string; icon: string; comment?: string;
  categories: string[]; actions: unknown[]; launch(): void;
}
function useApps(options?: { query?: string; limit?: number; category?: string }): App[];
function useApp(id: string): App | null;
function useRecentApps(n: number): App[];

interface MenuNode {
  id: string; label: string; icon?: string; enabled: boolean; checked?: boolean;
  separator?: boolean; children?: MenuNode[]; activate(): void;
}
interface TrayItem {
  id: string; title: string; icon: string;
  status: "passive" | "active" | "needs-attention";
  activate(at?: Point): void; secondaryActivate(at?: Point): void;
  getMenu(): Promise<MenuNode[]>;
}
function useTray(): TrayItem[];

interface Notification {
  id: string; appName: string; appIcon: string; summary: string; body: string;
  image?: string; urgency: "low" | "normal" | "critical"; timestamp: unknown;
  actions: { key: string; label: string; invoke(): void }[];
  invokeDefault(): void;
}
function useNotifications(): {
  all: Notification[]; popups: Notification[]; unread: number;
  dismiss(id: string): void; clear(): void;
  doNotDisturb: boolean; setDoNotDisturb(value: boolean): void;
};
```

Os formatos de `App.actions` e `Notification.timestamp` serão especializados quando os respectivos serviços forem implementados; os stubs da M0-01 não os definem prematuramente.

### 5.3 Serviços de sessão e sistema
- `useSession()` — `{ locked, lock(), unlock(password): Promise<boolean>, user: {name, fullName, avatar?}, logout(), suspend(), reboot(), powerOff() }`. `locked` e `user` vêm do slice `session` do snapshot do compositor; `lock()`/`unlock()` são overrides locais até o `ext-session-lock` real (M3-05). `<Lock>` renderiza seus filhos somente quando `locked` é verdadeiro.
- `useAudio()` `{ volume, muted, setVolume(value: number), setMuted(value: boolean), outputs, inputs, setDefaultOutput(id: string) }` · `useBrightness()` `{ value, setValue(value: number), available }` · `useNetwork()` `{ wifi: { enabled, connected, ssid?, strength?, networks, setEnabled(value: boolean), connect(ssid: string) }, ethernet: { connected } }` · `useBluetooth()` `{ enabled, setEnabled(value: boolean), devices }` · `useBattery()` `{ present, percent, charging, timeToEmpty?, profile, setProfile(profile: string) }` · `useMedia()` `{ player?, title?, artist?, art?, playing, play/pause/next/previous }` · `useClipboard()` `{ history, copy(text: string), clear() }` · `useScreenshot()` `{ capture({ target: "region"|"window"|"output", copyToClipboard? }): Promise<string> }`.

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

Pedidos CSD (`xdg_toplevel.move`/`resize`/`show_window_menu`/`set_minimized`/`set_maximized`/`set_fullscreen` e os respectivos `unset`) chegam pelo IPC como `ShellMessage::Event` (`grab` com `phase: "start" | "move" | "end"`, `window-menu` em coordenadas do output e `window-request`). A ponte `fw.receive` do host entrega esses eventos ao SDK: `receiveEvent()` os registra em `mockState().events`, `useWindowGrab` recebe `onStart`/`onMove`/`onEnd` e `useWindowMenuRequests`/`onWindowRequest` são chamados com a janela correspondente. O movimento bruto é aplicado pelo compositor (que valida serial/foco do grab); a política de aceitar/negar pedidos de estado permanece em `onWindowRequest` — a política padrão do compositor aceita e publica o estado no próximo snapshot (`geometry`, `bufferInsets`, `minimized`, `maximized`, `fullscreen`). Um `window-request` com resposta assíncrona de deny ainda não tem ack de volta (ver tarefa M2); hoje o desktop pode reverter com um comando. `win.geometry` é a window geometry do cliente e `win.bufferInsets` as margens até o buffer (sombras CSD).

## 8. Garantias para quem escreve desktops
Páginas travadas/quebradas nunca bloqueiam o compositor; comandos negados retornam erro tipado; todos os tipos acima são gerados a partir do Rust (`packages/core/src/generated`); `fw-mock` implementa esta API completa para testes sem Wayland e expõe `mockState()`, `setMockState()`, `mockWindow()`, `onCommand()`, `receiveEvent()` (eventos do compositor) e `resetMockState()` para montar cenários; `fast-wayland` também exporta esses helpers (implementação real em `packages/react/src/index.ts`, tipos em `types.ts`). O protocolo de fio (`fw-ipc` v1) usa mensagens discriminadas por `type` — `snapshot`, `patch`, `command`, `event`, `holes`, `ack` — e suas declarações TypeScript ficam em `packages/core/src/generated/ipc.d.ts`, geradas por `cargo run -p fw-ipc --bin generate_types` e verificadas por `scripts/check.sh`.
