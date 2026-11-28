import { useState } from "react";
import {
  Backdrop, Glyph, Icon, Window, cx, useApp, useAudio, useBattery, useClock, useNetwork,
  useNotifications, useSharedState, useWindowDrag, useWindows, useShell, type WindowState,
} from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";
import { Tray } from "./Tray";
import { WorkspaceBar } from "./Workspaces";

export function Taskbar() {
  const { togglePanel } = useDesktop();
  return (
    <Backdrop blur={40} tint="var(--mica-taskbar)" className="taskbar">
      <div className="taskbar-center">
        <TaskbarButton glyph="start" label="Iniciar" onClick={() => togglePanel("start")} />
        <TaskbarButton glyph="search" label="Pesquisar" onClick={() => togglePanel("start")} />
        <TaskbarButton glyph="task-view" label="Visão de tarefas" onClick={() => togglePanel("overview")} />
        <TaskbarButton glyph="widgets" label="Widgets" onClick={() => togglePanel("widgets")} />
        <Tasks />
      </div>
      <div className="taskbar-right">
        <WorkspaceBar compact />
        <Tray />
        <SystemButton />
        <ClockButton />
        <ShowDesktopCorner />
      </div>
    </Backdrop>
  );
}

function TaskbarButton({ glyph, label, onClick }: { glyph: string; label: string; onClick(): void }) {
  return <button className="tb-btn" title={label} aria-label={label} onClick={onClick}><Glyph name={glyph} size={20} /></button>;
}

// Fixados + apps em execução, agrupados por appId.
function Tasks() {
  const windows = useWindows((ws) => ws.filter((w) => w.kind !== "dialog"));
  const { pinned } = useDesktop();
  const appIds = [...new Set([...pinned, ...windows.map((w) => w.appId)])];
  return <>{appIds.map((id) => <TaskGroup key={id} appId={id} windows={windows.filter((w) => w.appId === id)} />)}</>;
}

function TaskGroup({ appId, windows }: { appId: string; windows: WindowState[] }) {
  const app = useApp(appId);
  const { togglePinned } = useDesktop();
  const [peek, setPeek] = useState(false);
  const active = windows.some((w) => w.focused);

  const click = () => {
    if (windows.length === 0) return void app?.launch();
    if (windows.length === 1) {
      const [w] = windows;
      return w.minimized || !w.focused ? w.focus() : w.minimize();
    }
    setPeek(true);
  };

  return (
    <div className="task-wrap" onPointerEnter={() => windows.length > 0 && setPeek(true)} onPointerLeave={() => setPeek(false)}>
      <button
        className={cx("task", active && "task--active", windows.some((w) => w.urgent) && "task--urgent")}
        title={app?.name ?? appId}
        onClick={click}
        onAuxClick={(e) => e.button === 1 && app?.launch()}
        onContextMenu={(e) => { e.preventDefault(); togglePinned(appId); }}
      >
        <Icon name={app?.icon ?? windows[0]?.icon ?? "application-x-executable"} size={24} />
        {windows.length > 0 && <i className={cx("task-dot", active && "task-dot--active")} />}
      </button>

      {peek && windows.length > 0 && (
        <div className="task-peek">{windows.map((w) => <TaskPeek key={w.id} win={w} />)}</div>
      )}
    </div>
  );
}

// Miniatura AO VIVO da janela (buraco mirror). Pode ser arrastada para um workspace.
function TaskPeek({ win }: { win: WindowState }) {
  const drag = useWindowDrag(win);
  return (
    <div className="peek" {...drag} onClick={win.focus}>
      <header>
        <Icon name={win.icon} size={16} /><span>{win.title}</span>
        <button aria-label="Fechar" onClick={(e) => { e.stopPropagation(); win.close(); }}>×</button>
      </header>
      <Window.Preview window={win.id} className="peek-preview" />
    </div>
  );
}

function SystemButton() {
  const { togglePanel } = useDesktop();
  const net = useNetwork();
  const audio = useAudio();
  const bat = useBattery();
  return (
    <button className="tb-btn tb-system" onClick={() => togglePanel("quick")} aria-label="Configurações rápidas">
      <Glyph name={net.wifi.connected ? "wifi" : "wifi-off"} size={16} />
      <Glyph name={audio.muted || audio.volume === 0 ? "volume-mute" : "volume"} size={16} />
      {bat.present && <Glyph name={bat.charging ? "battery-charging" : "battery"} size={16} />}
    </button>
  );
}

function ClockButton() {
  const { togglePanel } = useDesktop();
  const now = useClock(1000);
  const { unread } = useNotifications();
  return (
    <button className="tb-btn tb-clock" onClick={() => togglePanel("calendar")}>
      <span>{now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</span>
      <span>{now.toLocaleDateString()}</span>
      {unread > 0 && <i className="badge">{unread}</i>}
    </button>
  );
}

// Canto "mostrar área de trabalho": minimiza tudo e restaura no segundo clique.
// useSharedState: o estado vale para TODOS os monitores.
function ShowDesktopCorner() {
  const windows = useWindows();
  const shell = useShell();
  const [restore, setRestore] = useSharedState<string[]>("show-desktop.restore", []);
  const toggle = () => {
    if (restore.length === 0) {
      const open = windows.filter((w) => !w.minimized);
      open.forEach((w) => w.minimize());
      setRestore(open.map((w) => w.id));
    } else {
      windows.filter((w) => restore.includes(w.id)).forEach((w) => w.restore());
      setRestore([]);
    }
  };
  return <button className="show-desktop" aria-label="Mostrar área de trabalho" onClick={toggle} />;
}
