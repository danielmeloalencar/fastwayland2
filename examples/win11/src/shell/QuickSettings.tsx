import {
  Backdrop, Glyph, Overlay, cx, useAudio, useBattery, useBluetooth, useBrightness,
  useMedia, useNetwork, useNotifications,
} from "fast-wayland";
import { useDesktop } from "../state/DesktopContext";

export function QuickSettings() {
  const { panel, closePanel, scheme, setScheme } = useDesktop();
  const net = useNetwork();
  const bt = useBluetooth();
  const audio = useAudio();
  const brightness = useBrightness();
  const battery = useBattery();
  const media = useMedia();
  const { doNotDisturb, setDoNotDisturb } = useNotifications();

  if (panel !== "quick") return null;

  return (
    <Overlay onDismiss={closePanel} dim={false}>
      <Backdrop blur={50} tint="var(--mica-flyout)" radius={8} className="qs">
        <div className="qs-toggles">
          <Toggle on={net.wifi.enabled} glyph="wifi" label={net.wifi.ssid ?? "Wi-Fi"} onClick={() => net.wifi.setEnabled(!net.wifi.enabled)} />
          <Toggle on={bt.enabled} glyph="bluetooth" label="Bluetooth" onClick={() => bt.setEnabled(!bt.enabled)} />
          <Toggle on={doNotDisturb} glyph="moon" label="Não perturbe" onClick={() => setDoNotDisturb(!doNotDisturb)} />
          <Toggle on={scheme === "dark"} glyph="theme" label="Tema escuro" onClick={() => setScheme(scheme === "dark" ? "light" : "dark")} />
        </div>

        <label className="slider"><Glyph name="sun" size={16} />
          <input type="range" min={0} max={1} step={0.01} disabled={!brightness.available}
                 value={brightness.value} onChange={(e) => brightness.setValue(+e.target.value)} />
        </label>
        <label className="slider"><Glyph name={audio.muted ? "volume-mute" : "volume"} size={16} />
          <input type="range" min={0} max={1} step={0.01}
                 value={audio.volume} onChange={(e) => audio.setVolume(+e.target.value)} />
        </label>

        {media.title && (
          <div className="media">
            <b>{media.title}</b><span>{media.artist}</span>
            <div><button onClick={media.previous}>⏮</button>
              <button onClick={media.playing ? media.pause : media.play}>{media.playing ? "⏸" : "▶"}</button>
              <button onClick={media.next}>⏭</button></div>
          </div>
        )}

        {battery.present && <footer>{Math.round(battery.percent * 100)}% {battery.charging ? "· carregando" : ""}</footer>}
      </Backdrop>
    </Overlay>
  );
}

function Toggle({ on, glyph, label, onClick }: { on: boolean; glyph: string; label: string; onClick(): void }) {
  return <button className={cx("toggle", on && "toggle--on")} onClick={onClick}><Glyph name={glyph} size={18} /><span>{label}</span></button>;
}
