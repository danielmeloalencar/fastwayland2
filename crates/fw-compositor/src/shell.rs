//! Supervisor do `fw-shell-host`: um host por output (ARCHITECTURE §2),
//! reinício automático por host. O compositor continua dono das janelas dos
//! clientes: matar um host não encerra nem desmapeia nenhum toplevel.

use std::{
    cell::RefCell,
    collections::HashMap,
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

/// Diferença de hosts entre os outputs vivos e os supervisionados, mantida
/// pura para testes (mesmo desenho da reconciliação de outputs do DRM).
fn host_changes(current: &[String], outputs: &[String]) -> (Vec<String>, Vec<String>) {
    let removed = current
        .iter()
        .filter(|name| !outputs.contains(name))
        .cloned()
        .collect();
    let added = outputs
        .iter()
        .filter(|name| !current.contains(name))
        .cloned()
        .collect();
    (removed, added)
}

#[derive(Default)]
struct Host {
    child: Option<Child>,
    restarts: u32,
    next_restart: Option<Instant>,
}

struct Supervisor {
    binary: PathBuf,
    bundle: PathBuf,
    socket: OsString,
    hosts: HashMap<String, Host>,
}

impl Supervisor {
    fn spawn(&mut self, output: &str) -> Result<(), String> {
        let mut command = Command::new(&self.binary);
        command
            .env("WAYLAND_DISPLAY", &self.socket)
            .env("FW_SHELL_BUNDLE", &self.bundle)
            .env("FW_SHELL_OUTPUT", output)
            .stdin(Stdio::null());
        if let Some(ipc) = env::var_os("FW_COMPOSITOR_IPC_SOCKET") {
            command.env("FW_COMPOSITOR_IPC_SOCKET", ipc);
        }
        match command.spawn() {
            Ok(child) => {
                self.hosts.entry(output.to_string()).or_default().child = Some(child);
                tracing::info!(output, "fw-shell-host iniciado pelo compositor");
                Ok(())
            }
            Err(error) => Err(format!("não foi possível iniciar fw-shell-host: {error}")),
        }
    }

    fn poll(&mut self, output: &str) {
        let Some(host) = self.hosts.get_mut(output) else {
            return;
        };
        let exited = host
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .is_some();
        if !exited {
            return;
        }
        host.child = None;
        host.restarts += 1;
        host.next_restart = Some(Instant::now() + restart_delay(host.restarts));
        tracing::warn!(
            output,
            restarts = host.restarts,
            "fw-shell-host encerrou; agendando reinício"
        );
    }

    fn tick(&mut self, data: &mut CalloopData) {
        let outputs: Vec<String> = data
            .state
            .space
            .outputs()
            .map(|output| output.name())
            .collect();
        let current: Vec<String> = self.hosts.keys().cloned().collect();
        let (removed, added) = host_changes(&current, &outputs);
        for name in removed {
            if let Some(mut host) = self.hosts.remove(&name) {
                if let Some(child) = host.child.as_mut() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            tracing::info!(output = %name, "fw-shell-host encerrado: output removido no hotplug");
        }
        for name in added {
            self.hosts.insert(name.clone(), Host::default());
            if let Err(error) = self.spawn(&name) {
                tracing::error!(%error, output = %name, "falha ao iniciar fw-shell-host");
            }
        }
        for name in &outputs {
            let due = self
                .hosts
                .get(name)
                .and_then(|host| host.next_restart)
                .is_some_and(|when| Instant::now() >= when);
            if due {
                if let Some(host) = self.hosts.get_mut(name) {
                    host.next_restart = None;
                }
                if let Err(error) = self.spawn(name) {
                    tracing::error!(%error, output = %name, "falha ao reiniciar fw-shell-host");
                }
                continue;
            }
            self.poll(name);
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        for host in self.hosts.values_mut() {
            if let Some(child) = host.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

/// Habilitado somente quando `FW_SHELL_HOST_BIN` e `FW_SHELL_BUNDLE` estão
/// definidos. Spikes M0 com `--command` continuam sem host supervisionado.
/// Os hosts nascem no primeiro tick, quando o backend já mapeou os outputs.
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
    let supervisor = Supervisor {
        binary,
        bundle,
        socket: shell_socket,
        hosts: HashMap::new(),
    };
    let supervisor = RefCell::new(supervisor);
    event_loop.handle().insert_source(
        Timer::from_duration(Duration::from_millis(100)),
        move |_, _, data: &mut CalloopData| {
            supervisor.borrow_mut().tick(data);
            TimeoutAction::ToDuration(Duration::from_millis(100))
        },
    )?;
    tracing::info!("supervisor do shell ativo (um host por output, reinício automático)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{host_changes, restart_delay};
    use std::time::Duration;

    #[test]
    fn first_restart_is_immediate() {
        assert_eq!(restart_delay(0), Duration::ZERO);
        assert!(restart_delay(1) < Duration::from_secs(2));
        assert!(restart_delay(2) < Duration::from_secs(2));
        assert_eq!(restart_delay(9), Duration::from_secs(1));
    }

    #[test]
    fn hosts_follow_outputs_on_hotplug() {
        let current = ["HDMI-A-1".to_string(), "DP-3".to_string()];
        let outputs = ["DP-3".to_string(), "DP-4".to_string()];
        assert_eq!(
            host_changes(&current, &outputs),
            (vec!["HDMI-A-1".to_string()], vec!["DP-4".to_string()])
        );
        assert_eq!(host_changes(&current, &current), (vec![], vec![]));
        let empty: Vec<String> = Vec::new();
        assert_eq!(
            host_changes(&empty, &outputs),
            (vec![], vec!["DP-3".to_string(), "DP-4".to_string()])
        );
    }
}
