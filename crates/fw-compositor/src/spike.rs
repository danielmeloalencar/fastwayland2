//! Instrumentação do spike M0-09 (semântica CSD/SSD).
//!
//! Todo o mecanismo aqui é opt-in por `FW_CSD_SPIKE=1`. Sem essa variável os
//! globals de decoração não são visíveis e os comandos de controle extras são
//! recusados, para que o compositor de produção continue idêntico ao M0-08.

use smithay::{
    backend::input::{ButtonState, KeyState},
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

use crate::Compositor;

/// Variável que habilita a instrumentação e os globals do spike.
pub const SPIKE_ENV: &str = "FW_CSD_SPIKE";

pub fn enabled() -> bool {
    std::env::var_os(SPIKE_ENV).is_some_and(|value| value == "1")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpikeState {
    None,
    Maximized,
    Fullscreen,
    TiledLeft,
    TiledRight,
    TiledTop,
    TiledBottom,
}

pub fn parse_state(value: &str) -> Option<SpikeState> {
    match value {
        "none" => Some(SpikeState::None),
        "maximize" | "maximized" => Some(SpikeState::Maximized),
        "fullscreen" => Some(SpikeState::Fullscreen),
        "tile-left" | "tiled-left" => Some(SpikeState::TiledLeft),
        "tile-right" | "tiled-right" => Some(SpikeState::TiledRight),
        "tile-top" | "tiled-top" => Some(SpikeState::TiledTop),
        "tile-bottom" | "tiled-bottom" => Some(SpikeState::TiledBottom),
        _ => None,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ControlCommand {
    Stop,
    Pointer { x: i32, y: i32 },
    Button { code: u32, state: ButtonState },
    Key { code: u32, state: KeyState },
    State(SpikeState),
    Unknown(String),
}

/// Analisa um datagrama do socket de controle. Comandos de spike só são
/// aceitos quando a instrumentação está ligada (checado pelo chamador).
pub fn parse_control(raw: &str) -> ControlCommand {
    let mut parts = raw.split_whitespace();
    let Some(command) = parts.next() else {
        return ControlCommand::Unknown(raw.to_owned());
    };
    match command {
        "stop" => ControlCommand::Stop,
        "state" => match (parts.next(), parts.next()) {
            (Some(value), None) => parse_state(value)
                .map(ControlCommand::State)
                .unwrap_or_else(|| ControlCommand::Unknown(raw.to_owned())),
            _ => ControlCommand::Unknown(raw.to_owned()),
        },
        "pointer" => match (parts.next(), parts.next(), parts.next()) {
            (Some(x), Some(y), None) => match (x.parse(), y.parse()) {
                (Ok(x), Ok(y)) => ControlCommand::Pointer { x, y },
                _ => ControlCommand::Unknown(raw.to_owned()),
            },
            _ => ControlCommand::Unknown(raw.to_owned()),
        },
        "key" => match (parts.next(), parts.next(), parts.next()) {
            (Some(code), Some(state), None) => match (code.parse(), state) {
                (Ok(code), "press") => Some(ControlCommand::Key {
                    code,
                    state: KeyState::Pressed,
                }),
                (Ok(code), "release") => Some(ControlCommand::Key {
                    code,
                    state: KeyState::Released,
                }),
                _ => None,
            },
            _ => None,
        }
        .unwrap_or_else(|| ControlCommand::Unknown(raw.to_owned())),
        "button" => {
            let rest: Vec<&str> = parts.collect();
            let (code, state) = match rest.as_slice() {
                [state] => (0x110, *state),
                [which, state] => (
                    match *which {
                        "left" => 0x110,
                        "right" => 0x111,
                        "middle" => 0x112,
                        _ => return ControlCommand::Unknown(raw.to_owned()),
                    },
                    *state,
                ),
                _ => return ControlCommand::Unknown(raw.to_owned()),
            };
            let state = match state {
                "press" => ButtonState::Pressed,
                "release" => ButtonState::Released,
                _ => return ControlCommand::Unknown(raw.to_owned()),
            };
            ControlCommand::Button { code, state }
        }
        _ => ControlCommand::Unknown(raw.to_owned()),
    }
}

/// A janela sob teste no spike é a última mapeada, não a que tem foco de
/// teclado: janelas que ainda não comitaram podem não ter recebido foco e o
/// z-order muda quando o ponteiro levanta uma janela.
fn newest_toplevel(compositor: &Compositor) -> Option<WlSurface> {
    compositor.spike_last_mapped.clone()
}

impl Compositor {
    /// Aplica um estado ao toplevel mais recente.
    pub fn spike_apply_state(&mut self, state: SpikeState) {
        let Some(surface) = newest_toplevel(self) else {
            tracing::warn!(?state, "spike: nenhum toplevel para aplicar estado");
            return;
        };
        self.spike_set_state(&surface, state);
    }

    /// Aplica um estado a um toplevel e responde sempre com configure, mesmo
    /// para `None` (o cliente pode estar esperando esse ack).
    pub fn spike_set_state(&mut self, surface: &WlSurface, state: SpikeState) {
        let Some(toplevel) = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == surface)
            })
            .and_then(|window| window.toplevel().cloned())
        else {
            tracing::warn!(?state, "spike: superfície não mapeada");
            return;
        };
        let size = self
            .space
            .outputs()
            .next()
            .and_then(|output| output.current_mode().map(|mode| mode.size.to_logical(1)));
        use xdg_toplevel::State as S;
        toplevel.with_pending_state(|pending| {
            for flag in [
                S::Maximized,
                S::Fullscreen,
                S::TiledLeft,
                S::TiledRight,
                S::TiledTop,
                S::TiledBottom,
            ] {
                pending.states.unset(flag);
            }
            match state {
                SpikeState::None => {}
                SpikeState::Maximized => {
                    pending.states.set(S::Maximized);
                    if let Some(size) = size {
                        pending.size = Some(size);
                    }
                }
                SpikeState::Fullscreen => {
                    pending.states.set(S::Fullscreen);
                    if let Some(size) = size {
                        pending.size = Some(size);
                    }
                }
                SpikeState::TiledLeft => {
                    pending.states.set(S::TiledLeft);
                }
                SpikeState::TiledRight => {
                    pending.states.set(S::TiledRight);
                }
                SpikeState::TiledTop => {
                    pending.states.set(S::TiledTop);
                }
                SpikeState::TiledBottom => {
                    pending.states.set(S::TiledBottom);
                }
            }
        });
        toplevel.send_pending_configure();
        let app_id = with_states(surface, |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .and_then(|data| data.app_id.clone())
        });
        tracing::info!(
            ?state,
            app_id = ?app_id,
            surface = ?toplevel.wl_surface().id(),
            "spike: estado enviado no configure"
        );
    }

    pub fn spike_pointer(&mut self, x: i32, y: i32) {
        self.pointer_motion((f64::from(x), f64::from(y)).into(), 0);
        tracing::info!(x, y, "spike: ponteiro movido");
    }

    pub fn spike_button(&mut self, code: u32, state: ButtonState) {
        self.pointer_button(code, state, 0);
        tracing::info!(code, ?state, "spike: botão do ponteiro injetado");
    }

    pub fn spike_key(&mut self, code: u32, state: KeyState) {
        self.keyboard_input(code.into(), state, 0);
        tracing::info!(code, ?state, "spike: tecla injetada");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spike_is_opt_in() {
        // O valor é lido do ambiente; o nome da variável é estável e documentado.
        assert_eq!(SPIKE_ENV, "FW_CSD_SPIKE");
    }

    #[test]
    fn parses_states() {
        assert_eq!(parse_state("none"), Some(SpikeState::None));
        assert_eq!(parse_state("maximize"), Some(SpikeState::Maximized));
        assert_eq!(parse_state("maximized"), Some(SpikeState::Maximized));
        assert_eq!(parse_state("fullscreen"), Some(SpikeState::Fullscreen));
        assert_eq!(parse_state("tile-left"), Some(SpikeState::TiledLeft));
        assert_eq!(parse_state("tiled-right"), Some(SpikeState::TiledRight));
        assert_eq!(parse_state("tile-top"), Some(SpikeState::TiledTop));
        assert_eq!(parse_state("tile-bottom"), Some(SpikeState::TiledBottom));
        assert_eq!(parse_state("tile-middle"), None);
    }

    #[test]
    fn parses_control_commands() {
        assert_eq!(parse_control("stop"), ControlCommand::Stop);
        assert_eq!(
            parse_control("state maximize"),
            ControlCommand::State(SpikeState::Maximized)
        );
        assert_eq!(
            parse_control("pointer 120 340"),
            ControlCommand::Pointer { x: 120, y: 340 }
        );
        assert_eq!(
            parse_control("button press"),
            ControlCommand::Button {
                code: 0x110,
                state: ButtonState::Pressed
            }
        );
        assert_eq!(
            parse_control("button right press"),
            ControlCommand::Button {
                code: 0x111,
                state: ButtonState::Pressed
            }
        );
        assert_eq!(
            parse_control("button release"),
            ControlCommand::Button {
                code: 0x110,
                state: ButtonState::Released
            }
        );
        assert_eq!(
            parse_control("key 30 press"),
            ControlCommand::Key {
                code: 30,
                state: KeyState::Pressed
            }
        );
        assert_eq!(
            parse_control("state sideways"),
            ControlCommand::Unknown("state sideways".into())
        );
        assert_eq!(
            parse_control("pointer 1"),
            ControlCommand::Unknown("pointer 1".into())
        );
        assert_eq!(
            parse_control("restart"),
            ControlCommand::Unknown("restart".into())
        );
    }
}
