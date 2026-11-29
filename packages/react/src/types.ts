
import type {
  ButtonHTMLAttributes,
  ComponentType,
  Dispatch,
  HTMLAttributes,
  ReactNode,
  SetStateAction,
} from "react";

export type Point = { x: number; y: number };
export type Rect = Point & { width: number; height: number };
export type Edge =
  | "top"
  | "bottom"
  | "left"
  | "right"
  | "top-left"
  | "top-right"
  | "bottom-left"
  | "bottom-right";
export type Insets = { top: number; right: number; bottom: number; left: number };

export interface WindowState {
  id: string;
  appId: string;
  title: string;
  icon: string;
  pid: number;
  kind: "toplevel" | "dialog" | "x11";
  parentId?: string;
  modal: boolean;
  workspaceId: string;
  outputId: string;
  geometry: Rect;
  bufferInsets: Insets;
  restoreGeometry: Rect | null;
  constraints: {
    minWidth: number;
    minHeight: number;
    maxWidth?: number;
    maxHeight?: number;
  };
  focused: boolean;
  minimized: boolean;
  maximized: boolean;
  fullscreen: boolean;
  floating: boolean;
  urgent: boolean;
  alwaysOnTop: boolean;
  tiled: { left: boolean; right: boolean; top: boolean; bottom: boolean };
  decorations: "server" | "client" | "none";
  capabilities: {
    minimize: boolean;
    maximize: boolean;
    fullscreen: boolean;
    windowMenu: boolean;
  };
  focus(): void;
  raise(): void;
  close(): void;
  minimize(): void;
  restore(): void;
  toggleMaximize(): void;
  toggleFullscreen(): void;
  moveToWorkspace(id: string): void;
  moveToOutput(id: string): void;
  setGeometry(
    rect: Rect,
    options?: { tiled?: Partial<WindowState["tiled"]>; anchor?: Point },
  ): void;
  setAlwaysOnTop(value: boolean): void;
  startMove(): void;
  startResize(edge: Edge): void;
  showMenu(at?: Point): void;
}

export interface Workspace {
  id: string;
  index: number;
  name?: string;
  outputId: string;
  active?: boolean;
  focus(): void;
  rename(name: string): void;
  remove(): void;
}

export interface Output {
  id: string;
  name: string;
  make?: string;
  model?: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scale: number;
  refreshRate: number;
  transform: number;
  primary: boolean;
  enabled: boolean;
  focused: boolean;
  setScale(scale: number): void;
  setMode(width: number, height: number, hz?: number): void;
  setPosition(x: number, y: number): void;
  setPrimary(): void;
  setEnabled(value: boolean): void;
}

export type WindowRequest =
  | { kind: "minimize" }
  | { kind: "maximize" | "unmaximize" }
  | { kind: "fullscreen" | "unfullscreen"; outputId?: string }
  | { kind: "move" | "resize"; edge?: Edge }
  | { kind: "activate" };

export interface DesktopOptions {
  id: string;
  name: string;
  decorations?(window: WindowState): "auto" | "server" | "client";
  onWindowRequest?(window: WindowState, request: WindowRequest): "accept" | "deny";
  permissions?: {
    commands: ("launch" | "session" | "power" | "screenshot" | "input")[];
    launchAllowlist?: string[];
  };
}

export declare const Shell: {
  mount(app: ReactNode, options?: DesktopOptions): void;
};

export declare function defineDesktop(options: DesktopOptions): DesktopOptions;

export type Layout = (context: {
  windows: WindowState[];
  area: Rect;
  output: Output;
}) => Record<string, Rect>;

export declare const Outputs: ComponentType<{ children?: ReactNode }>;

export interface DesktopProps extends HTMLAttributes<HTMLDivElement> {
  onDropFiles?(files: string[]): void;
}
export declare const Desktop: ComponentType<DesktopProps>;

export interface WindowLayerProps {
  layout?: Layout;
  decoration?: ComponentType;
  workspace?: string;
  filter?: (window: WindowState) => boolean;
  scale?: number;
  interactive?: boolean;
}
export declare const WindowLayer: ComponentType<WindowLayerProps>;

export interface WindowAnimation {
  scale?: number;
  opacity?: number;
  duration?: number;
}

export interface WindowFrameProps extends HTMLAttributes<HTMLDivElement> {
  radius?: number;
  shadow?: "none" | "sm" | "md" | "lg" | string;
  enter?: WindowAnimation;
  exit?: WindowAnimation;
}

export interface WindowPreviewProps extends HTMLAttributes<HTMLDivElement> {
  window: string;
}

export declare const Window: {
  Frame: ComponentType<WindowFrameProps>;
  Surface: ComponentType<HTMLAttributes<HTMLDivElement>>;
  Preview: ComponentType<WindowPreviewProps>;
};

export declare const TitleBar: ComponentType<HTMLAttributes<HTMLDivElement>>;
export declare const WindowIcon: ComponentType<HTMLAttributes<HTMLElement> & { size?: number }>;
export declare const WindowTitle: ComponentType<HTMLAttributes<HTMLSpanElement>>;

export interface WindowButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  action: "minimize" | "maximize" | "restore" | "fullscreen" | "close";
}
export declare const WindowButton: ComponentType<WindowButtonProps>;
export declare const ResizeHandles: ComponentType<HTMLAttributes<HTMLDivElement> & { thickness?: number }>;

export interface LayerProps extends HTMLAttributes<HTMLDivElement> {
  position: "bottom" | "top" | "left" | "right" | "fill" | "center" | "overlay";
  exclusiveZone?: number;
  keyboard?: "none" | "on-demand" | "exclusive";
  passthrough?: boolean;
}
export declare const Layer: ComponentType<LayerProps>;

export interface OverlayProps {
  children?: ReactNode;
  onDismiss(): void;
  dim?: boolean;
}
export declare const Overlay: ComponentType<OverlayProps>;
export declare const Lock: ComponentType<{ children?: ReactNode }>;

export interface WidgetProps {
  children?: ReactNode;
  position: Point;
  onMove(position: Point): void;
}
export declare const Widget: ComponentType<WidgetProps>;

export interface BackdropProps extends HTMLAttributes<HTMLDivElement> {
  blur?: number;
  tint?: string;
  radius?: number;
}
export declare const Backdrop: ComponentType<BackdropProps>;
export declare const Icon: ComponentType<HTMLAttributes<HTMLElement> & { name: string; size: number }>;
export declare const Glyph: ComponentType<HTMLAttributes<HTMLElement> & { name: string; size: number }>;

export declare function cx(...values: Array<string | false | null | undefined>): string;

export declare function useWindows<T = WindowState[]>(selector?: (windows: WindowState[]) => T): T;
export declare function useWindow(): WindowState;
export declare function useActiveWindow(): WindowState | null;
export declare function useWorkspaces(): Workspace[];
export declare function useActiveWorkspace(): Workspace;
export declare function useOutputs(): Output[];
export declare function useOutput(): Output;
export declare function useWorkArea(): Rect;

export interface WindowGrabEvent {
  window: WindowState;
  kind: "move" | "resize";
  edge?: Edge;
  pointer: Point;
  outputId: string;
  cancelled?: boolean;
}

export declare function useWindowGrab(handlers: {
  onStart?(event: WindowGrabEvent): void;
  onMove?(event: WindowGrabEvent): void;
  onEnd?(event: WindowGrabEvent): void;
}): void;

export declare function useWindowMenuRequests(
  handler: (window: WindowState, at: Point) => void,
): void;

export declare function useWindowDrag(
  window: WindowState,
): Pick<HTMLAttributes<HTMLDivElement>, "draggable" | "onDragStart">;

export declare function useWindowDrop<Element extends HTMLElement = HTMLElement>(
  handler: (window: WindowState) => void,
): Pick<HTMLAttributes<Element>, "onDragOver" | "onDrop">;

export interface ShellApi {
  launch(appIdOrCommand: string): void;
  exec(argv: string[]): void;
  activeWindow: WindowState | null;
  focusNext(): void;
  focusPrev(): void;
  workspaces: {
    all: Workspace[];
    add(): Workspace;
    nth(n: number): Workspace;
    next(): Workspace;
    prev(): Workspace;
  };
}
export declare function useShell(): ShellApi;

export declare function usePersistedState<T>(
  key: string,
  initial: T,
): [T, Dispatch<SetStateAction<T>>];
export declare function useSharedState<T>(
  key: string,
  initial: T,
): [T, Dispatch<SetStateAction<T>>];

export interface KeybindOptions {
  whenLocked?: boolean;
  repeat?: boolean;
}
export declare function useKeybind(
  combo: `${string}1..9`,
  handler: (n: number) => void,
  options?: KeybindOptions,
): void;
export declare function useKeybind(combo: string, handler: () => void, options?: KeybindOptions): void;

export declare function useClock(ms: number): Date;
export declare function useIdle(seconds: number): boolean;
export declare function useKeyboardLayout(): {
  layouts: unknown[];
  current: number;
  set(index: number): void;
  next(): void;
};

export declare function useSystemAppearance(): {
  colorScheme: "light" | "dark";
  setColorScheme(scheme: "light" | "dark"): void;
  accent: string;
  setAccent(accent: string): void;
  cursorTheme: string;
  cursorSize: number;
  fontName: string;
};

export interface App {
  id: string;
  name: string;
  genericName?: string;
  icon: string;
  comment?: string;
  categories: string[];
  actions: unknown[];
  launch(): void;
}

export declare function useApps(options?: { query?: string; limit?: number; category?: string }): App[];
export declare function useApp(id: string): App | null;
export declare function useRecentApps(n: number): App[];

export interface MenuNode {
  id: string;
  label: string;
  icon?: string;
  enabled: boolean;
  checked?: boolean;
  separator?: boolean;
  children?: MenuNode[];
  activate(): void;
}

export interface TrayItem {
  id: string;
  title: string;
  icon: string;
  status: "passive" | "active" | "needs-attention";
  activate(at?: Point): void;
  secondaryActivate(at?: Point): void;
  getMenu(): Promise<MenuNode[]>;
}
export declare function useTray(): TrayItem[];

export interface Notification {
  id: string;
  appName: string;
  appIcon: string;
  summary: string;
  body: string;
  image?: string;
  urgency: "low" | "normal" | "critical";
  timestamp: unknown;
  actions: { key: string; label: string; invoke(): void }[];
  invokeDefault(): void;
}

export declare function useNotifications(): {
  all: Notification[];
  popups: Notification[];
  unread: number;
  dismiss(id: string): void;
  clear(): void;
  doNotDisturb: boolean;
  setDoNotDisturb(value: boolean): void;
};

export declare function useSession(): {
  locked: boolean;
  lock(): void;
  unlock(password: string): Promise<boolean>;
  user: { name: string; fullName: string; avatar?: string };
  logout(): void;
  suspend(): void;
  reboot(): void;
  powerOff(): void;
};

export declare function useAudio(): {
  volume: number;
  muted: boolean;
  setVolume(value: number): void;
  setMuted(value: boolean): void;
  outputs: unknown[];
  inputs: unknown[];
  setDefaultOutput(id: string): void;
};

export declare function useBrightness(): {
  value: number;
  setValue(value: number): void;
  available: boolean;
};

export declare function useNetwork(): {
  wifi: {
    enabled: boolean;
    connected: boolean;
    ssid?: string;
    strength?: number;
    networks: unknown[];
    setEnabled(value: boolean): void;
    connect(ssid: string): void;
  };
  ethernet: { connected: boolean };
};

export declare function useBluetooth(): {
  enabled: boolean;
  setEnabled(value: boolean): void;
  devices: unknown[];
};

export declare function useBattery(): {
  present: boolean;
  percent: number;
  charging: boolean;
  timeToEmpty?: number;
  profile: string;
  setProfile(profile: string): void;
};

export declare function useMedia(): {
  player?: string;
  title?: string;
  artist?: string;
  art?: string;
  playing: boolean;
  play(): void;
  pause(): void;
  next(): void;
  previous(): void;
};

export declare function useClipboard(): {
  history: string[];
  copy(text: string): void;
  clear(): void;
};

export declare function useScreenshot(): {
  capture(options: {
    target: "region" | "window" | "output";
    copyToClipboard?: boolean;
  }): Promise<string>;
};