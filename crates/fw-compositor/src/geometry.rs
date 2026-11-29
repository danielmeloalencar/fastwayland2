use std::{collections::BTreeMap, error::Error, path::PathBuf, sync::Arc, time::Instant};

use fw_ipc::{
    messages::{
        Capabilities, Command, Constraints, DecorationMode as WireDecoration, Event, Insets,
        OutputSnapshot, SessionSnapshot, ShellMessage, Snapshot, Tiled, WindowKind, WindowSnapshot,
        IPC_VERSION,
    },
    GeometryRect, SeqpacketListener, ShellCommand,
};
use smithay::{
    desktop::Window,
    reexports::{
        calloop::{generic::Generic, EventLoop, Interest, Mode, PostAction},
        wayland_server::{protocol::wl_surface::WlSurface, Resource},
    },
    wayland::{
        compositor::with_states,
        shell::xdg::{SurfaceCachedState, XdgToplevelSurfaceData},
    },
};

use crate::{CalloopData, Compositor};

#[derive(Clone)]
struct PendingGeometry {
    window: String,
    rect: GeometryRect,
    requested_at: Instant,
    acknowledged_at: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct GeometryApplied {
    pub serial: u64,
    pub rect: GeometryRect,
    pub request_to_apply_us: u64,
    pub ack_to_apply_us: u64,
}

#[derive(Default)]
pub struct GeometryTransactions {
    pending: BTreeMap<u64, PendingGeometry>,
    pub last_applied: Option<GeometryApplied>,
    pub applied_count: u64,
    stop_after: Option<u64>,
}

impl GeometryTransactions {
    pub fn from_env() -> Self {
        Self {
            stop_after: std::env::var("FW_COMPOSITOR_GEOMETRY_TEST_COUNT")
                .ok()
                .and_then(|value| value.parse().ok()),
            ..Self::default()
        }
    }

    fn insert(&mut self, serial: u64, window: String, rect: GeometryRect) {
        if serial == 0 || rect.width <= 0 || rect.height <= 0 {
            tracing::warn!(serial, ?rect, "transação de geometria inválida rejeitada");
            return;
        }
        if self.pending.contains_key(&serial) {
            tracing::warn!(serial, "serial de geometria duplicado rejeitado");
            return;
        }
        self.pending.insert(
            serial,
            PendingGeometry {
                window: window.clone(),
                rect,
                requested_at: Instant::now(),
                acknowledged_at: None,
            },
        );
        tracing::info!(serial, window, ?rect, "geometria pendente registrada");
    }

    fn acknowledge(&mut self, serial: u64) {
        let Some(pending) = self.pending.get_mut(&serial) else {
            tracing::warn!(serial, "ack de geometria sem transação pendente");
            return;
        };
        if pending.acknowledged_at.is_none() {
            pending.acknowledged_at = Some(Instant::now());
            tracing::info!(serial, "ack de geometria registrado");
        }
    }

    fn ready(&self) -> Vec<(u64, PendingGeometry)> {
        self.pending
            .iter()
            .filter(|(_, pending)| pending.acknowledged_at.is_some())
            .map(|(serial, pending)| (*serial, pending.clone()))
            .collect()
    }
}

impl Compositor {
    pub fn init_geometry_ipc(
        &mut self,
        event_loop: &mut EventLoop<CalloopData>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(path) = std::env::var_os("FW_COMPOSITOR_IPC_SOCKET") else {
            return Ok(());
        };
        let path = PathBuf::from(path);
        let listener = SeqpacketListener::bind(&path)?;
        let loop_handle = event_loop.handle();
        event_loop.handle().insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            move |_, listener, data| match listener.accept() {
                Ok(stream) => {
                    tracing::info!("shell conectado ao IPC de geometria");
                    let stream = Arc::new(stream);
                    data.state.ipc_clients.push(Arc::clone(&stream));
                    data.state.send_snapshot();
                    let result = loop_handle.insert_source(
                        Generic::new(stream, Interest::READ, Mode::Level),
                        |_, stream, data| {
                            loop {
                                match stream.recv() {
                                    Ok(Some(packet)) => {
                                        if let Ok(message) = fw_ipc::messages::decode(&packet) {
                                            data.state.handle_shell_message(message);
                                        } else if let Ok(command) = fw_ipc::decode_command(&packet)
                                        {
                                            data.state.handle_geometry_command(command);
                                        } else {
                                            tracing::warn!("pacote IPC de geometria inválido");
                                        }
                                    }
                                    Ok(None) => {
                                        tracing::info!("IPC de geometria desconectado");
                                        return Ok(PostAction::Remove);
                                    }
                                    Err(error)
                                        if error.kind() == std::io::ErrorKind::WouldBlock =>
                                    {
                                        break;
                                    }
                                    Err(error) => {
                                        tracing::warn!(%error, "falha ao ler IPC de geometria");
                                        return Ok(PostAction::Remove);
                                    }
                                }
                            }
                            Ok(PostAction::Continue)
                        },
                    );
                    if let Err(error) = result {
                        tracing::error!(%error, "falha ao registrar conexão IPC");
                    }
                    Ok(PostAction::Continue)
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    Ok(PostAction::Continue)
                }
                Err(error) => {
                    tracing::error!(%error, "falha ao aceitar conexão IPC");
                    Ok(PostAction::Continue)
                }
            },
        )?;
        tracing::info!(path = %path.display(), "IPC de geometria disponível");
        Ok(())
    }

    fn handle_geometry_command(&mut self, command: ShellCommand) {
        match command {
            ShellCommand::SetGeometry {
                serial,
                window,
                rect,
            } => self.geometry.insert(serial, window, rect),
            ShellCommand::Ack { serial } => self.geometry.acknowledge(serial),
        }
    }

    /// Protocolo de produção (fw-ipc v1). O legado de spike continua aceito
    /// para M0-06/M0-07 não regredirem.
    fn handle_shell_message(&mut self, message: ShellMessage) {
        match message {
            ShellMessage::Command {
                command:
                    Command::SetGeometry {
                        serial,
                        window,
                        rect,
                    },
                ..
            } => self.geometry.insert(
                serial,
                window,
                GeometryRect {
                    x: rect.x as i32,
                    y: rect.y as i32,
                    width: rect.width as i32,
                    height: rect.height as i32,
                },
            ),
            ShellMessage::Command {
                command: Command::Ack { serial },
                ..
            } => self.geometry.acknowledge(serial),
            ShellMessage::Holes(holes) => {
                self.shell_holes = holes
                    .regions
                    .into_iter()
                    .map(|rect| GeometryRect {
                        x: rect.x as i32,
                        y: rect.y as i32,
                        width: rect.width as i32,
                        height: rect.height as i32,
                    })
                    .collect();
                tracing::info!(
                    regions = self.shell_holes.len(),
                    "buracos do shell atualizados"
                );
            }
            _ => tracing::debug!("mensagem de IPC sem efeito na geometria"),
        }
    }

    pub fn apply_geometry_transactions(&mut self, shell_surface: &WlSurface) {
        if !self.geometry.pending.is_empty() {
            tracing::debug!(
                surface = ?shell_surface.id(),
                shell = ?self.shell_surface.as_ref().map(Resource::id),
                "commit observado com geometria pendente"
            );
        }
        if self.shell_surface.as_ref() != Some(shell_surface) {
            return;
        }
        let ready = self.geometry.ready();
        let had_ready = !ready.is_empty();
        for (serial, pending) in ready {
            self.geometry.pending.remove(&serial);
            let Some(window) = self
                .space
                .elements()
                .find(|window| window_app_id(window).as_deref() == Some(&pending.window))
                .cloned()
            else {
                tracing::warn!(
                    serial,
                    window = pending.window,
                    "janela da transação não existe"
                );
                continue;
            };
            // Smithay interpreta a localização de `map_element` como a posição
            // da window geometry (área visível do SDK), não do buffer.
            self.space
                .map_element(window, (pending.rect.x, pending.rect.y), false);
            let applied_at = Instant::now();
            let request_to_apply_us =
                applied_at.duration_since(pending.requested_at).as_micros() as u64;
            let ack_to_apply_us = pending
                .acknowledged_at
                .map(|acknowledged| applied_at.duration_since(acknowledged).as_micros() as u64)
                .unwrap_or(0);
            self.geometry.applied_count += 1;
            self.geometry.last_applied = Some(GeometryApplied {
                serial,
                rect: pending.rect,
                request_to_apply_us,
                ack_to_apply_us,
            });
            tracing::info!(
                serial,
                window = pending.window,
                x = pending.rect.x,
                y = pending.rect.y,
                request_to_apply_us,
                ack_to_apply_us,
                "geometria aplicada no commit do shell"
            );
        }
        if had_ready {
            self.raise_shell();
        }
        if self
            .geometry
            .stop_after
            .is_some_and(|target| self.geometry.applied_count >= target)
        {
            tracing::info!(
                transactions = self.geometry.applied_count,
                "ensaio de geometria concluído"
            );
            self.loop_signal.stop();
        }
    }
}

impl Compositor {
    /// Entrega um evento do compositor (grab, menu, pedido de estado) ao host
    /// e, por ele, à política do desktop no SDK.
    pub fn send_event(&self, event: Event) {
        if self.ipc_clients.is_empty() {
            return;
        }
        tracing::info!(?event, "evento enviado ao host");
        let Ok(packet) = fw_ipc::messages::encode(&ShellMessage::Event(event)) else {
            return;
        };
        for client in &self.ipc_clients {
            if let Err(error) = client.send(&packet) {
                tracing::warn!(%error, "falha ao enviar evento ao host");
            }
        }
    }

    /// Publica o estado das janelas (incluindo `decorations`) para o host e,
    /// por ele, para o store do SDK.
    pub fn send_snapshot(&self) {
        if self.ipc_clients.is_empty() {
            return;
        }
        let windows: Vec<WindowSnapshot> = self
            .space
            .elements()
            .filter_map(|window| {
                let toplevel = window.toplevel()?;
                let surface = toplevel.wl_surface();
                if self.shell_surface.as_ref() == Some(surface) {
                    return None;
                }
                let (app_id, title) = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|data| data.lock().ok())
                        .map(|data| (data.app_id.clone(), data.title.clone()))
                })?;
                let decoration = self
                    .surface_decorations
                    .get(&surface.id().to_string())
                    .copied();
                let geometry = self.space.element_geometry(window)?;
                // `geometry` é o retângulo visível declarado pelo cliente;
                // `bufferInsets` é a margem até a borda do buffer (sombra CSD).
                // Smithay já devolve `geometry` recortada ao bbox.
                let (geometry_loc, geometry_size) = with_states(surface, |states| {
                    states
                        .cached_state
                        .get::<SurfaceCachedState>()
                        .current()
                        .geometry
                        .map(|rect| (rect.loc, rect.size))
                })
                .unwrap_or((window.geometry().loc, window.geometry().size));
                let bbox = window.bbox();
                let insets = Insets {
                    left: geometry_loc.x.max(0) as f64,
                    top: geometry_loc.y.max(0) as f64,
                    right: (bbox.size.w - geometry_loc.x - geometry_size.w).max(0) as f64,
                    bottom: (bbox.size.h - geometry_loc.y - geometry_size.h).max(0) as f64,
                };
                let flags = self
                    .window_flags
                    .get(&surface.id().to_string())
                    .copied()
                    .unwrap_or_default();
                // Cliente que não negocia desenha a própria moldura.
                let decorations = decoration.unwrap_or(WireDecoration::Client);
                Some(WindowSnapshot {
                    id: surface.id().to_string(),
                    app_id: app_id.unwrap_or_default(),
                    title: title.unwrap_or_default(),
                    icon: String::new(),
                    pid: 0,
                    kind: WindowKind::Toplevel,
                    parent_id: None,
                    modal: false,
                    workspace_id: "ws-1".into(),
                    output_id: "output-0".into(),
                    geometry: fw_ipc::messages::Rect {
                        x: f64::from(geometry.loc.x),
                        y: f64::from(geometry.loc.y),
                        width: f64::from(geometry.size.w),
                        height: f64::from(geometry.size.h),
                    },
                    buffer_insets: insets,
                    restore_geometry: self.restore_geometry.get(&surface.id().to_string()).map(
                        |rect| fw_ipc::messages::Rect {
                            x: f64::from(rect.x),
                            y: f64::from(rect.y),
                            width: f64::from(rect.width),
                            height: f64::from(rect.height),
                        },
                    ),
                    constraints: with_states(surface, |states| {
                        let mut cached = states.cached_state.get::<SurfaceCachedState>();
                        let cached = cached.current();
                        Constraints {
                            min_width: f64::from(cached.min_size.w),
                            min_height: f64::from(cached.min_size.h),
                            max_width: (cached.max_size.w > 0)
                                .then_some(f64::from(cached.max_size.w)),
                            max_height: (cached.max_size.h > 0)
                                .then_some(f64::from(cached.max_size.h)),
                        }
                    }),
                    focused: false,
                    minimized: flags.minimized,
                    maximized: flags.maximized,
                    fullscreen: flags.fullscreen,
                    floating: true,
                    urgent: false,
                    always_on_top: false,
                    tiled: Tiled {
                        left: false,
                        right: false,
                        top: false,
                        bottom: false,
                    },
                    decorations,
                    capabilities: Capabilities {
                        minimize: true,
                        maximize: true,
                        fullscreen: true,
                        window_menu: true,
                    },
                })
            })
            .collect();
        let work_area = self
            .space
            .outputs()
            .next()
            .and_then(|output| output.current_mode())
            .map(|mode| fw_ipc::messages::Rect {
                x: 0.0,
                y: 0.0,
                width: f64::from(mode.size.w),
                height: f64::from(mode.size.h),
            })
            .unwrap_or(fw_ipc::messages::Rect {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 800.0,
            });
        let snapshot = ShellMessage::Snapshot(Snapshot {
            version: IPC_VERSION,
            output_id: "output-0".into(),
            work_area,
            windows,
            workspaces: vec![],
            outputs: self
                .space
                .outputs()
                .map(|output| {
                    let name = output.name();
                    let mode = output.current_mode();
                    OutputSnapshot {
                        id: name.clone(),
                        name,
                        x: 0,
                        y: 0,
                        width: mode.map(|mode| mode.size.w).unwrap_or(1280),
                        height: mode.map(|mode| mode.size.h).unwrap_or(800),
                        scale: 1.0,
                        focused: true,
                        primary: true,
                    }
                })
                .collect(),
            session: SessionSnapshot {
                locked: false,
                user: String::new(),
                idle: false,
            },
        });
        let Ok(packet) = fw_ipc::messages::encode(&snapshot) else {
            return;
        };
        for client in &self.ipc_clients {
            if let Err(error) = client.send(&packet) {
                tracing::warn!(%error, "falha ao enviar snapshot ao host");
            }
        }
        tracing::debug!(
            windows = snapshot_windows(&snapshot),
            "snapshot enviado ao host"
        );
    }
}

fn snapshot_windows(message: &ShellMessage) -> usize {
    match message {
        ShellMessage::Snapshot(snapshot) => snapshot.windows.len(),
        _ => 0,
    }
}

fn window_app_id(window: &Window) -> Option<String> {
    window.toplevel().and_then(|toplevel| {
        with_states(toplevel.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .and_then(|data| data.app_id.clone())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::GeometryTransactions;
    use fw_ipc::GeometryRect;

    fn rect(x: i32) -> GeometryRect {
        GeometryRect {
            x,
            y: 140,
            width: 360,
            height: 260,
        }
    }

    #[test]
    fn only_acknowledged_transactions_become_ready_in_serial_order() {
        let mut transactions = GeometryTransactions::default();
        transactions.insert(1, "a".into(), rect(120));
        transactions.insert(2, "a".into(), rect(122));
        assert!(transactions.ready().is_empty());
        transactions.acknowledge(2);
        transactions.acknowledge(1);
        let serials: Vec<u64> = transactions
            .ready()
            .into_iter()
            .map(|(serial, _)| serial)
            .collect();
        assert_eq!(serials, [1, 2]);
    }

    #[test]
    fn invalid_and_duplicate_transactions_do_not_replace_valid_state() {
        let mut transactions = GeometryTransactions::default();
        transactions.insert(1, "a".into(), rect(120));
        transactions.insert(1, "a".into(), rect(500));
        transactions.insert(0, "a".into(), rect(500));
        assert_eq!(transactions.pending.len(), 1);
        assert_eq!(
            transactions.pending.get(&1).map(|entry| entry.rect),
            Some(rect(120))
        );
    }
}
