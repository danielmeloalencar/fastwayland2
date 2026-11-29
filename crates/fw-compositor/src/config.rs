//! Configuração carregada antes de qualquer backend abrir dispositivo.
//!
//! Precedência: CLI > `FW_CONFIG`/`--config` > arquivo padrão > defaults.
//! Um arquivo pedido explicitamente e ausente é erro; o arquivo padrão
//! ausente é normal (a maioria das sessões não precisa de config).

use std::{env, fs, path::PathBuf};

use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum BackendChoice {
    Winit,
    Drm,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DecorationPolicy {
    #[default]
    Auto,
    Server,
    Client,
}

/// Layouts de teclado aceitos na configuração da sessão.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Keymap {
    #[default]
    Us,
    Abnt2,
}

impl Keymap {
    pub fn layout(self) -> &'static str {
        match self {
            Self::Us => "us",
            Self::Abnt2 => "br",
        }
    }

    pub fn variant(self) -> &'static str {
        match self {
            Self::Us => "",
            Self::Abnt2 => "abnt2",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub struct KeyboardRepeat {
    pub delay: u16,
    pub rate: u16,
}

impl Default for KeyboardRepeat {
    fn default() -> Self {
        Self {
            delay: 200,
            rate: 25,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub backend: BackendChoice,
    pub seat_name: String,
    pub keymap: Keymap,
    pub keyboard_repeat: KeyboardRepeat,
    pub decorations: DecorationPolicy,
    pub control_socket: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            backend: BackendChoice::Winit,
            seat_name: "fast-wayland".into(),
            keymap: Keymap::default(),
            keyboard_repeat: KeyboardRepeat::default(),
            decorations: DecorationPolicy::Auto,
            control_socket: None,
        }
    }
}

impl Config {
    /// Analisa um documento JSON. Erros de sintaxe e campos desconhecidos
    /// falham antes do loop, sem abrir VT nem DRM.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let config: Self = serde_json::from_str(text)
            .map_err(|error| format!("configuração inválida: {error}"))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.seat_name.trim().is_empty() {
            return Err("seat_name não pode ser vazio".into());
        }
        if self.keyboard_repeat.delay > 5000 || self.keyboard_repeat.rate > 100 {
            return Err("keyboard_repeat fora da faixa (delay <= 5000, rate <= 100)".into());
        }
        if let Some(path) = &self.control_socket {
            if path.as_os_str().is_empty() {
                return Err("control_socket não pode ser vazio".into());
            }
            // LIMITA o caminho do socket Sun (108 bytes incluindo NUL).
            let bytes = path.as_os_str().as_encoded_bytes();
            if bytes.len() > 107 {
                return Err("control_socket excede 107 bytes (limite Unix)".into());
            }
        }
        Ok(())
    }

    /// `explicit` veio de `--config` ou `FW_CONFIG`; `None` usa o arquivo
    /// padrão quando ele existir.
    pub fn load(explicit: Option<&PathBuf>) -> Result<Self, String> {
        match explicit {
            Some(path) => {
                let text = fs::read_to_string(path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                Self::from_json(&text)
            }
            None => match default_path() {
                Some(path) if path.exists() => {
                    let text = fs::read_to_string(&path)
                        .map_err(|error| format!("{}: {error}", path.display()))?;
                    Self::from_json(&text)
                }
                _ => Ok(Self::default()),
            },
        }
    }

    /// Aplica os overrides da CLI por cima do arquivo.
    pub fn with_overrides(
        mut self,
        backend: Option<BackendChoice>,
        control_socket: Option<PathBuf>,
    ) -> Self {
        if let Some(backend) = backend {
            self.backend = backend;
        }
        if let Some(socket) = control_socket {
            self.control_socket = Some(socket);
        }
        self
    }
}

fn default_path() -> Option<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("fast-wayland/config.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_dev_friendly() {
        let config = Config::default();
        assert_eq!(config.backend, BackendChoice::Winit);
        assert_eq!(config.seat_name, "fast-wayland");
        assert_eq!(
            config.keyboard_repeat,
            KeyboardRepeat {
                delay: 200,
                rate: 25
            }
        );
        assert!(config.control_socket.is_none());
        assert_eq!(config.decorations, DecorationPolicy::Auto);
    }

    #[test]
    fn parses_config_and_rejects_unknown_fields() {
        let config = Config::from_json(
            r#"{"backend":"drm","seat_name":"seat0","keyboard_repeat":{"delay":300,"rate":30}}"#,
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(config.backend, BackendChoice::Drm);
        assert_eq!(config.seat_name, "seat0");
        assert!(Config::from_json(r#"{"surprise":1}"#).is_err());
        let server = Config::from_json(r#"{"decorations":"server"}"#)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(server.decorations, DecorationPolicy::Server);
    }

    #[test]
    fn parses_keymaps() {
        assert_eq!(Config::default().keymap, Keymap::Us);
        let us = Config::from_json(r#"{"keymap":"us"}"#).unwrap_or_else(|error| panic!("{error}"));
        let abnt2 =
            Config::from_json(r#"{"keymap":"abnt2"}"#).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!((us.keymap.layout(), us.keymap.variant()), ("us", ""));
        assert_eq!(
            (abnt2.keymap.layout(), abnt2.keymap.variant()),
            ("br", "abnt2")
        );
        assert!(Config::from_json(r#"{"keymap":"azerty"}"#).is_err());
    }

    #[test]
    fn validates_before_init() {
        assert!(Config::from_json(r#"{"seat_name":""}"#).is_err());
        assert!(Config::from_json(r#"{"keyboard_repeat":{"delay":5001,"rate":25}}"#).is_err());
        assert!(Config::from_json(r#"{"keyboard_repeat":{"delay":200,"rate":101}}"#).is_err());
        let long = "x".repeat(108);
        assert!(Config::from_json(&format!(r#"{{"control_socket":"{long}"}}"#)).is_err());
    }

    #[test]
    fn cli_overrides_file() {
        let config =
            Config::from_json(r#"{"backend":"drm"}"#).unwrap_or_else(|error| panic!("{error}"));
        let config = config.with_overrides(
            Some(BackendChoice::Winit),
            Some(PathBuf::from("/tmp/fw.sock")),
        );
        assert_eq!(config.backend, BackendChoice::Winit);
        assert_eq!(config.control_socket, Some(PathBuf::from("/tmp/fw.sock")));
    }
}
