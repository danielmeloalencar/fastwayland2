import { Backdrop, Icon, Overlay, useNotifications, useOutput, type Notification } from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";

// Toasts: só no monitor principal; respeita "Não perturbe" (o serviço já filtra `popups`).
export function Toasts() {
  const { popups, dismiss } = useNotifications();
  const output = useOutput();
  if (!output.primary) return null;
  return (
    <div className="toasts">
      {popups.map((n) => <Card key={n.id} n={n} onClose={() => dismiss(n.id)} />)}
    </div>
  );
}

// Central de notificações + calendário (painel "calendar").
export function CalendarFlyout() {
  const { panel, closePanel } = useDesktop();
  const { all, dismiss, clear } = useNotifications();
  if (panel !== "calendar") return null;
  return (
    <Overlay onDismiss={closePanel} dim={false}>
      <Backdrop blur={50} tint="var(--mica-flyout)" radius={8} className="calendar-flyout">
        <section className="notif-list">
          <header><b>Notificações</b><button onClick={clear}>Limpar tudo</button></header>
          {all.length === 0 && <p className="empty">Nenhuma notificação</p>}
          {all.map((n) => <Card key={n.id} n={n} onClose={() => dismiss(n.id)} />)}
        </section>
        <MonthGrid />
      </Backdrop>
    </Overlay>
  );
}

function Card({ n, onClose }: { n: Notification; onClose(): void }) {
  return (
    <div className={`notif notif--${n.urgency}`} onClick={() => { n.invokeDefault(); onClose(); }}>
      <Icon name={n.appIcon} size={20} />
      <div>
        <small>{n.appName}</small>
        <b>{n.summary}</b>
        <p>{n.body}</p>
        <div className="notif-actions">
          {n.actions.map((a) => (
            <button key={a.key} onClick={(e) => { e.stopPropagation(); a.invoke(); onClose(); }}>{a.label}</button>
          ))}
        </div>
      </div>
      <button aria-label="Descartar" onClick={(e) => { e.stopPropagation(); onClose(); }}>×</button>
    </div>
  );
}

function MonthGrid() {
  const today = new Date();
  const first = new Date(today.getFullYear(), today.getMonth(), 1);
  const days = new Date(today.getFullYear(), today.getMonth() + 1, 0).getDate();
  const cells = [...Array(first.getDay()).fill(null), ...Array.from({ length: days }, (_, i) => i + 1)];
  return (
    <section className="month">
      <header>{today.toLocaleDateString([], { month: "long", year: "numeric" })}</header>
      <div className="month-grid">
        {cells.map((d, i) => <span key={i} className={d === today.getDate() ? "today" : undefined}>{d}</span>)}
      </div>
    </section>
  );
}
