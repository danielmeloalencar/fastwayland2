import { useState } from "react";
import {
  Backdrop, Overlay, Widget, useBattery, useClock, useMedia, useOutput, usePersistedState,
} from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";

// Papel de parede por monitor, persistido.
export function Wallpaper() {
  // Sem assets externos: o host só serve fw:// com CSP restritiva. O gradiente
  // é o papel de parede padrão; imagens próprias entram depois em W11-* com data: URI.
  return <div className="wallpaper wallpaper--win11" />;
}

// Widget solto no desktop: arrastável e persistido, sem código extra.
export function ClockWidget() {
  const output = useOutput();
  const [pos, setPos] = usePersistedState(`widget.clock.${output.name}`, { x: 40, y: 40 });
  const now = useClock(1000);
  return (
    <Widget position={pos} onMove={setPos}>
      <div className="clock-widget">
        <b>{now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</b>
        <span>{now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" })}</span>
      </div>
    </Widget>
  );
}

// Painel de widgets (painel "widgets").
export function WidgetsPanel() {
  const { panel, closePanel } = useDesktop();
  if (panel !== "widgets") return null;
  return (
    <Overlay onDismiss={closePanel} dim={false}>
      <Backdrop blur={50} tint="var(--mica-flyout)" radius={8} className="widgets">
        <ClockCard /><MediaCard /><SystemCard /><NotesCard />
      </Backdrop>
    </Overlay>
  );
}

function ClockCard() {
  const now = useClock(1000);
  return <div className="card"><h4>Agora</h4><b>{now.toLocaleTimeString()}</b></div>;
}

function MediaCard() {
  const m = useMedia();
  return (
    <div className="card"><h4>Mídia</h4>
      {m.title ? <><b>{m.title}</b><span>{m.artist}</span></> : <span>Nada tocando</span>}
    </div>
  );
}

function SystemCard() {
  const b = useBattery();
  return <div className="card"><h4>Sistema</h4>{b.present ? <b>{Math.round(b.percent * 100)}%</b> : <span>Sem bateria</span>}</div>;
}

function NotesCard() {
  const [text, setText] = usePersistedState("widget.notes", "");
  const [focused, setFocused] = useState(false);
  return (
    <div className="card card--notes"><h4>Notas</h4>
      <textarea value={text} onChange={(e) => setText(e.target.value)}
                onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}
                placeholder={focused ? "" : "Escreva aqui…"} />
    </div>
  );
}
