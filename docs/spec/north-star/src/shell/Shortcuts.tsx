import { useKeybind, useSession, useShell, useScreenshot, useOutputs } from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";
import { useSnapActions } from "./Snap";

// Registrados no COMPOSITOR: funcionam com qualquer app focado e mesmo se a página do shell travar.
export function Shortcuts() {
  const shell = useShell();
  const session = useSession();
  const outputs = useOutputs();
  const { capture } = useScreenshot();
  const snap = useSnapActions();
  const { togglePanel, closePanel, layout, setLayout } = useDesktop();

  const active = () => shell.activeWindow;

  useKeybind("Super", () => togglePanel("start"));                 // Super sozinho: dispara na soltura
  useKeybind("Super+A", () => togglePanel("quick"));
  useKeybind("Super+N", () => togglePanel("calendar"));
  useKeybind("Super+W", () => togglePanel("widgets"));
  useKeybind("Super+Tab", () => togglePanel("overview"));
  useKeybind("Super+Return", () => shell.launch("x-terminal-emulator"));
  useKeybind("Super+E", () => shell.launch("org.gnome.Nautilus"));
  useKeybind("Super+L", () => session.lock());
  useKeybind("Super+T", () => setLayout(layout === "tiling" ? "floating" : "tiling"));
  useKeybind("Alt+Tab", () => shell.focusNext());
  useKeybind("Alt+Shift+Tab", () => shell.focusPrev());
  useKeybind("Alt+F4", () => active()?.close());
  useKeybind("Print", () => capture({ target: "region", copyToClipboard: true }));
  useKeybind("Escape", closePanel);

  // Snap por teclado
  useKeybind("Super+Left",  () => { const w = active(); if (w) snap.toZone(w, "halves/left"); });
  useKeybind("Super+Right", () => { const w = active(); if (w) snap.toZone(w, "halves/right"); });
  useKeybind("Super+Up",    () => { const w = active(); if (w) snap.maximize(w); });
  useKeybind("Super+Down",  () => { const w = active(); if (w) (w.maximized ? w.restore() : w.minimize()); });

  // Workspaces e monitores
  useKeybind("Super+1..9", (n) => shell.workspaces.nth(n).focus());
  useKeybind("Super+Shift+1..9", (n) => active()?.moveToWorkspace(shell.workspaces.nth(n).id));
  useKeybind("Super+Ctrl+Left",  () => shell.workspaces.prev().focus());
  useKeybind("Super+Ctrl+Right", () => shell.workspaces.next().focus());
  useKeybind("Super+Shift+Left", () => {
    const w = active(); if (!w) return;
    const i = outputs.findIndex((o) => o.id === w.outputId);
    w.moveToOutput(outputs[(i + outputs.length - 1) % outputs.length].id);
  });
  useKeybind("Super+Shift+Right", () => {
    const w = active(); if (!w) return;
    const i = outputs.findIndex((o) => o.id === w.outputId);
    w.moveToOutput(outputs[(i + 1) % outputs.length].id);
  });

  return null;
}
