//! Supervisor do `fw-shell-host`: 1 host por compositor, reinício automático.
//! O compositor continua dono das janelas dos clientes: matar o host não
//! encerra nem desmapa nenhum toplevel.

use std::{
    cell::RefCell,
    env,
    error::Error,
    ffi::OsString,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use calloop::{
    timer::{TimeoutAction, Timer},
    EventLoop,
};

use crate::CalloopData;

/// Atraso antes de cada restart: o primeiro é imediato (<2 s), os seguintes
/// crescem para não girar um processo quebrado em loop infinito.
pub fn restart_delay(restarts: u32) -> Duration {
    match restarts {
        0 => Duration::from_millis(0),
        1 => Duration::from_millis(250),
        2 => Duration::from_millis(500),
        _ => Duration::from_secs(1),
    }
}

struct Supervisor {
    binary: PathBuf,
    bundle: PathBuf,
    socket: OsString,
    child: Option<Child>,
    restarts: u32,
    next_restart: Option<Instant>,
}

impl Supervisor {
    fn spawn(&mut self) -> Result<(), String> {
        let mut command = Command::new(&self.binary);
        command
            .env("WAYLAND_DISPLAY", &self.socket)
            .env("FW_SHELL_BUNDLE", &self.bundle)
            .stdin(Stdio::null());
        if let Some(ipc) = env::var_os("FW_COMPOSITOR_IPC_SOCKET") {
            command.env("FW_COMPOSITOR_IPC_SOCKET", ipc);
        }
        match command.spawn() {
            Ok(child) => {
                self.child = Some(child);
                tracing::info!("fw-shell-host iniciado pelo compositor");
                Ok(())
            }
            Err(error) => Err(format!("não foi possível iniciar fw-shell-host: {error}")),
        }
    }

    fn poll(&mut self) {
        let exited = self
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .is_some();
        if !exited {
            return;
        }
        self.child = None;
        self.restarts += 1;
        let now = Instant::now();
        self.next_restart = Some(now + restart_delay(self.restarts));
        tracing::warn!(
            restarts = self.restarts,
            "fw-shell-host encerrou; agendando reinício"
        );
    }

    fn tick(&mut self) {
        if let Some(when) = self.next_restart {
            if Instant::now() >= when {
                self.next_restart = None;
                if let Err(error) = self.spawn() {
                    tracing::error!(%error, "falha ao reiniciar fw-shell-host");
                }
            }
            return;
        }
        self.poll();
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Habilitado somente quando `FW_SHELL_HOST_BIN` e `FW_SHELL_BUNDLE` estão
/// definidos. Spikes M0 com `--command` continuam sem host supervisionado.
pub fn init_shell_supervisor(
    event_loop: &mut EventLoop<CalloopData>,
    shell_socket: OsString,
) -> Result<(), Box<dyn Error>> {
    let (Some(binary), Some(bundle)) = (
        env::var_os("FW_SHELL_HOST_BIN").map(PathBuf::from),
        env::var_os("FW_SHELL_BUNDLE").map(PathBuf::from),
    ) else {
        return Ok(());
    };
    let mut supervisor = Supervisor {
        binary,
        bundle,
        socket: shell_socket,
        child: None,
        restarts: 0,
        next_restart: None,
    };
    supervisor.spawn()?;
    let supervisor = RefCell::new(supervisor);
    event_loop.handle().insert_source(
        Timer::from_duration(Duration::from_millis(100)),
        move |_, _, _data: &mut CalloopData| {
            supervisor.borrow_mut().tick();
            TimeoutAction::ToDuration(Duration::from_millis(100))
        },
    )?;
    tracing::info!("supervisor do shell ativo (reinício automático)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_restart_is_immediate() {
        assert_eq!(restart_delay(0), Duration::ZERO);
        assert!(restart_delay(1) < Duration::from_secs(2));
        assert!(restart_delay(2) < Duration::from_secs(2));
        assert_eq!(restart_delay(9), Duration::from_secs(1));
    }
}
