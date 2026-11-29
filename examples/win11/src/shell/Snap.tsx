import { useRef, useState } from "react";
import { Layer, useOutput, useWindowGrab, useWorkArea, type WindowState } from "fast-wayland";
import { resolveZone, snapLayouts, zoneAt, zoneById, type SnapTarget } from "fast-wayland/snap";

const GAP = 0;

// Aplica uma zona a uma janela (SSD ou CSD). `tiled` faz apps GTK removerem sombras e cantos.
export function useSnapActions() {
  const area = useWorkArea();
  return {
    toZone(win: WindowState, zoneId: string) {
      const z = zoneById(zoneId);
      win.setGeometry(resolveZone(z, area, GAP), { tiled: z.tiled });
    },
    maximize: (win: WindowState) => win.toggleMaximize(),
  };
}

// Preview durante o arrasto. Funciona para qualquer janela, inclusive CSD:
// o compositor emite o grab quando o cliente chama xdg_toplevel.move.
export function SnapAssist() {
  const area = useWorkArea();
  const output = useOutput();
  const [target, setTarget] = useState<SnapTarget>(null);
  const last = useRef<SnapTarget>(null);

  const set = (t: SnapTarget) => { last.current = t; setTarget(t); };

  useWindowGrab({
    onMove: (e) => {
      if (e.kind !== "move" || e.outputId !== output.id) return;
      set(zoneAt(e.pointer, area));
    },
    onEnd: (e) => {
      const t = last.current;
      set(null);
      if (e.kind !== "move" || e.cancelled || !t || e.outputId !== output.id) return;
      if (t.kind === "maximize") e.window.toggleMaximize();
      else e.window.setGeometry(resolveZone(t.zone, area, GAP), { tiled: t.zone.tiled });
    },
  });

  if (!target) return null;
  const rect = target.kind === "maximize" ? area : resolveZone(target.zone, area, GAP);
  return (
    <Layer position="fill" passthrough>
      <div className="snap-preview" style={{ left: rect.x, top: rect.y, width: rect.width, height: rect.height }} />
    </Layer>
  );
}

// Flyout de "Snap Layouts" mostrado ao passar o mouse sobre o botão maximizar.
export function SnapLayoutsFlyout({ win, onPick }: { win: WindowState; onPick(): void }) {
  const { toZone } = useSnapActions();
  return (
    <div className="snap-flyout" role="menu">
      {snapLayouts.map((layout) => (
        <div key={layout.id} className="snap-layout">
          {layout.zones.map((z) => (
            <button
              key={z.id}
              className="snap-zone"
              aria-label={z.id}
              style={{
                left: `${z.frac.x * 100}%`, top: `${z.frac.y * 100}%`,
                width: `${z.frac.width * 100}%`, height: `${z.frac.height * 100}%`,
              }}
              onClick={() => { toZone(win, z.id); onPick(); }}
            />
          ))}
        </div>
      ))}
    </div>
  );
}
