import { useState } from "react";
import { Icon, Overlay, useTray, type MenuNode, type Point } from "fast-wayland";

export function Tray() {
  const items = useTray();
  const [menu, setMenu] = useState<{ nodes: MenuNode[]; at: Point } | null>(null);

  return (
    <div className="tray">
      {items.map((item) => (
        <button
          key={item.id}
          title={item.title}
          className={item.status === "needs-attention" ? "tray--attention" : undefined}
          onClick={(e) => item.activate({ x: e.clientX, y: e.clientY })}
          onAuxClick={(e) => e.button === 1 && item.secondaryActivate({ x: e.clientX, y: e.clientY })}
          onContextMenu={async (e) => {
            e.preventDefault();
            setMenu({ nodes: await item.getMenu(), at: { x: e.clientX, y: e.clientY } });
          }}
        >
          <Icon name={item.icon} size={16} />
        </button>
      ))}

      {menu && (
        <Overlay onDismiss={() => setMenu(null)} dim={false}>
          <TrayMenu nodes={menu.nodes} at={menu.at} close={() => setMenu(null)} />
        </Overlay>
      )}
    </div>
  );
}

function TrayMenu({ nodes, at, close }: { nodes: MenuNode[]; at: Point; close(): void }) {
  return (
    <ul className="menu" role="menu" style={{ left: at.x, bottom: 56 }}>
      {nodes.map((n) =>
        n.separator ? <hr key={n.id} /> : (
          <li key={n.id}>
            <button disabled={!n.enabled} onClick={() => { n.activate(); close(); }}>
              {n.checked ? "✓ " : ""}{n.label}
            </button>
          </li>
        ),
      )}
    </ul>
  );
}
