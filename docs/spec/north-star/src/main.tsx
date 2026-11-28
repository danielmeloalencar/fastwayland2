import { Shell } from "fast-wayland";
import desktop from "./desktop.config";
import { DesktopProvider } from "./state/DesktopContext";
import { NorthStarDesktop } from "./Desktop";
import "./theme.css";

// Uma página por monitor: cada uma monta esta mesma árvore.
// fw dev  → compositor aninhado numa janela, com HMR
// fw run  → sessão real no TTY
Shell.mount(
  <DesktopProvider>
    <NorthStarDesktop />
  </DesktopProvider>,
  desktop,
);
