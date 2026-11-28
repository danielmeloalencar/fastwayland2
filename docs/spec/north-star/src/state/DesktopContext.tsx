import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import {
  usePersistedState, useSystemAppearance, useWindowMenuRequests,
  type Point, type WindowState,
} from "fast-wayland";

export type Panel = "start" | "quick" | "calendar" | "widgets" | "overview";
export type LayoutMode = "floating" | "tiling";
export type Scheme = "light" | "dark";

export interface DesktopCtx {
  scheme: Scheme;            setScheme(s: Scheme): void;
  layout: LayoutMode;        setLayout(l: LayoutMode): void;
  pinned: string[];          togglePinned(appId: string): void;
  panel: Panel | null;       openPanel(p: Panel): void; togglePanel(p: Panel): void; closePanel(): void;
  windowMenu: { window: WindowState; point: Point } | null; closeWindowMenu(): void;
}

const Ctx = createContext<DesktopCtx | null>(null);

export function DesktopProvider({ children }: { children: ReactNode }) {
  // Esquema claro/escuro do SISTEMA: propaga para GTK/libadwaita, Qt e X11.
  const { colorScheme, setColorScheme } = useSystemAppearance();

  // Persistido em disco pelo compositor e sincronizado entre todos os monitores.
  const [layout, setLayout] = usePersistedState<LayoutMode>("layout", "floating");
  const [pinned, setPinned] = usePersistedState<string[]>("pinned", [
    "org.gnome.Nautilus", "firefox-esr", "org.gnome.TextEditor",
  ]);

  // useState do React é POR MONITOR: o menu iniciar abre no monitor focado.
  const [panel, setPanel] = useState<Panel | null>(null);
  const [windowMenu, setWindowMenu] = useState<DesktopCtx["windowMenu"]>(null);

  // `show_window_menu` de apps CSD e clique direito nas molduras SSD chegam aqui.
  useWindowMenuRequests((window, point) => setWindowMenu({ window, point }));

  useEffect(() => { document.documentElement.dataset.scheme = colorScheme; }, [colorScheme]);

  const value = useMemo<DesktopCtx>(() => ({
    scheme: colorScheme, setScheme: setColorScheme,
    layout, setLayout,
    pinned,
    togglePinned: (id) => setPinned((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id])),
    panel,
    openPanel: setPanel,
    togglePanel: (p) => setPanel((cur) => (cur === p ? null : p)),
    closePanel: () => setPanel(null),
    windowMenu,
    closeWindowMenu: () => setWindowMenu(null),
  }), [colorScheme, layout, pinned, panel, windowMenu]);

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useDesktop(): DesktopCtx {
  const v = useContext(Ctx);
  if (!v) throw new Error("useDesktop fora de <DesktopProvider>");
  return v;
}
