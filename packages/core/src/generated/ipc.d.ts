// Gerado por `cargo run -p fw-ipc --bin generate_types`.
// Não editar à mão: scripts/check.sh falha se divergir do Rust.

export type Point = { x: number, y: number, };

export type Rect = { x: number, y: number, width: number, height: number, };

export type Insets = { top: number, right: number, bottom: number, left: number, };

export type Tiled = { left: boolean, right: boolean, top: boolean, bottom: boolean, };

export type Constraints = { min_width: number, min_height: number, max_width: number | null, max_height: number | null, };

export type Capabilities = { minimize: boolean, maximize: boolean, fullscreen: boolean, window_menu: boolean, };

export type WindowKind = "toplevel" | "dialog" | "x11";

export type DecorationMode = "server" | "client" | "none";

export type WindowSnapshot = { id: string, appId: string, title: string, icon: string, pid: number, kind: WindowKind, parentId: string | null, modal: boolean, workspaceId: string, outputId: string, geometry: Rect, bufferInsets: Insets, restoreGeometry: Rect | null, constraints: Constraints, focused: boolean, minimized: boolean, maximized: boolean, fullscreen: boolean, floating: boolean, urgent: boolean, alwaysOnTop: boolean, tiled: Tiled, decorations: DecorationMode, capabilities: Capabilities, };

export type WorkspaceSnapshot = { id: string, index: number, name: string | null, output_id: string, active: boolean, };

export type OutputSnapshot = { id: string, name: string, x: number, y: number, width: number, height: number, scale: number, focused: boolean, primary: boolean, };

export type SessionSnapshot = { locked: boolean, user: string, idle: boolean, };

export type Snapshot = { version: number, output_id: string, work_area: Rect, windows: Array<WindowSnapshot>, workspaces: Array<WorkspaceSnapshot>, outputs: Array<OutputSnapshot>, session: SessionSnapshot, };

export type Patch = { "slice": "windows", windows: Array<WindowSnapshot>, } | { "slice": "workspaces", workspaces: Array<WorkspaceSnapshot>, } | { "slice": "outputs", outputs: Array<OutputSnapshot>, } | { "slice": "session", session: SessionSnapshot, };

export type Edge = "top" | "bottom" | "left" | "right" | "top-left" | "top-right" | "bottom-left" | "bottom-right";

export type Command = { "type": "setGeometry", serial: number, window: string, rect: Rect, } | { "type": "ack", serial: number, } | { "type": "focus", window: string, } | { "type": "raise", window: string, } | { "type": "close", window: string, } | { "type": "minimize", window: string, } | { "type": "toggleMaximize", window: string, } | { "type": "toggleFullscreen", window: string, } | { "type": "startMove", window: string, } | { "type": "startResize", window: string, edge: Edge, } | { "type": "showMenu", window: string, at: Point, } | { "type": "moveToWorkspace", window: string, workspace: string, } | { "type": "moveToOutput", window: string, output: string, } | { "type": "setAlwaysOnTop", window: string, value: boolean, };

export type GrabKind = "move" | "resize";

/**
 * Fase de um grab iniciado pelo cliente (`xdg_toplevel.move/resize`).
 * O JS usa `start` para preparar snap/preview, `move` durante o arrasto e
 * `end` (ou `cancelled`) para decidir o encaixe final.
 */
export type GrabPhase = "start" | "move" | "end";

export type WindowRequest = { "kind": "minimize" } | { "kind": "maximize" } | { "kind": "unmaximize" } | { "kind": "fullscreen" } | { "kind": "unfullscreen" } | { "kind": "move" } | { "kind": "resize" } | { "kind": "activate" };

export type Event = { "event": "grab", window: string, kind: GrabKind, edge: Edge | null, pointer: Point, output_id: string, cancelled: boolean, phase: GrabPhase, } | { "event": "windowMenu", window: string, at: Point, } | { "event": "windowRequest", window: string, request: WindowRequest, } | { "event": "keybind", combo: string, n: number | null, } | { "event": "hotplug", output: string, connected: boolean, };

export type Holes = { output_id: string, regions: Array<Rect>, mirror: Array<Rect>, };

export type ShellMessage = { "type": "snapshot" } & Snapshot | { "type": "patch" } & Patch | { "type": "command", id: number, command: Command, } | { "type": "event" } & Event | { "type": "holes" } & Holes | { "type": "ack", id: number, ok: boolean, error: string | null, };
