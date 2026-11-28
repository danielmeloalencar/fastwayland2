import { useState } from "react";
import { Overlay, useClock, useSession, useWorkspaces } from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";
import { WorkspaceCard } from "./Workspaces";

// Renderizada dentro de <Lock>: só existe no plano de bloqueio (ext-session-lock).
export function LockScreen() {
  const session = useSession();
  const now = useClock(1000);
  const [pw, setPw] = useState("");
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState(false);

  async function submit() {
    setBusy(true);
    const ok = await session.unlock(pw);   // PAM no Rust
    setBusy(false);
    if (!ok) { setWrong(true); setPw(""); }
  }

  return (
    <div className="lock">
      <h1>{now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</h1>
      <p>{session.user.fullName}</p>
      <input
        type="password" autoFocus disabled={busy} value={pw} placeholder="Senha"
        onChange={(e) => { setWrong(false); setPw(e.target.value); }}
        onKeyDown={(e) => e.key === "Enter" && submit()}
      />
      {wrong && <span className="err">Senha incorreta</span>}
    </div>
  );
}

// Visão de tarefas: reaproveita WindowLayer em escala, sem layout novo.
export function Overview() {
  const { panel, closePanel } = useDesktop();
  const workspaces = useWorkspaces();
  if (panel !== "overview") return null;
  return (
    <Overlay onDismiss={closePanel}>
      <div className="overview">
        {workspaces.map((ws) => <WorkspaceCard key={ws.id} ws={ws} />)}
      </div>
    </Overlay>
  );
}

// Menu de janela: aberto por `show_window_menu` de apps CSD ou clique direito na moldura SSD.
export function WindowMenu() {
  const { windowMenu, closeWindowMenu } = useDesktop();
  if (!windowMenu) return null;
  const { window: w, point } = windowMenu;
  const act = (fn: () => void) => () => { closeWindowMenu(); fn(); };

  return (
    <Overlay onDismiss={closeWindowMenu} dim={false}>
      <ul className="menu" role="menu" style={{ left: point.x, top: point.y }}>
          <li><button disabled={!w.maximized && !w.minimized} onClick={act(w.restore)}>Restaurar</button></li>
          <li><button onClick={act(w.startMove)}>Mover</button></li>
          <li><button disabled={!w.capabilities.maximize} onClick={act(() => w.startResize("bottom-right"))}>Tamanho</button></li>
          <li><button disabled={!w.capabilities.minimize} onClick={act(w.minimize)}>Minimizar</button></li>
          <li><button disabled={!w.capabilities.maximize} onClick={act(w.toggleMaximize)}>
            {w.maximized ? "Restaurar tamanho" : "Maximizar"}</button></li>
          <li><button disabled={!w.capabilities.fullscreen} onClick={act(w.toggleFullscreen)}>Tela cheia</button></li>
          <li><button onClick={act(() => w.setAlwaysOnTop(!w.alwaysOnTop))}>
            {w.alwaysOnTop ? "Não manter no topo" : "Manter no topo"}</button></li>
          <hr />
          <li><button onClick={act(w.close)}>Fechar</button></li>
      </ul>
    </Overlay>
  );
}
