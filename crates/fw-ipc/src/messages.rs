//! Mensagens do IPC v1 e suas declarações TypeScript (via `ts-rs`).
//!
//! O enum `ShellMessage` é a fonte única de verdade: o gerador
//! `generate_types` escreve `packages/core/src/generated/ipc.d.ts` a partir
//! destes tipos, e `scripts/check.sh` falha se o arquivo divergir.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const IPC_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Tiled {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Constraints {
    pub min_width: f64,
    pub min_height: f64,
    pub max_width: Option<f64>,
    pub max_height: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Capabilities {
    pub minimize: bool,
    pub maximize: bool,
    pub fullscreen: bool,
    pub window_menu: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WindowKind {
    Toplevel,
    Dialog,
    X11,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DecorationMode {
    Server,
    Client,
    None,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WindowSnapshot {
    pub id: String,
    pub app_id: String,
    pub title: String,
    pub icon: String,
    #[ts(type = "number")]
    pub pid: u64,
    pub kind: WindowKind,
    pub parent_id: Option<String>,
    pub modal: bool,
    pub workspace_id: String,
    pub output_id: String,
    pub geometry: Rect,
    pub buffer_insets: Insets,
    pub restore_geometry: Option<Rect>,
    pub constraints: Constraints,
    pub focused: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub floating: bool,
    pub urgent: bool,
    pub always_on_top: bool,
    pub tiled: Tiled,
    pub decorations: DecorationMode,
    pub capabilities: Capabilities,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct WorkspaceSnapshot {
    pub id: String,
    pub index: u32,
    pub name: Option<String>,
    pub output_id: String,
    pub active: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct OutputSnapshot {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    pub focused: bool,
    pub primary: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct SessionSnapshot {
    pub locked: bool,
    pub user: String,
    pub idle: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Snapshot {
    pub version: u32,
    pub output_id: String,
    pub work_area: Rect,
    pub windows: Vec<WindowSnapshot>,
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub outputs: Vec<OutputSnapshot>,
    pub session: SessionSnapshot,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(tag = "slice", rename_all = "camelCase")]
#[ts(export)]
pub enum Patch {
    Windows { windows: Vec<WindowSnapshot> },
    Workspaces { workspaces: Vec<WorkspaceSnapshot> },
    Outputs { outputs: Vec<OutputSnapshot> },
    Session { session: SessionSnapshot },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum Command {
    SetGeometry {
        #[ts(type = "number")]
        serial: u64,
        window: String,
        rect: Rect,
    },
    Ack {
        #[ts(type = "number")]
        serial: u64,
    },
    Focus {
        window: String,
    },
    Raise {
        window: String,
    },
    Close {
        window: String,
    },
    Minimize {
        window: String,
    },
    ToggleMaximize {
        window: String,
    },
    ToggleFullscreen {
        window: String,
    },
    StartMove {
        window: String,
    },
    StartResize {
        window: String,
        edge: Edge,
    },
    ShowMenu {
        window: String,
        at: Point,
    },
    MoveToWorkspace {
        window: String,
        workspace: String,
    },
    MoveToOutput {
        window: String,
        output: String,
    },
    SetAlwaysOnTop {
        window: String,
        value: bool,
    },
    /// Confirmação do shell de que a moldura já foi escondida no DOM após
    /// `GrabPhase::Snapshot` num resize com decoração do servidor. O
    /// compositor captura o fundo limpo no commit seguinte e responde com
    /// `GrabPhase::Resume`.
    GrabHidden {
        window: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum GrabKind {
    Move,
    Resize,
}

/// Fase de um grab iniciado pelo cliente (`xdg_toplevel.move/resize`).
/// O JS usa `start` para preparar snap/preview, `move` durante o arrasto e
/// `end` (ou `cancelled`) para decidir o encaixe final.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum GrabPhase {
    #[default]
    Start,
    /// O compositor já copiou a moldura e o SDK pode escondê-la no DOM.
    Snapshot,
    /// O compositor já capturou o fundo limpo (página sem a moldura). Só no
    /// resize: o SDK mostra a moldura de novo e o compositor volta a desenhá-la
    /// ao vivo no commit seguinte.
    Resume,
    Move,
    End,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum WindowRequest {
    Minimize,
    Maximize,
    Unmaximize,
    Fullscreen,
    Unfullscreen,
    Move,
    Resize,
    Activate,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(tag = "event", rename_all = "camelCase")]
#[ts(export)]
pub enum Event {
    Grab {
        window: String,
        kind: GrabKind,
        edge: Option<Edge>,
        pointer: Point,
        output_id: String,
        cancelled: bool,
        #[serde(default)]
        phase: GrabPhase,
    },
    /// A moldura foi copiada; o SDK pode esconder a janela no DOM sem perder
    /// a decoração durante minimize/restore.
    FrameCaptured {
        window: String,
    },
    WindowMenu {
        window: String,
        at: Point,
    },
    WindowRequest {
        window: String,
        request: WindowRequest,
    },
    Keybind {
        combo: String,
        n: Option<u32>,
    },
    Hotplug {
        output: String,
        connected: bool,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Holes {
    pub output_id: String,
    pub regions: Vec<Rect>,
    pub mirror: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ShellRegionKind {
    Background,
    Frame,
    Overlay,
}

/// Recorte estável da página WebKit, em coordenadas locais do output.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ShellRegion {
    pub id: String,
    pub kind: ShellRegionKind,
    pub rect: Rect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(default)]
    pub passthrough: bool,
    /// Captura input sem pintar o retângulo no plano superior. Usado pelo
    /// backdrop fullscreen de um Overlay; os cartões têm regiões próprias.
    #[serde(default)]
    pub hit_only: bool,
    /// Raio lógico dos cantos externos de uma moldura. O compositor aplica o
    /// mesmo contorno aos cantos do cliente que tocam a borda externa.
    #[serde(default)]
    pub radius: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ShellRegions {
    pub output_id: String,
    pub regions: Vec<ShellRegion>,
    /// Área útil calculada pela política do desktop (ex.: taskbar reserva 48px).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_area: Option<Rect>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ShellMessage {
    Snapshot(Snapshot),
    Patch(Patch),
    Command {
        #[ts(type = "number")]
        id: u64,
        command: Command,
    },
    Event(Event),
    Holes(Holes),
    Regions(ShellRegions),
    Ack {
        #[ts(type = "number")]
        id: u64,
        ok: bool,
        error: Option<String>,
    },
}

pub fn encode(message: &ShellMessage) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(message)
}

pub fn decode(packet: &[u8]) -> Result<ShellMessage, serde_json::Error> {
    serde_json::from_slice(packet)
}

/// Tipos exportados ao TypeScript, em ordem estável (usada pelo gerador).
pub const TS_TYPES: &[fn() -> Result<String, ts_rs::ExportError>] = &[
    <Point as TS>::export_to_string,
    <Rect as TS>::export_to_string,
    <Insets as TS>::export_to_string,
    <Tiled as TS>::export_to_string,
    <Constraints as TS>::export_to_string,
    <Capabilities as TS>::export_to_string,
    <WindowKind as TS>::export_to_string,
    <DecorationMode as TS>::export_to_string,
    <WindowSnapshot as TS>::export_to_string,
    <WorkspaceSnapshot as TS>::export_to_string,
    <OutputSnapshot as TS>::export_to_string,
    <SessionSnapshot as TS>::export_to_string,
    <Snapshot as TS>::export_to_string,
    <Patch as TS>::export_to_string,
    <Edge as TS>::export_to_string,
    <Command as TS>::export_to_string,
    <GrabKind as TS>::export_to_string,
    <GrabPhase as TS>::export_to_string,
    <WindowRequest as TS>::export_to_string,
    <Event as TS>::export_to_string,
    <Holes as TS>::export_to_string,
    <ShellRegionKind as TS>::export_to_string,
    <ShellRegion as TS>::export_to_string,
    <ShellRegions as TS>::export_to_string,
    <ShellMessage as TS>::export_to_string,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(message: &ShellMessage) {
        let bytes = encode(message).unwrap_or_else(|error| panic!("{error}"));
        let decoded = decode(&bytes).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(decoded, *message);
    }

    #[test]
    fn roundtrips_snapshot_patch_and_holes() {
        roundtrip(&ShellMessage::Snapshot(Snapshot {
            version: IPC_VERSION,
            output_id: "output-0".into(),
            work_area: Rect {
                x: 0.0,
                y: 28.0,
                width: 1280.0,
                height: 772.0,
            },
            windows: vec![WindowSnapshot {
                id: "w1".into(),
                app_id: "org.gnome.TextEditor".into(),
                title: "Editor".into(),
                icon: "text-editor".into(),
                pid: 42,
                kind: WindowKind::Toplevel,
                parent_id: None,
                modal: false,
                workspace_id: "ws1".into(),
                output_id: "output-0".into(),
                geometry: Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 300.0,
                    height: 200.0,
                },
                buffer_insets: Insets {
                    top: 12.0,
                    right: 12.0,
                    bottom: 12.0,
                    left: 12.0,
                },
                restore_geometry: None,
                constraints: Constraints::default(),
                focused: true,
                minimized: false,
                maximized: false,
                fullscreen: false,
                floating: true,
                urgent: false,
                always_on_top: false,
                tiled: Tiled::default(),
                decorations: DecorationMode::Client,
                capabilities: Capabilities::default(),
            }],
            workspaces: vec![],
            outputs: vec![],
            session: SessionSnapshot {
                locked: false,
                user: "daniel".into(),
                idle: false,
            },
        }));
        roundtrip(&ShellMessage::Patch(Patch::Session {
            session: SessionSnapshot {
                locked: true,
                user: "daniel".into(),
                idle: false,
            },
        }));
        roundtrip(&ShellMessage::Holes(Holes {
            output_id: "output-0".into(),
            regions: vec![Rect {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            }],
            mirror: vec![],
        }));
        roundtrip(&ShellMessage::Regions(ShellRegions {
            output_id: "output-0".into(),
            regions: vec![
                ShellRegion {
                    id: "background:output-0".into(),
                    kind: ShellRegionKind::Background,
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 1280.0,
                        height: 800.0,
                    },
                    window: None,
                    passthrough: false,
                    hit_only: false,
                    radius: 0.0,
                },
                ShellRegion {
                    id: "surface:w1".into(),
                    kind: ShellRegionKind::Frame,
                    rect: Rect {
                        x: 10.0,
                        y: 48.0,
                        width: 300.0,
                        height: 172.0,
                    },
                    window: Some("w1".into()),
                    passthrough: true,
                    hit_only: false,
                    radius: 0.0,
                },
            ],
            work_area: Some(Rect {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 752.0,
            }),
        }));
    }

    #[test]
    fn shell_region_defaults_to_input() {
        let decoded: ShellRegion = serde_json::from_value(serde_json::json!({
            "id": "overlay:taskbar",
            "kind": "overlay",
            "rect": { "x": 0.0, "y": 752.0, "width": 1280.0, "height": 48.0 }
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(decoded.window, None);
        assert!(!decoded.passthrough);
        assert!(!decoded.hit_only);
        assert_eq!(decoded.radius, 0.0);
    }

    #[test]
    fn shell_regions_work_area_defaults_to_none() {
        let decoded: ShellRegions = serde_json::from_value(serde_json::json!({
            "output_id": "winit",
            "regions": []
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(decoded.work_area, None);
    }

    #[test]
    fn roundtrips_commands_events_and_ack() {
        roundtrip(&ShellMessage::Command {
            id: 7,
            command: Command::SetGeometry {
                serial: 42,
                window: "w1".into(),
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 100.0,
                },
            },
        });
        roundtrip(&ShellMessage::Command {
            id: 8,
            command: Command::StartResize {
                window: "w1".into(),
                edge: Edge::BottomRight,
            },
        });
        roundtrip(&ShellMessage::Event(Event::Grab {
            window: "w1".into(),
            kind: GrabKind::Move,
            edge: None,
            pointer: Point { x: 10.0, y: 20.0 },
            output_id: "output-0".into(),
            cancelled: false,
            phase: GrabPhase::Start,
        }));
        roundtrip(&ShellMessage::Event(Event::WindowRequest {
            window: "w1".into(),
            request: WindowRequest::Maximize,
        }));
        roundtrip(&ShellMessage::Ack {
            id: 7,
            ok: true,
            error: None,
        });
    }

    #[test]
    fn rejects_unknown_message_type() {
        assert!(decode(br#"{"type":"teleport"}"#).is_err());
        assert!(decode(br#"{"type":"snapshot","version":1}"#).is_err());
    }

    #[test]
    fn every_ts_type_has_a_declaration() {
        for export in TS_TYPES {
            let declaration = export().unwrap_or_else(|error| panic!("{error}"));
            assert!(!declaration.trim().is_empty());
        }
    }
}
