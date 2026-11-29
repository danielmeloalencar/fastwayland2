import { Outputs, Desktop, Layer, Lock, WindowLayer } from "fast-wayland";
import { floating, tiling } from "fast-wayland/layouts";
import { useDesktop } from "./state/DesktopContext";
import { AppWindow } from "./windows/AppWindow";
import { Taskbar } from "./shell/Taskbar";
import { SnapAssist } from "./shell/Snap";
import { Wallpaper, ClockWidget, WidgetsPanel } from "./shell/Widgets";
import { StartMenu } from "./shell/StartMenu";
import { QuickSettings } from "./shell/QuickSettings";
import { CalendarFlyout, Toasts } from "./shell/Notifications";
import { LockScreen, Overview, WindowMenu } from "./shell/Overlays";
import { Shortcuts } from "./shell/Shortcuts";

export function NorthStarDesktop() {
  const { layout } = useDesktop();

  return (
    <>
      <Shortcuts />

      <Outputs>
        {/* fundo: papel de parede e widgets soltos */}
        <Desktop onDropFiles={(files) => console.log("soltou no desktop", files)}>
          <Wallpaper />
          <ClockWidget />
        </Desktop>

        {/* as janelas do workspace ativo deste monitor, cada uma decorada por <AppWindow/> */}
        <WindowLayer
          layout={layout === "tiling" ? tiling({ gaps: 8 }) : floating()}
          decoration={AppWindow}
        />

        {/* pré-visualização de snap durante o arrasto (SSD e CSD) */}
        <SnapAssist />

        {/* reserva 48px: janelas maximizadas e o snap não passam por baixo */}
        <Layer position="bottom" exclusiveZone={48} keyboard="none">
          <Taskbar />
        </Layer>

        {/* painéis: renderizam null quando fechados */}
        <StartMenu />
        <QuickSettings />
        <CalendarFlyout />
        <WidgetsPanel />
        <Overview />
        <WindowMenu />

        {/* avisos temporários, sem capturar o resto da tela */}
        <Layer position="top" keyboard="none"><Toasts /></Layer>

        {/* só existe no plano de bloqueio (ext-session-lock) enquanto travado */}
        <Lock><LockScreen /></Lock>
      </Outputs>
    </>
  );
}
