use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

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
    utils::{Point, Rectangle, Size},
    wayland::{
        compositor::with_states,
        shell::xdg::{SurfaceCachedState, ToplevelSurface, XdgToplevelSurfaceData},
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

/// Descarta uma conexão morta da lista de destinos. Mantida como função livre
/// sobre o `Vec` para ser testável sem sockets: `Arc::ptr_eq` é o que
/// distingue a conexão que caiu das vivas.
fn drop_client<T>(clients: &mut Vec<Arc<T>>, dead: &Arc<T>) {
    clients.retain(|client| !Arc::ptr_eq(client, dead));
}

impl Compositor {
    /// Remove um host/IPC que caiu. Sem isto a entrada fica no `Vec` para
    /// sempre: cada `send_snapshot`/`send_event` tenta entregar num socket
    /// morto, vazando fd e enchendo o log (38.987 linhas de "Broken pipe" no
    /// ensaio do Gate G1 em DRM, 2 avisos por quadro com 2 hosts mortos).
    pub fn forget_ipc_client(&mut self, stream: &Arc<fw_ipc::Seqpacket>) {
        let before = self.ipc_clients.len();
        drop_client(&mut self.ipc_clients, stream);
        if self.ipc_clients.len() != before {
            tracing::info!(clients = self.ipc_clients.len(), "destino IPC removido");
        }
    }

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
                                        data.state.forget_ipc_client(stream);
                                        return Ok(PostAction::Remove);
                                    }
                                    Err(error)
                                        if error.kind() == std::io::ErrorKind::WouldBlock =>
                                    {
                                        break;
                                    }
                                    Err(error) => {
                                        tracing::warn!(%error, "falha ao ler IPC de geometria");
                                        data.state.forget_ipc_client(stream);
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

    fn toplevel_for(&self, id: &str) -> Option<ToplevelSurface> {
        self.space.elements().find_map(|window| {
            let toplevel = window.toplevel()?;
            (toplevel.wl_surface().id().to_string() == id).then(|| toplevel.clone())
        })
    }

    /// Comandos do shell privilegiado. A política roda no JS, mas o efeito
    /// (fechar, maximizar, mover…) tem de ser aplicado aqui no compositor.
    fn handle_desktop_command(&mut self, command: Command) {
        match command {
            Command::Close { window } => {
                if let Some(toplevel) = self.toplevel_for(&window) {
                    toplevel.send_close();
                    tracing::info!(window, "close enviado ao cliente");
                } else {
                    tracing::warn!(window, "close para janela inexistente");
                }
            }
            Command::Minimize { window } => {
                // Não marcar `minimized` ainda: primeiro o compositor copia a
                // moldura e o SDK esconde o DOM. Só no commit seguinte a janela
                // deixa de ser desenhada, sem quadro de moldura vazia.
                let output = self.output_of_window_id(&window);
                self.grab_capture_pending = Some((window.clone(), false, output));
                self.window_geometry_targets.remove(&window);
                tracing::info!(window, "minimize iniciado pelo shell");
            }
            Command::ToggleMaximize { window } => {
                let expanded = self
                    .window_flags
                    .get(&window)
                    .is_some_and(|flags| flags.maximized || flags.fullscreen);
                if let Some(toplevel) = self.toplevel_for(&window) {
                    self.apply_window_state(&toplevel, !expanded, false);
                }
            }
            Command::ToggleFullscreen { window } => {
                let expanded = self
                    .window_flags
                    .get(&window)
                    .is_some_and(|flags| flags.maximized || flags.fullscreen);
                if let Some(toplevel) = self.toplevel_for(&window) {
                    self.apply_window_state(&toplevel, false, !expanded);
                }
            }
            Command::Focus { window } | Command::Raise { window } => {
                self.minimize_pending = None;
                if let Some(flags) = self.window_flags.get_mut(&window) {
                    if flags.minimized {
                        self.grab_release_pending =
                            Some((window.clone(), std::time::Instant::now()));
                    }
                    flags.minimized = false;
                }
                let window_element = self
                    .space
                    .elements()
                    .find(|candidate| {
                        candidate.toplevel().is_some_and(|toplevel| {
                            toplevel.wl_surface().id().to_string() == window
                        })
                    })
                    .cloned();
                if let Some(window_element) = window_element {
                    // `raise()` do SDK promete trazer a janela para a frente;
                    // sem raise_element o comando só dava foco de teclado.
                    self.space.raise_element(&window_element, true);
                }
                if let Some(toplevel) = self.toplevel_for(&window) {
                    if let Some(keyboard) = self.seat.get_keyboard() {
                        keyboard.set_focus(
                            self,
                            Some(toplevel.wl_surface().clone()),
                            smithay::utils::SERIAL_COUNTER.next_serial(),
                        );
                        tracing::info!(window, "foco de teclado pedido pelo shell");
                    }
                }
                self.send_snapshot();
            }
            Command::StartMove { window } => {
                self.start_shell_drag(&window, fw_ipc::messages::GrabKind::Move, None);
            }
            Command::StartResize { window, edge } => {
                self.start_shell_drag(&window, fw_ipc::messages::GrabKind::Resize, Some(edge));
            }
            Command::GrabHidden { window } => {
                // Confirmação do DOM depois do evento `snapshot`: só agora o
                // compositor pode capturar o fundo limpo no próximo commit.
                let Some(capture) = self.resize_capture.as_mut() else {
                    return;
                };
                if capture.window != window {
                    tracing::warn!(
                        window,
                        ativo = %capture.window,
                        "ack de moldura escondida de outra janela"
                    );
                    return;
                }
                if capture.stage != crate::state::ResizeCaptureStage::WaitHidden {
                    return;
                }
                let output = capture.output.clone();
                capture.stage = crate::state::ResizeCaptureStage::WaitCommit;
                capture.armed_commit = self.shell_commits.get(&output).copied().unwrap_or(0);
                tracing::debug!(
                    window,
                    output,
                    commit = capture.armed_commit,
                    "moldura escondida confirmada; fundo limpo armado"
                );
            }
            Command::ShowMenu { window, at } => {
                self.send_event(Event::WindowMenu {
                    window,
                    at: fw_ipc::messages::Point { x: at.x, y: at.y },
                });
            }
            other => tracing::debug!(?other, "comando do shell sem efeito no compositor"),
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
            ShellMessage::Command { command, .. } => self.handle_desktop_command(command),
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
            ShellMessage::Regions(message) => {
                let mut ids = HashSet::new();
                let regions = message
                    .regions
                    .into_iter()
                    .filter(|region| {
                        let rect = region.rect;
                        let valid = !region.id.is_empty()
                            && ids.insert(region.id.clone())
                            && rect.x.is_finite()
                            && rect.y.is_finite()
                            && rect.width.is_finite()
                            && rect.height.is_finite()
                            && rect.width > 0.0
                            && rect.height > 0.0
                            && region.radius.is_finite()
                            && (0.0..=256.0).contains(&region.radius);
                        if !valid {
                            tracing::warn!(id = region.id, "região inválida do shell rejeitada");
                        }
                        valid
                    })
                    .collect::<Vec<_>>();
                self.shell_regions
                    .insert(message.output_id.clone(), regions);
                match message.work_area {
                    Some(area)
                        if area.x.is_finite()
                            && area.y.is_finite()
                            && area.width.is_finite()
                            && area.height.is_finite()
                            && area.width > 0.0
                            && area.height > 0.0 =>
                    {
                        self.work_areas.insert(message.output_id.clone(), area);
                    }
                    Some(_) => tracing::warn!(
                        output = message.output_id,
                        "área útil inválida do shell rejeitada"
                    ),
                    None => {
                        self.work_areas.remove(&message.output_id);
                    }
                }
                tracing::debug!(
                    output = message.output_id,
                    work_area = ?self.work_areas.get(&message.output_id),
                    "área útil do shell recebida"
                );
                let wanted = self
                    .shell_regions
                    .values()
                    .flatten()
                    .filter_map(|region| region.window.clone())
                    .collect::<HashSet<_>>();
                self.shell_region_window_geometries
                    .retain(|window, _| wanted.contains(window));
                // A base precisa ser a geometria que o React usou ao medir o
                // DOM, não a posição atual no instante em que o IPC chegou.
                // Durante um grab esses valores diferem; usar `current` aqui
                // fazia uma moldura atrasada saltar de volta e piscar.
                let published = self
                    .shell_regions
                    .values()
                    .flatten()
                    .filter(|region| {
                        region.kind == fw_ipc::messages::ShellRegionKind::Frame
                            && region.passthrough
                            && region.window.is_some()
                    })
                    .map(|region| {
                        (
                            region.window.clone().unwrap_or_default(),
                            GeometryRect {
                                x: region.rect.x.round() as i32,
                                y: region.rect.y.round() as i32,
                                width: region.rect.width.round() as i32,
                                height: region.rect.height.round() as i32,
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                for (id, geometry) in published {
                    self.shell_region_window_geometries.insert(id, geometry);
                }
                // Compatibilidade com páginas antigas que ainda não publicam
                // um Window.Surface mensurável: usa a geometria atual uma vez.
                let current = self
                    .space
                    .elements()
                    .filter_map(|window| {
                        let toplevel = window.toplevel()?;
                        let id = toplevel.wl_surface().id().to_string();
                        if !wanted.contains(&id)
                            || self.shell_region_window_geometries.contains_key(&id)
                        {
                            return None;
                        }
                        let geometry = self.space.element_geometry(window)?;
                        Some((
                            id,
                            GeometryRect {
                                x: geometry.loc.x,
                                y: geometry.loc.y,
                                width: geometry.size.w,
                                height: geometry.size.h,
                            },
                        ))
                    })
                    .collect::<Vec<_>>();
                for (id, geometry) in current {
                    self.shell_region_window_geometries.insert(id, geometry);
                }
                let published = self.shell_regions.get(&message.output_id).cloned();
                tracing::info!(
                    output = message.output_id,
                    regions = published.as_ref().map_or(0, Vec::len),
                    "regiões do shell atualizadas"
                );
                tracing::debug!(?published, "detalhe das regiões do shell");
            }
            _ => tracing::debug!("mensagem de IPC sem efeito na geometria"),
        }
    }

    pub fn apply_geometry_transactions(&mut self, shell_surface: &WlSurface) {
        if !self.geometry.pending.is_empty() {
            tracing::debug!(
                surface = ?shell_surface.id(),
                shell = self.is_shell_surface(shell_surface),
                "commit observado com geometria pendente"
            );
        }
        if !self.is_shell_surface(shell_surface) {
            return;
        }
        let ready = self.geometry.ready();
        let applied = !ready.is_empty();
        for (serial, pending) in ready {
            self.geometry.pending.remove(&serial);
            let Some(window) = self
                .space
                .elements()
                .find(|window| {
                    window.toplevel().is_some_and(|toplevel| {
                        toplevel.wl_surface().id().to_string() == pending.window
                    }) || window_app_id(window).as_deref() == Some(&pending.window)
                })
                .cloned()
            else {
                tracing::warn!(
                    serial,
                    window = pending.window,
                    "janela da transação não existe"
                );
                continue;
            };
            // Uma transação de geometria (por exemplo `WindowState.restore()`)
            // também torna a janela visível novamente.
            if let Some(toplevel) = window.toplevel() {
                let id = toplevel.wl_surface().id().to_string();
                self.minimize_pending = None;
                if let Some(flags) = self.window_flags.get_mut(&id) {
                    if flags.minimized {
                        self.grab_release_pending = Some((id.clone(), Instant::now()));
                    }
                    flags.minimized = false;
                }
            }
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
        if applied {
            self.send_snapshot();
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
        let output_id = self.primary_output_id();
        let windows: Vec<WindowSnapshot> = self
            .space
            .elements()
            .filter_map(|window| {
                let toplevel = window.toplevel()?;
                let surface = toplevel.wl_surface();
                // O shell é privilegiado e ocupa o output inteiro: nunca deve
                // aparecer como janela na política (nem antes do app_id ser
                // anunciado pelo cliente).
                if self.is_shell_surface(surface) || self.is_privileged_surface(surface) {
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
                let id = surface.id().to_string();
                let actual = self.space.element_geometry(window)?;
                // Durante maximize/restore o Space já tem a nova posição, mas
                // o tamanho só muda no commit do cliente. Publicar a geometria
                // transitória fazia o shell desenhar a moldura com tamanho
                // errado até outro evento; publica a geometria alvo até lá.
                let geometry = match self.window_geometry_targets.get(&id) {
                    Some(target)
                        if *target
                            != GeometryRect {
                                x: actual.loc.x,
                                y: actual.loc.y,
                                width: actual.size.w,
                                height: actual.size.h,
                            } =>
                    {
                        Rectangle::new(
                            Point::from((target.x, target.y)),
                            Size::from((target.width, target.height)),
                        )
                    }
                    _ => actual,
                };
                // Toplevels criados para ativação (GTK) podem nunca comitar
                // buffer: ficam com 0x0 e viravam um botão fantasma na barra.
                if geometry.size.w == 0 || geometry.size.h == 0 {
                    return None;
                }
                // O output é o REAL da janela e a geometria é local dele: o
                // SDK posiciona janelas dentro da página do próprio output.
                let window_output = self.window_output_id(window);
                let origin = self.output_origin(&window_output);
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
                    output_id: window_output,
                    geometry: fw_ipc::messages::Rect {
                        x: f64::from(geometry.loc.x - origin.x),
                        y: f64::from(geometry.loc.y - origin.y),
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
        let work_area = self.work_area(&output_id);
        let primary_output = output_id.clone();
        let snapshot = ShellMessage::Snapshot(Snapshot {
            version: IPC_VERSION,
            output_id,
            work_area,
            windows,
            workspaces: vec![],
            outputs: self
                .space
                .outputs()
                .map(|output| {
                    let name = output.name();
                    let mode = output.current_mode();
                    let location = self.space.output_geometry(output).map(|geo| geo.loc);
                    let primary = name == primary_output;
                    OutputSnapshot {
                        id: name.clone(),
                        name,
                        x: location.map(|loc| loc.x).unwrap_or(0),
                        y: location.map(|loc| loc.y).unwrap_or(0),
                        width: mode.map(|mode| mode.size.w).unwrap_or(1280),
                        height: mode.map(|mode| mode.size.h).unwrap_or(800),
                        scale: 1.0,
                        focused: primary,
                        primary,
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
    use super::{drop_client, GeometryTransactions};
    use fw_ipc::GeometryRect;
    use std::sync::Arc;

    #[test]
    fn dead_ipc_destinations_are_removed_without_touching_the_live_ones() {
        let live_a = Arc::new(1_u8);
        let dead = Arc::new(2_u8);
        let live_b = Arc::new(3_u8);
        let mut clients = vec![Arc::clone(&live_a), Arc::clone(&dead), Arc::clone(&live_b)];
        drop_client(&mut clients, &dead);
        assert_eq!(clients.len(), 2);
        assert!(clients.iter().any(|client| Arc::ptr_eq(client, &live_a)));
        assert!(clients.iter().any(|client| Arc::ptr_eq(client, &live_b)));
        assert!(!clients.iter().any(|client| Arc::ptr_eq(client, &dead)));
    }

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
