// Implementação runtime do SDK mínimo (M1-04). Os tipos públicos ficam em
// types.ts; esta arquivo fornece os valores e hooks usados pelo north-star.

import {
  createContext,
  createElement,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type HTMLAttributes,
  type ReactNode,
} from "react";
import type * as React from "react";
import { createRoot } from "react-dom/client";
import { visibleRegions, regionsToClipPath } from "@fast-wayland/core";
import type {
  DesktopOptions,
  Edge,
  Layout,
  Output,
  Point,
  Rect,
  WindowState,
  Workspace,
  WindowFrameProps,
  WindowPreviewProps,
  WindowButtonProps,
  LayerProps,
  WidgetProps,
  BackdropProps,
  WindowGrabEvent,
  WindowRequest,
  DesktopProps,
  KeybindOptions,
  App,
  TrayItem,
  Notification,
} from "./types.js";

export type {
  App,
  BackdropProps,
  DesktopOptions,
  DesktopProps,
  Edge,
  Insets,
  KeybindOptions,
  LayerProps,
  Layout,
  MenuNode,
  Notification,
  Output,
  OverlayProps,
  Point,
  Rect,
  ShellApi,
  TrayItem,
  WindowAnimation,
  WindowButtonProps,
  WindowFrameProps,
  WindowGrabEvent,
  WindowLayerProps,
  WindowPreviewProps,
  WindowRequest,
  WindowState,
  WidgetProps,
  Workspace,
} from "./types.js";

export { GeometryTransactionQueue, hitTest, regionsToClipPath, subtractRect, visibleRegions } from "@fast-wayland/core";
export type { GeometryRequest, HitTestTarget } from "@fast-wayland/core";

export function cx(...values: Array<string | false | null | undefined>): string {
  return values.filter(Boolean).join(" ");
}

export type GrabPhase = "start" | "move" | "end";

interface EventMeta {
  phase?: GrabPhase;
  pointer?: Point;
  outputId?: string;
  cancelled?: boolean;
}

type Command =
  | ({ type: "focus" | "raise" | "close" | "minimize" | "toggleMaximize" | "toggleFullscreen" | "startMove"; window: string } & EventMeta)
  | ({ type: "startResize"; window: string; edge: Edge } & EventMeta)
  | ({ type: "showMenu"; window: string; at: Point } & EventMeta)
  | ({ type: "setGeometry"; window: string; rect: Rect } & EventMeta);

type EventRecord =
  | ({ type: "grab"; window: string; kind: "move" | "resize"; edge?: Edge; pointer: Point; outputId: string } & EventMeta)
  | { type: "window-menu"; window: string; at: Point }
  | { type: "window-request"; window: string; request: string };

/** Evento enviado pelo compositor pelo IPC (`ShellMessage::Event`). */
export interface WireEvent {
  type: "event";
  event: "grab" | "windowMenu" | "windowRequest" | "keybind" | "hotplug";
  window?: string;
  kind?: "move" | "resize";
  edge?: Edge | null;
  pointer?: Point;
  output_id?: string;
  cancelled?: boolean;
  phase?: GrabPhase;
  at?: Point;
  request?: { kind: WindowRequest["kind"] };
}

export interface DesktopState {
  windows: WindowState[];
  outputs: Output[];
  workspaces: Workspace[];
  activeWorkspaceId: string;
  activeWindowId: string | null;
  decorations: DesktopOptions["decorations"];
  onWindowRequest?: DesktopOptions["onWindowRequest"];
  session: { locked: boolean; user: string; idle: boolean };
  events: EventRecord[];
}

const DEFAULT_SESSION = { locked: false, user: "user", idle: false };

let state: DesktopState = {
  windows: [],
  outputs: [],
  workspaces: [],
  activeWorkspaceId: "ws-1",
  activeWindowId: null,
  decorations: undefined,
  onWindowRequest: undefined,
  session: { ...DEFAULT_SESSION },
  events: [],
};

const listeners = new Set<() => void>();
const commandHandlers = new Set<(command: Command) => void>();
let nextSerial = 1;

interface FwBridge {
  send(message: unknown): void;
}

function bridge(): FwBridge | null {
  const candidate = (globalThis as { fw?: FwBridge }).fw;
  return candidate && typeof candidate.send === "function" ? candidate : null;
}

/** Publica os buracos do plano do shell para o compositor (ADR-004). */
export function publishHoles(): void {
  const channel = bridge();
  if (!channel) return;
  channel.send({
    type: "holes",
    output_id: state.outputs[0]?.id ?? "output-0",
    regions: state.windows.map((window) => window.geometry),
    mirror: [],
  });
}

function notify(): void {
  for (const listener of listeners) listener();
  publishHoles();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): DesktopState {
  return state;
}

function dispatch(command: Command): void {
  for (const handler of commandHandlers) handler(command);
  if (command.type === "setGeometry") {
    state = {
      ...state,
      windows: state.windows.map((window) =>
        window.id === command.window ? { ...window, geometry: command.rect } : window,
      ),
    };
    notify();
  }
}

export interface WireWindow extends Partial<Omit<WindowState, "focus" | "raise" | "close" | "minimize" | "restore" | "toggleMaximize" | "toggleFullscreen" | "moveToWorkspace" | "moveToOutput" | "setGeometry" | "setAlwaysOnTop" | "startMove" | "startResize" | "showMenu">> {
  id: string;
  appId: string;
}

export interface WireSnapshot {
  type: "snapshot";
  windows?: WireWindow[];
  outputId?: string;
  workArea?: Rect;
  session?: Partial<DesktopState["session"]>;
}

/** Aplica um snapshot do compositor ao store (ponte fw.receive). */
export function applySnapshot(snapshot: WireSnapshot): void {
  if (snapshot.type !== "snapshot") return;
  const windows = (snapshot.windows ?? []).map((window) => makeWindow({
    ...window,
    title: window.title ?? window.appId,
    icon: window.icon ?? "",
    pid: window.pid ?? 0,
    geometry: window.geometry,
    decorations: window.decorations ?? "client",
  }));
  const session = snapshot.session
    ? { ...state.session, ...snapshot.session }
    : state.session;
  setMockState({ windows, session });
}

/** Entrega eventos do compositor à política do desktop e ao store de testes. */
export function receiveEvent(message: WireEvent): void {
  if (message.type !== "event") return;
  const recordEvent = (event: EventRecord) => {
    state = { ...state, events: [...state.events, event] };
  };
  if (message.event === "grab" && message.window) {
    const phase = message.phase ?? "start";
    const command: Command = {
      type: message.kind === "resize" ? "startResize" : "startMove",
      window: message.window,
      ...(message.kind === "resize" && message.edge ? { edge: message.edge } : {}),
      phase,
      pointer: message.pointer ?? { x: 0, y: 0 },
      outputId: message.output_id ?? "output-0",
      cancelled: message.cancelled ?? false,
    } as Command;
    recordEvent({
      type: "grab",
      window: message.window,
      kind: message.kind ?? "move",
      edge: message.edge ?? undefined,
      pointer: message.pointer ?? { x: 0, y: 0 },
      outputId: message.output_id ?? "output-0",
      phase,
      cancelled: message.cancelled ?? false,
    });
    for (const handler of commandHandlers) handler(command);
  } else if (message.event === "windowMenu" && message.window) {
    const at = message.at ?? { x: 0, y: 0 };
    recordEvent({ type: "window-menu", window: message.window, at });
    for (const handler of commandHandlers) {
      handler({ type: "showMenu", window: message.window, at });
    }
  } else if (message.event === "windowRequest" && message.window) {
    const request = message.request?.kind ?? "activate";
    recordEvent({ type: "window-request", window: message.window, request });
    const window = state.windows.find((entry) => entry.id === message.window);
    if (window) state.onWindowRequest?.(window, { kind: request });
  }
  notify();
}

if (typeof window !== "undefined") {
  const target = window as unknown as {
    fw?: { send?: (message: unknown) => void; receive?: (message: unknown) => void };
    webkit?: { messageHandlers?: { fw?: { postMessage(value: string): void } } };
  };
  const fw = target.fw ?? (target.fw = {});
  // A ponte de saída é parte do SDK: qualquer bundle fw:// deve conseguir
  // publicar buracos e enviar comandos sem precisar repetir um script no HTML.
  if (!fw.send && target.webkit?.messageHandlers?.fw) {
    fw.send = (message: unknown) => {
      target.webkit?.messageHandlers?.fw?.postMessage(JSON.stringify(message));
    };
  }
  fw.receive = (message: unknown) => {
    if (!message || typeof message !== "object" || !("type" in message)) return;
    if (message.type === "snapshot") applySnapshot(message as WireSnapshot);
    else if (message.type === "event") receiveEvent(message as WireEvent);
  };
}

/** Usado por fw-mock e por testes para observar comandos do desktop. */
export function onCommand(handler: (command: Command) => void): () => void {
  commandHandlers.add(handler);
  return () => commandHandlers.delete(handler);
}

export function mockState(): DesktopState {
  return state;
}

export function setMockState(next: Partial<DesktopState>): void {
  state = { ...state, ...next };
  notify();
}

export function resetMockState(): void {
  state = {
    windows: [],
    outputs: [],
    workspaces: [],
    activeWorkspaceId: "ws-1",
    activeWindowId: null,
    decorations: undefined,
    onWindowRequest: undefined,
    session: { ...DEFAULT_SESSION },
    events: [],
  };
  notify();
}

function makeWindow(partial: Partial<WindowState> & Pick<WindowState, "id" | "appId">): WindowState {
  const id = partial.id;
  const window: WindowState = {
    title: partial.title ?? partial.appId,
    icon: partial.icon ?? "",
    pid: partial.pid ?? 0,
    kind: partial.kind ?? "toplevel",
    modal: partial.modal ?? false,
    workspaceId: partial.workspaceId ?? state.activeWorkspaceId,
    outputId: partial.outputId ?? state.outputs[0]?.id ?? "output-0",
    geometry: partial.geometry ?? { x: 0, y: 0, width: 320, height: 240 },
    bufferInsets: partial.bufferInsets ?? { top: 0, right: 0, bottom: 0, left: 0 },
    restoreGeometry: partial.restoreGeometry ?? null,
    constraints: partial.constraints ?? { minWidth: 0, minHeight: 0 },
    focused: partial.focused ?? false,
    minimized: partial.minimized ?? false,
    maximized: partial.maximized ?? false,
    fullscreen: partial.fullscreen ?? false,
    floating: partial.floating ?? true,
    urgent: partial.urgent ?? false,
    alwaysOnTop: partial.alwaysOnTop ?? false,
    tiled: partial.tiled ?? { left: false, right: false, top: false, bottom: false },
    decorations: partial.decorations ?? "client",
    capabilities: partial.capabilities ?? { minimize: true, maximize: true, fullscreen: true, windowMenu: true },
    focus: () => dispatch({ type: "focus", window: id }),
    raise: () => dispatch({ type: "raise", window: id }),
    close: () => dispatch({ type: "close", window: id }),
    minimize: () => dispatch({ type: "minimize", window: id }),
    restore: () => dispatch({ type: "setGeometry", window: id, rect: window.restoreGeometry ?? window.geometry }),
    toggleMaximize: () => dispatch({ type: "toggleMaximize", window: id }),
    toggleFullscreen: () => dispatch({ type: "toggleFullscreen", window: id }),
    moveToWorkspace: (workspace) => setMockState({
      windows: state.windows.map((entry) => entry.id === id ? { ...entry, workspaceId: workspace } : entry),
    }),
    moveToOutput: (output) => setMockState({
      windows: state.windows.map((entry) => entry.id === id ? { ...entry, outputId: output } : entry),
    }),
    setGeometry: (rect, options) => {
      const channel = bridge();
      const serial = nextSerial++;
      if (channel) {
        channel.send({
          type: "command",
          id: serial,
          command: { type: "setGeometry", serial, window: id, rect },
        });
        if (typeof requestAnimationFrame === "function") {
          requestAnimationFrame(() => channel.send({
            type: "command",
            id: serial,
            command: { type: "ack", serial },
          }));
        }
      }
      dispatch({ type: "setGeometry", window: id, rect });
      if (options?.tiled) {
        setMockState({
          windows: state.windows.map((entry) => entry.id === id
            ? { ...entry, tiled: { ...entry.tiled, ...options.tiled } }
            : entry),
        });
      }
    },
    setAlwaysOnTop: (value) => setMockState({
      windows: state.windows.map((entry) => entry.id === id ? { ...entry, alwaysOnTop: value } : entry),
    }),
    startMove: () => dispatch({ type: "startMove", window: id }),
    startResize: (edge) => dispatch({ type: "startResize", window: id, edge }),
    showMenu: (at) => dispatch({ type: "showMenu", window: id, at: at ?? { x: 0, y: 0 } }),
    ...partial,
  };
  return window;
}

/** Cria uma janela no estado do mock (fw-mock reexporta este helper). */
export function mockWindow(partial: Partial<WindowState> & Pick<WindowState, "id" | "appId">): WindowState {
  const window = makeWindow(partial);
  setMockState({ windows: [...state.windows, window] });
  return window;
}

const OutputContext = createContext<Output | null>(null);
const WindowContext = createContext<WindowState | null>(null);

export const defineDesktop = (options: DesktopOptions): DesktopOptions => options;

const mounted = new WeakMap<Element, { render(app: ReactNode): void }>();

export const Shell = {
  mount(app: ReactNode, options?: DesktopOptions): void {
    if (options) {
      setMockState({
        decorations: options.decorations,
        onWindowRequest: options.onWindowRequest,
      });
    }
    // O host cria uma WebView por output; um único mount por documento é o
    // contrato de `Shell.mount`. O React renderiza na árvore do documento e
    // as fontes fw:// ficam vivas atrás dos buracos do compositor.
    if (typeof document === "undefined" || typeof window === "undefined") return;
    let host = document.getElementById("fw-root");
    if (!host) {
      host = document.createElement("div");
      host.id = "fw-root";
      host.style.cssText = "position:fixed;inset:0;overflow:hidden;user-select:none;";
      document.body.appendChild(host);
    }
    let root = mounted.get(host);
    if (!root) {
      const reactRoot = createRoot(host);
      root = { render: (tree: ReactNode) => reactRoot.render(tree) };
      mounted.set(host, root);
    }
    root.render(app);
  },
};

const FULL_OUTPUT: CSSProperties = { position: "absolute", inset: 0 };

export const Outputs: (props: { children?: ReactNode }) => ReactNode = ({ children }) => {
  const outputs = useOutputs();
  if (outputs.length === 0) return createElement("div", { style: FULL_OUTPUT }, children);
  return createElement(
    "div",
    { className: "fw-outputs", style: FULL_OUTPUT },
    outputs.map((output) => createElement(OutputContext.Provider, { key: output.id, value: output }, children)),
  );
};

export const Desktop: React.ComponentType<DesktopProps> = ({ children, onDropFiles: _onDropFiles, ...props }) => {
  const windows = useWindows();
  const output = useOutput();
  // O shell é uma única surface transparente sobre os clientes. O fundo não
  // pode pintar onde há janela, senão o papel de parede esconde o cliente:
  // recortamos as geometrias das janelas com o mesmo evenodd usado nas molduras.
  const area = { x: output.x, y: output.y, width: output.width, height: output.height };
  const clip = windows.length
    ? regionsToClipPath(visibleRegions(area, windows.map((window) => window.geometry)))
    : undefined;
  return createElement("div", {
    ...props,
    className: cx("fw-desktop", props.className),
    style: { ...FULL_OUTPUT, ...props.style, clipPath: clip },
  }, children);
};

export const WindowLayer: (props: {
  layout?: Layout;
  decoration?: React.ComponentType;
  workspace?: string;
  filter?: (window: WindowState) => boolean;
  scale?: number;
  interactive?: boolean;
}) => ReactNode = ({ decoration: Decoration, filter, workspace }) => {
  const windows = useWindows();
  const output = useOutput();
  const visible = windows.filter((window) =>
    window.workspaceId === (workspace ?? state.activeWorkspaceId)
    && !window.minimized
    && window.outputId === output.id
    && (filter ? filter(window) : true),
  );
  return createElement(
    "div",
    { className: "fw-window-layer", style: FULL_OUTPUT },
    visible.map((window) => {
      const rect = window.geometry;
      const style = {
        position: "absolute",
        left: rect.x,
        top: rect.y,
        width: rect.width,
        height: rect.height,
      };
      return createElement(
        WindowContext.Provider,
        { key: window.id, value: window },
        createElement("div", { className: "fw-window", style }, Decoration ? createElement(Decoration) : null),
      );
    }),
  );
};

export const Window = {
  Frame: (({ children, className, ...props }: HTMLAttributes<HTMLDivElement>) => {
    const window = useWindow();
    const windows = useWindows();
    const index = windows.findIndex((entry) => entry.id === window.id);
    const opaqueAbove = windows.slice(index + 1).map((entry) => entry.geometry);
    const clip = opaqueAbove.length ? regionsToClipPath(visibleRegions(window.geometry, opaqueAbove)) : undefined;
    return createElement(
      "div",
      { ...props, className: cx("fw-frame", className), style: { ...props.style, clipPath: clip } },
      children,
    );
  }) as React.ComponentType<WindowFrameProps>,
  Surface: (({ className, ...props }: HTMLAttributes<HTMLDivElement>) =>
    createElement("div", { ...props, className: cx("fw-surface", className) })) as React.ComponentType<HTMLAttributes<HTMLDivElement>>,
  Preview: (({ window: windowId, className, ...props }: HTMLAttributes<HTMLDivElement> & { window: string }) =>
    createElement("div", { ...props, "data-window": windowId, className: cx("fw-preview", className) })) as React.ComponentType<WindowPreviewProps>,
};

export const TitleBar: React.ComponentType<HTMLAttributes<HTMLDivElement>> = ({ children, ...props }) => {
  const window = useWindow();
  return createElement(
    "div",
    {
      ...props,
      className: cx("fw-titlebar", props.className),
      onPointerDown: (event: React.PointerEvent<HTMLDivElement>) => {
        props.onPointerDown?.(event);
        window.startMove();
      },
      onDoubleClick: (event: React.MouseEvent<HTMLDivElement>) => {
        props.onDoubleClick?.(event);
        window.toggleMaximize();
      },
      onContextMenu: (event: React.MouseEvent<HTMLDivElement>) => {
        props.onContextMenu?.(event);
        window.showMenu({ x: event.clientX, y: event.clientY });
        event.preventDefault();
      },
    },
    children,
  );
};

export const WindowIcon: React.ComponentType<HTMLAttributes<HTMLElement> & { size?: number }> = ({ size: _size, ...props }) => {
  const window = useWindow();
  return createElement("span", { ...props, className: cx("fw-icon", props.className) }, window.icon);
};

export const WindowTitle: React.ComponentType<HTMLAttributes<HTMLSpanElement>> = ({ children, ...props }) => {
  const window = useWindow();
  return createElement("span", { ...props, className: cx("fw-title", props.className) }, children ?? window.title);
};

const ACTIONS: Record<string, (window: WindowState) => void> = {
  minimize: (window) => window.minimize(),
  maximize: (window) => window.toggleMaximize(),
  restore: (window) => window.toggleMaximize(),
  fullscreen: (window) => window.toggleFullscreen(),
  close: (window) => window.close(),
};

export const WindowButton: React.ComponentType<WindowButtonProps> = ({ action, children, onClick, ...props }) => {
  const window = useWindow();
  return createElement(
    "button",
    {
      ...props,
      onClick: (event: React.MouseEvent<HTMLButtonElement>) => {
        onClick?.(event);
        ACTIONS[action]?.(window);
      },
    },
    children,
  );
};

export const ResizeHandles: React.ComponentType<HTMLAttributes<HTMLDivElement> & { thickness?: number }> = ({ thickness: _thickness, ...props }) => {
  const window = useWindow();
  const edges: Edge[] = ["top", "bottom", "left", "right", "top-left", "top-right", "bottom-left", "bottom-right"];
  return createElement(
    "div",
    { ...props, className: cx("fw-resize", props.className) },
    edges.map((edge) => createElement("div", {
      key: edge,
      className: `fw-resize-${edge}`,
      onPointerDown: () => window.startResize(edge),
    })),
  );
};

const LAYER_STYLES: Record<
  "bottom" | "top" | "left" | "right" | "fill" | "center" | "overlay",
  CSSProperties
> = {
  bottom: { position: "absolute", left: 0, right: 0, bottom: 0 },
  top: { position: "absolute", left: 0, right: 0, top: 0 },
  left: { position: "absolute", top: 0, bottom: 0, left: 0 },
  right: { position: "absolute", top: 0, bottom: 0, right: 0 },
  fill: { position: "absolute", inset: 0 },
  center: { position: "absolute", inset: 0, display: "grid", placeItems: "center" },
  overlay: { position: "absolute", inset: 0 },
};

export const Layer: React.ComponentType<HTMLAttributes<HTMLDivElement> & {
  position: "bottom" | "top" | "left" | "right" | "fill" | "center" | "overlay";
  exclusiveZone?: number;
  keyboard?: "none" | "on-demand" | "exclusive";
  passthrough?: boolean;
}> = ({ position, exclusiveZone: _zone, keyboard: _keyboard, passthrough: _passthrough, ...props }) =>
  createElement("div", {
    ...props,
    "data-layer": position,
    className: cx("fw-layer", props.className),
    style: { ...LAYER_STYLES[position], ...props.style },
  }, props.children);

export const Overlay: React.ComponentType<{ children?: ReactNode; onDismiss(): void; dim?: boolean }> = ({ children, onDismiss, dim }) =>
  createElement("div", { className: "fw-overlay", "data-dim": dim ? "true" : "false", onClick: onDismiss, onKeyDown: (event: React.KeyboardEvent) => {
    if (event.key === "Escape") onDismiss();
  } }, children);

export const Lock: React.ComponentType<{ children?: ReactNode }> = ({ children }) => {
  const { locked } = useSession();
  // O bloqueio é um plano do compositor (comportamento confirmado na
  // referência), não um overlay sempre presente na página do shell.
  if (!locked) return null;
  return createElement("div", { className: "fw-lock" }, children);
};

export const Widget: React.ComponentType<{ children?: ReactNode; position: Point; onMove(position: Point): void }> = ({ children, position, onMove }) =>
  createElement("div", { className: "fw-widget", style: { left: position.x, top: position.y }, onPointerMove: (event: React.PointerEvent) => onMove({ x: event.clientX, y: event.clientY }) }, children);

export const Backdrop: React.ComponentType<HTMLAttributes<HTMLDivElement> & { blur?: number; tint?: string; radius?: number }> = ({ blur, tint, radius, ...props }) =>
  createElement("div", { ...props, className: cx("fw-backdrop", props.className), style: { ...props.style, backdropFilter: blur ? `blur(${blur}px)` : undefined, background: tint, borderRadius: radius } }, props.children);

export const Icon: React.ComponentType<HTMLAttributes<HTMLElement> & { name: string; size: number }> = ({ name, size, ...props }) =>
  createElement("span", { ...props, "data-icon": name, style: { width: size, height: size } });
export const Glyph: React.ComponentType<HTMLAttributes<HTMLElement> & { name: string; size: number }> = ({ name, size, ...props }) =>
  createElement("span", { ...props, "data-glyph": name, style: { width: size, height: size } });

function useStore<T>(selector: (snapshot: DesktopState) => T): T {
  const snapshot = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
  return useMemo(() => selector(snapshot), [snapshot, selector]);
}

export function useWindows<T = WindowState[]>(selector?: (windows: WindowState[]) => T): T {
  const windows = useStore((snapshot) => snapshot.windows);
  return (selector ? selector(windows) : windows) as T;
}

export function useWindow(): WindowState {
  const window = useContext(WindowContext);
  if (!window) throw new Error("useWindow deve ser usado dentro de WindowLayer/decoration");
  return window;
}

export function useActiveWindow(): WindowState | null {
  const id = useStore((snapshot) => snapshot.activeWindowId);
  const windows = useWindows();
  return windows.find((window) => window.id === id) ?? null;
}

export function useWorkspaces(): Workspace[] {
  return useStore((snapshot) => snapshot.workspaces);
}

export function useActiveWorkspace(): Workspace {
  const workspaces = useWorkspaces();
  const id = useStore((snapshot) => snapshot.activeWorkspaceId);
  return workspaces.find((workspace) => workspace.id === id) ?? workspaces[0] ?? {
    id, index: 0, outputId: "output-0", active: true, focus() {}, rename() {}, remove() {},
  };
}

export function useOutputs(): Output[] {
  return useStore((snapshot) => snapshot.outputs);
}

export function useOutput(): Output {
  const output = useContext(OutputContext);
  const outputs = useOutputs();
  return output ?? outputs[0] ?? {
    id: "output-0", name: "Virtual", x: 0, y: 0, width: 1280, height: 800, scale: 1,
    refreshRate: 60, transform: 0, primary: true, enabled: true, focused: true,
    setScale() {}, setMode() {}, setPosition() {}, setPrimary() {}, setEnabled() {},
  };
}

export function useWorkArea(): Rect {
  const output = useOutput();
  const layers = useStore((snapshot) => snapshot.events.length);
  void layers;
  return { x: output.x, y: output.y, width: output.width, height: output.height };
}

export function useWindowGrab(handlers: {
  onStart?: (event: WindowGrabEvent) => void;
  onMove?: (event: WindowGrabEvent) => void;
  onEnd?: (event: WindowGrabEvent) => void;
}): void {
  const callback = useCallback((command: Command) => {
    if (command.type !== "startMove" && command.type !== "startResize") return;
    const event: WindowGrabEvent = {
      window: state.windows.find((window) => window.id === command.window) as WindowState,
      kind: command.type === "startMove" ? "move" : "resize",
      edge: command.type === "startResize" ? command.edge : undefined,
      pointer: command.pointer ?? { x: 0, y: 0 },
      outputId: command.outputId ?? "output-0",
      cancelled: command.cancelled ?? false,
    };
    if (command.phase === "move") handlers.onMove?.(event);
    else if (command.phase === "end") handlers.onEnd?.(event);
    else handlers.onStart?.(event);
  }, [handlers]);
  useEffect(() => onCommand(callback), [callback]);
}

export function useWindowMenuRequests(handler: (window: WindowState, at: Point) => void): void {
  const callback = useCallback((command: Command) => {
    if (command.type !== "showMenu") return;
    const window = state.windows.find((entry) => entry.id === command.window);
    if (window) handler(window, command.at);
  }, [handler]);
  useEffect(() => onCommand(callback), [callback]);
}

export function useWindowDrag(window: WindowState): Pick<HTMLAttributes<HTMLElement>, "draggable" | "onDragStart"> {
  return { draggable: true, onDragStart: () => window.raise() };
}

export function useWindowDrop(handler: (window: WindowState) => void): Pick<HTMLAttributes<HTMLElement>, "onDragOver" | "onDrop"> {
  const active = useActiveWindow();
  return { onDragOver: (event) => event.preventDefault(), onDrop: () => { if (active) handler(active); } };
}

export function useShell(): {
  launch(appIdOrCommand: string): void;
  exec(argv: string[]): void;
  activeWindow: WindowState | null;
  focusNext(): void;
  focusPrev(): void;
  workspaces: { all: Workspace[]; add(): Workspace; nth(n: number): Workspace; next(): Workspace; prev(): Workspace };
} {
  const activeWindow = useActiveWindow();
  const workspaces = useWorkspaces();
  return {
    launch: (app) => dispatch({ type: "close", window: app }),
    exec: () => {},
    activeWindow,
    focusNext: () => {},
    focusPrev: () => {},
    workspaces: {
      all: workspaces,
      add: () => workspaces[0],
      nth: (n) => workspaces[n] ?? workspaces[0],
      next: () => workspaces[0],
      prev: () => workspaces[0],
    },
  };
}

export function usePersistedState<T>(key: string, initial: T): [T, React.Dispatch<React.SetStateAction<T>>] {
  const [value, setValue] = useState<T>(() => {
    try {
      const stored = globalThis.localStorage?.getItem(`fw:${key}`);
      return stored ? (JSON.parse(stored) as T) : initial;
    } catch {
      return initial;
    }
  });
  const set = useCallback((next: React.SetStateAction<T>) => {
    setValue((current) => {
      const value = typeof next === "function" ? (next as (previous: T) => T)(current) : next;
      try { globalThis.localStorage?.setItem(`fw:${key}`, JSON.stringify(value)); } catch { /* sem storage */ }
      return value;
    });
  }, [key]);
  return [value, set];
}

const shared = new Map<string, unknown>();
export function useSharedState<T>(key: string, initial: T): [T, React.Dispatch<React.SetStateAction<T>>] {
  const [value, setValue] = useState<T>(() => (shared.has(key) ? (shared.get(key) as T) : initial));
  const set = useCallback((next: React.SetStateAction<T>) => {
    setValue((current) => {
      const value = typeof next === "function" ? (next as (previous: T) => T)(current) : next;
      shared.set(key, value);
      return value;
    });
  }, [key]);
  return [value, set];
}

export function useKeybind(combo: `${string}1..9`, handler: (n: number) => void, options?: KeybindOptions): void;
export function useKeybind(combo: string, handler: () => void, options?: KeybindOptions): void;
export function useKeybind(combo: string, handler: ((n: number) => void) | (() => void), _options?: KeybindOptions): void {
  const callback = handler as (n?: number) => void;
  const ref = useRef(callback);
  ref.current = callback;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const parts = combo.toLowerCase().split("+");
      const key = parts[parts.length - 1];
      if (key === "1..9") {
        const digit = /^[1-9]$/.test(event.key) ? Number(event.key) : null;
        if (digit !== null) ref.current(digit);
        return;
      }
      const modifiers = parts.slice(0, -1);
      const ok = modifiers.every((modifier) =>
        modifier === "super" ? event.metaKey : modifier === "shift" ? event.shiftKey : modifier === "ctrl" ? event.ctrlKey : event.altKey,
      );
      if (ok && event.key.toLowerCase() === key) ref.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [combo]);
}

export function useClock(ms: number): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), ms);
    return () => window.clearInterval(timer);
  }, [ms]);
  return now;
}

export function useIdle(seconds: number): boolean {
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    let timer = 0;
    const arm = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setIdle(true), seconds * 1000);
    };
    arm();
    window.addEventListener("pointermove", arm);
    return () => { window.clearTimeout(timer); window.removeEventListener("pointermove", arm); };
  }, [seconds]);
  return idle;
}

export function useKeyboardLayout(): { layouts: unknown[]; current: number; set(index: number): void; next(): void } {
  const [current, setCurrent] = useState(0);
  return { layouts: ["us", "br-abnt2"], current, set: setCurrent, next: () => setCurrent((value) => value + 1) };
}

export function useSystemAppearance(): {
  colorScheme: "light" | "dark"; setColorScheme(scheme: "light" | "dark"): void;
  accent: string; setAccent(accent: string): void; cursorTheme: string; cursorSize: number; fontName: string;
} {
  const [colorScheme, setColorScheme] = useState<"light" | "dark">("dark");
  const [accent, setAccent] = useState("#2563eb");
  return { colorScheme, setColorScheme, accent, setAccent, cursorTheme: "Adwaita", cursorSize: 24, fontName: "system-ui" };
}

export function useApps(_options?: { query?: string; limit?: number; category?: string }): App[] {
  return [];
}
export function useApp(_id: string): App | null {
  return null;
}
export function useRecentApps(_n: number): App[] {
  return [];
}
export function useTray(): TrayItem[] {
  return [];
}
export function useNotifications(): {
  all: Notification[]; popups: Notification[]; unread: number; dismiss(id: string): void; clear(): void;
  doNotDisturb: boolean; setDoNotDisturb(value: boolean): void;
} {
  const [doNotDisturb, setDoNotDisturb] = useState(false);
  return { all: [], popups: [], unread: 0, dismiss() {}, clear() {}, doNotDisturb, setDoNotDisturb };
}
export function useSession(): {
  locked: boolean; lock(): void; unlock(password: string): Promise<boolean>;
  user: { name: string; fullName: string; avatar?: string };
  logout(): void; suspend(): void; reboot(): void; powerOff(): void;
} {
  const session = useStore((snapshot) => snapshot.session);
  const [override, setOverride] = useState<boolean | null>(null);
  const locked = override ?? session.locked;
  return {
    locked,
    lock: () => setOverride(true),
    unlock: async () => { setOverride(false); return true; },
    user: { name: session.user || "user", fullName: session.user || "User" },
    logout() {}, suspend() {}, reboot() {}, powerOff() {},
  };
}
export function useAudio(): {
  volume: number; muted: boolean; setVolume(value: number): void; setMuted(value: boolean): void;
  outputs: unknown[]; inputs: unknown[]; setDefaultOutput(id: string): void;
} {
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  return { volume, muted, setVolume, setMuted, outputs: [], inputs: [], setDefaultOutput() {} };
}
export function useBrightness(): { value: number; setValue(value: number): void; available: boolean } {
  const [value, setValue] = useState(1);
  return { value, setValue, available: false };
}
export function useNetwork(): {
  wifi: { enabled: boolean; connected: boolean; ssid?: string; strength?: number; networks: unknown[]; setEnabled(value: boolean): void; connect(ssid: string): void };
  ethernet: { connected: boolean };
} {
  const [enabled, setEnabled] = useState(false);
  return { wifi: { enabled, connected: false, networks: [], setEnabled, connect() {} }, ethernet: { connected: false } };
}
export function useBluetooth(): { enabled: boolean; setEnabled(value: boolean): void; devices: unknown[] } {
  const [enabled, setEnabled] = useState(false);
  return { enabled, setEnabled, devices: [] };
}
export function useBattery(): {
  present: boolean; percent: number; charging: boolean; timeToEmpty?: number; profile: string; setProfile(profile: string): void;
} {
  const [profile, setProfile] = useState("balanced");
  return { present: false, percent: 100, charging: false, profile, setProfile };
}
export function useMedia(): {
  player?: string; title?: string; artist?: string; art?: string; playing: boolean;
  play(): void; pause(): void; next(): void; previous(): void;
} {
  const [playing, setPlaying] = useState(false);
  return { playing, play: () => setPlaying(true), pause: () => setPlaying(false), next() {}, previous() {} };
}
export function useClipboard(): { history: string[]; copy(text: string): void; clear(): void } {
  const [history, setHistory] = useState<string[]>([]);
  return { history, copy: (text) => setHistory((value) => [text, ...value]), clear: () => setHistory([]) };
}
export function useScreenshot(): {
  capture(options: { target: "region" | "window" | "output"; copyToClipboard?: boolean }): Promise<string>;
} {
  return { capture: async () => "" };
}
