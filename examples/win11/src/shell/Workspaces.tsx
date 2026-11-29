import {
  WindowLayer, cx, useActiveWorkspace, useShell, useWindowDrop, useWindows, useWorkspaces,
  type Workspace,
} from "fast-wayland";

// Barra compacta (na taskbar) e cartões grandes (no Overview) usam o mesmo botão.
export function WorkspaceBar({ compact }: { compact?: boolean }) {
  const workspaces = useWorkspaces();
  const shell = useShell();
  return (
    <div className={cx("wsbar", compact && "wsbar--compact")}>
      {workspaces.map((ws) => <WorkspaceButton key={ws.id} ws={ws} />)}
      <button className="ws-add" aria-label="Novo workspace" onClick={() => shell.workspaces.add()}>+</button>
    </div>
  );
}

function WorkspaceButton({ ws }: { ws: Workspace }) {
  const active = useActiveWorkspace();
  const count = useWindows((all) => all.filter((w) => w.workspaceId === ws.id)).length;
  const drop = useWindowDrop((win) => win.moveToWorkspace(ws.id));   // arrastar miniatura → workspace
  return (
    <button className={cx("ws", ws.id === active.id && "ws--active")} onClick={ws.focus} {...drop}>
      {ws.name ?? ws.index}
      {count > 0 && <i className="ws-count">{count}</i>}
    </button>
  );
}

// Cartão do Overview: janelas do workspace ao vivo, em escala (modo mirror do WindowLayer).
export function WorkspaceCard({ ws }: { ws: Workspace }) {
  const active = useActiveWorkspace();
  const drop = useWindowDrop((win) => win.moveToWorkspace(ws.id));
  return (
    <div className={cx("overview-ws", ws.id === active.id && "overview-ws--active")} onClick={ws.focus} {...drop}>
      <WindowLayer workspace={ws.id} scale={0.18} interactive={false} />
      <span>{ws.name ?? ws.index}</span>
    </div>
  );
}
