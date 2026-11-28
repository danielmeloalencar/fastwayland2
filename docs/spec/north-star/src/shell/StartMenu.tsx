import { useState } from "react";
import { Backdrop, Icon, Overlay, useApp, useApps, useRecentApps, useSession, type App } from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";

export function StartMenu() {
  const { panel, closePanel, pinned } = useDesktop();
  const [q, setQ] = useState("");
  const results = useApps({ query: q, limit: 12 });
  const all = useApps();
  const recent = useRecentApps(6);
  const session = useSession();

  if (panel !== "start") return null;
  const close = () => { setQ(""); closePanel(); };
  const run = (app: App) => { app.launch(); close(); };

  return (
    <Overlay onDismiss={close} dim={false}>
      <Backdrop blur={50} tint="var(--mica-flyout)" radius={8} className="start">
        <input
          autoFocus
          className="search"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && results[0] && run(results[0])}
          placeholder="Pesquisar aplicativos…"
        />

        {q ? (
          <ul className="list">
            {results.map((app) => <AppRow key={app.id} app={app} onRun={run} />)}
          </ul>
        ) : (
          <>
            <h3>Fixados</h3>
            <div className="grid">{pinned.map((id) => <PinnedApp key={id} id={id} onRun={run} />)}</div>
            <h3>Recomendados</h3>
            <ul className="list list--two">{recent.map((app) => <AppRow key={app.id} app={app} onRun={run} />)}</ul>
            <h3>Todos os aplicativos</h3>
            <ul className="list list--scroll">{all.map((app) => <AppRow key={app.id} app={app} onRun={run} />)}</ul>
          </>
        )}

        <footer>
          <span>{session.user.fullName}</span>
          <div className="power">
            <button onClick={() => { close(); session.lock(); }}>Bloquear</button>
            <button onClick={() => session.suspend()}>Suspender</button>
            <button onClick={() => session.logout()}>Sair</button>
            <button onClick={() => session.reboot()}>Reiniciar</button>
            <button onClick={() => session.powerOff()}>Desligar</button>
          </div>
        </footer>
      </Backdrop>
    </Overlay>
  );
}

function PinnedApp({ id, onRun }: { id: string; onRun(a: App): void }) {
  const app = useApp(id);
  if (!app) return null;
  return <button className="tile" onClick={() => onRun(app)}><Icon name={app.icon} size={32} /><span>{app.name}</span></button>;
}

function AppRow({ app, onRun }: { app: App; onRun(a: App): void }) {
  return <li><button onClick={() => onRun(app)}><Icon name={app.icon} size={24} /> {app.name}</button></li>;
}
