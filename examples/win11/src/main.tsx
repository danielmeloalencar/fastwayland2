import { useEffect } from "react";
import { Shell, useWindows } from "fast-wayland";
import desktop from "./desktop.config";
import { DesktopProvider } from "./state/DesktopContext";
import { NorthStarDesktop } from "./Desktop";
import "./theme.css";

// Observa o snapshot recebido pelo SDK: o título só muda quando o React montou
// e o store tem as janelas que a taskbar lista.
function TitleProbe() {
  const count = useWindows().length;
  useEffect(() => {
    const timer = window.setTimeout(() => {
      document.title = `fast-wayland win11-style ready windows=${count}`;
    }, 500);
    return () => window.clearTimeout(timer);
  }, [count]);
  return null;
}

// Uma página por monitor: cada uma monta esta mesma árvore.
// O bundle fw:// é gerado por `pnpm --filter @fast-wayland/win11 build`;
// `fw dev`/`fw run` (M7) servirão este bundle no compositor aninhado/real.
Shell.mount(
  <DesktopProvider>
    <TitleProbe />
    <NorthStarDesktop />
  </DesktopProvider>,
  desktop,
);


