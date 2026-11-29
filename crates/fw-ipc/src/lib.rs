//! Canal e mensagens do IPC privilegiado do fast-wayland.

pub mod messages;
mod seqpacket;

use std::io;

use calloop::generic::NoIoDrop;
pub use seqpacket::{Seqpacket, SeqpacketListener};
use serde::{Deserialize, Serialize};
use wayland_server::Display;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ShellCommand {
    #[serde(rename = "setGeometry")]
    SetGeometry {
        serial: u64,
        window: String,
        rect: GeometryRect,
    },
    #[serde(rename = "ack")]
    Ack { serial: u64 },
}

pub fn encode_command(command: &ShellCommand) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(command)
}

pub fn decode_command(packet: &[u8]) -> Result<ShellCommand, serde_json::Error> {
    serde_json::from_slice(packet)
}

/// Despacha eventos de clientes mantendo o `Display` vivo no event loop.
///
/// Este é o único ponto de adaptação do wrapper `NoIoDrop` do wayland-server;
/// o compositor permanece livre de blocos `unsafe`.
pub fn dispatch_clients<D>(display: &mut NoIoDrop<Display<D>>, state: &mut D) -> io::Result<usize> {
    // SAFETY: o Display pertence ao Generic do calloop e sobrevive ao event loop;
    // a API NoIoDrop garante que este callback não o destrói durante o dispatch.
    unsafe { display.get_mut().dispatch_clients(state) }
}

#[cfg(test)]
mod tests {
    use super::{decode_command, encode_command, GeometryRect, ShellCommand};

    #[test]
    fn geometry_messages_round_trip_as_json_packets() {
        let command = ShellCommand::SetGeometry {
            serial: 42,
            window: "window-a".into(),
            rect: GeometryRect {
                x: 120,
                y: 140,
                width: 360,
                height: 260,
            },
        };
        let encoded = encode_command(&command).unwrap_or_default();
        assert!(!encoded.is_empty());
        assert_eq!(decode_command(&encoded).ok(), Some(command));
        assert_eq!(
            decode_command(&encode_command(&ShellCommand::Ack { serial: 42 }).unwrap_or_default())
                .ok(),
            Some(ShellCommand::Ack { serial: 42 })
        );
    }
}
