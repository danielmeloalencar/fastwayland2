use std::{
    error::Error,
    fs,
    io::ErrorKind,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::{
            fs::{MetadataExt, PermissionsExt},
            net::UnixDatagram,
        },
    },
    path::{Path, PathBuf},
};

use smithay::reexports::{
    calloop::{generic::Generic, EventLoop, Interest, Mode as PollMode, PostAction},
    rustix::{
        fs::Mode,
        process::{geteuid, umask},
    },
};

use crate::{spike, CalloopData};

struct UmaskGuard(Mode);

impl UmaskGuard {
    fn restrictive() -> Self {
        Self(umask(Mode::from_bits_retain(0o177)))
    }
}

impl Drop for UmaskGuard {
    fn drop(&mut self) {
        umask(self.0);
    }
}

struct ControlSocket {
    socket: UnixDatagram,
    path: PathBuf,
}

impl ControlSocket {
    fn bind(path: &Path) -> Result<Self, Box<dyn Error>> {
        if path.exists() {
            return Err(format!(
                "socket de controle já existe: {}; remova-o somente se não houver compositor ativo",
                path.display()
            )
            .into());
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let metadata = fs::symlink_metadata(parent)?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || metadata.uid() != geteuid().as_raw()
            || metadata.permissions().mode() & 0o022 != 0
        {
            return Err(format!(
                "o diretório do socket deve pertencer ao usuário, não ser symlink e não permitir escrita de grupo/outros: {}",
                parent.display()
            )
            .into());
        }
        let _umask = UmaskGuard::restrictive();
        let socket = UnixDatagram::bind(path)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            path: path.to_path_buf(),
        })
    }
}

impl AsFd for ControlSocket {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Drop for ControlSocket {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path) {
            if error.kind() != ErrorKind::NotFound {
                tracing::warn!(%error, path = %self.path.display(), "falha ao remover socket de controle");
            }
        }
    }
}

pub fn init_control(
    event_loop: &mut EventLoop<CalloopData>,
    path: PathBuf,
) -> Result<(), Box<dyn Error>> {
    let socket = ControlSocket::bind(&path)?;
    event_loop.handle().insert_source(
        Generic::new(socket, Interest::READ, PollMode::Level),
        |_, socket, data| {
            let mut buffer = [0_u8; 64];
            loop {
                match socket.socket.recv(&mut buffer) {
                    Ok(length) => {
                        let command = String::from_utf8_lossy(&buffer[..length]);
                        let parsed = spike::parse_control(command.trim());
                        match parsed {
                            spike::ControlCommand::Stop => {
                                tracing::info!(
                                    "encerramento remoto solicitado pelo socket de controle"
                                );
                                data.state.loop_signal.stop();
                                break;
                            }
                            spike::ControlCommand::Pointer { x, y } if spike::enabled() => {
                                data.state.spike_pointer(x, y);
                            }
                            spike::ControlCommand::Button { code, state } if spike::enabled() => {
                                data.state.spike_button(code, state);
                            }
                            spike::ControlCommand::Key { code, state } if spike::enabled() => {
                                data.state.spike_key(code, state);
                            }
                            spike::ControlCommand::State(state) if spike::enabled() => {
                                data.state.spike_apply_state(state);
                            }
                            spike::ControlCommand::Pointer { .. }
                            | spike::ControlCommand::Button { .. }
                            | spike::ControlCommand::Key { .. }
                            | spike::ControlCommand::State(_) => {
                                tracing::warn!(
                                    "comando de spike recusado: FW_CSD_SPIKE não está ligado"
                                );
                            }
                            spike::ControlCommand::Unknown(_) => {
                                tracing::warn!("comando de controle desconhecido ignorado");
                            }
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                    Err(error) => {
                        tracing::error!(%error, "falha ao ler socket de controle");
                        break;
                    }
                }
            }
            Ok(PostAction::Continue)
        },
    )?;
    tracing::info!(path = %path.display(), "controle remoto Unix pronto");
    Ok(())
}
