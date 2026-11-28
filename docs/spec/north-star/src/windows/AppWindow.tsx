import { useRef, useState } from "react";
import {
  useWindow, Window, TitleBar, WindowIcon, WindowTitle, WindowButton,
  ResizeHandles, Backdrop, cx, type WindowState,
} from "fast-wayland";
import { SnapLayoutsFlyout } from "../shell/Snap";

export function AppWindow() {
  const win = useWindow(); // vem do contexto criado pelo <WindowLayer>

  // - fullscreen: sem moldura
  // - decorations !== "server": o CLIENTE desenha tudo (apps GNOME/libadwaita, Chromium…).
  //   Mover/redimensionar/menu/botões do cliente funcionam via compositor + hooks do SDK.
  if (win.fullscreen || win.decorations !== "server") return <Window.Surface />;

  const fixed = win.maximized || win.tiled.left || win.tiled.right || win.tiled.top || win.tiled.bottom;
  const isDialog = win.kind === "dialog";

  return (
    <Window.Frame
      className={cx("frame", win.focused && "frame--focused", fixed && "frame--fixed")}
      radius={fixed ? 0 : 8}
      shadow={fixed ? "none" : win.focused ? "lg" : "sm"}
      enter={{ scale: 0.96, opacity: 0, duration: 140 }}
      exit={{ scale: 0.96, opacity: 0, duration: 100 }}
    >
      {/* TitleBar já inicia o mover no arrasto, alterna maximizar no duplo clique e abre o menu no clique direito */}
      <Backdrop blur={40} tint="var(--mica)" className="titlebar-bg">
        <TitleBar className="titlebar">
          <WindowIcon size={16} />
          <WindowTitle className="title" />
          {win.capabilities.minimize && !isDialog && <WindowButton action="minimize" className="cap" />}
          {win.capabilities.maximize && !isDialog && <MaximizeButton win={win} />}
          <WindowButton action="close" className="cap cap--close" />
        </TitleBar>
      </Backdrop>

      <Window.Surface />          {/* os pixels do app entram aqui */}
      <ResizeHandles thickness={6} />
    </Window.Frame>
  );
}

// Passar o mouse sobre "maximizar" abre os Snap Layouts.
function MaximizeButton({ win }: { win: WindowState }) {
  const [open, setOpen] = useState(false);
  const timer = useRef<number>();
  const enter = () => { timer.current = window.setTimeout(() => setOpen(true), 450); };
  const leave = () => { window.clearTimeout(timer.current); setOpen(false); };

  return (
    <div className="cap-wrap" onPointerEnter={enter} onPointerLeave={leave}>
      <WindowButton action={win.maximized ? "restore" : "maximize"} className="cap" />
      {open && <SnapLayoutsFlyout win={win} onPick={leave} />}
    </div>
  );
}
