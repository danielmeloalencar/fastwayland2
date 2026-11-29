use std::{
    cell::RefCell, collections::BTreeMap, error::Error, io::ErrorKind, path::PathBuf,
    process::Command, rc::Rc, time::Duration,
};

use calloop::ping::{make_ping, Ping};
use smithay::{
    backend::{
        allocator::{
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{DrmDevice, DrmDeviceFd, DrmError, DrmEvent, DrmSurface, GbmBufferedSurface},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            damage::OutputDamageTracker, element::surface::WaylandSurfaceRenderElement,
            gles::GlesRenderer, Bind,
        },
        session::{libseat::LibSeatSession, Event as SessionEvent, Session},
        udev, SwapBuffersError,
    },
    desktop::Window,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            EventLoop,
        },
        drm::{
            control::{connector, crtc, Device as ControlDevice, Mode as DrmMode},
            Device as BasicDevice,
        },
        input::Libinput,
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};

use crate::{CalloopData, Compositor};

type BufferedSurface = GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, u64>;
pub type SharedDrmBackend = Rc<RefCell<Option<DrmBackend>>>;

const RETRY_DELAY: Duration = Duration::from_millis(750);

/// Instrução de diagnóstico para erros que o backend de referência trata como
/// recuperação temporária (VT trocada, master revogado por outro dono).
fn is_temporary_drm_error(error: &(dyn Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(cause) = current {
        if matches!(
            cause.downcast_ref::<DrmError>(),
            Some(DrmError::DeviceInactive)
        ) {
            return true;
        }
        if matches!(
            cause.downcast_ref::<SwapBuffersError>(),
            Some(SwapBuffersError::AlreadySwapped)
        ) {
            return true;
        }
        if let Some(io_error) = cause.downcast_ref::<std::io::Error>() {
            if matches!(
                io_error.kind(),
                ErrorKind::PermissionDenied | ErrorKind::WouldBlock | ErrorKind::Interrupted
            ) {
                return true;
            }
        }
        // `SwapBuffersError::TemporaryFailure` e os erros do GBM são apenas
        // invólucros; `source()` alcança o `DrmError`/`io::Error` interno.
        current = cause.source();
    }
    false
}

fn error_chain(error: &(dyn Error + 'static)) -> String {
    let mut causes = Vec::new();
    let mut current = Some(error);
    while let Some(cause) = current {
        causes.push(cause.to_string());
        current = cause.source();
    }
    causes.join(" <- ")
}

fn errno_of(error: &(dyn Error + 'static)) -> String {
    let mut current = Some(error);
    while let Some(cause) = current {
        if let Some(io_error) = cause.downcast_ref::<std::io::Error>() {
            return io_error
                .raw_os_error()
                .map(|code| format!("errno={code} kind={:?}", io_error.kind()))
                .unwrap_or_else(|| format!("kind={:?}", io_error.kind()));
        }
        current = cause.source();
    }
    "errno=ausente".to_string()
}

fn foreground_vt() -> String {
    match Command::new("fgconsole").output() {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }
        Ok(output) => format!("falha status={}", output.status),
        Err(error) => format!("falha ao consultar: {error}"),
    }
}

fn libseat_backend() -> String {
    std::env::var("LIBSEAT_BACKEND").unwrap_or_else(|_| "auto".to_string())
}

pub struct DrmBackend {
    session: LibSeatSession,
    input: Libinput,
    device: DrmDevice,
    restore_state: KmsRestoreState,
    surface: BufferedSurface,
    renderer: GlesRenderer,
    output: Output,
    damage_tracker: OutputDamageTracker,
    crtc: crtc::Handle,
    submitted_frames: u64,
    vblanks: u64,
    pending_frame_callbacks: BTreeMap<u64, Vec<Window>>,
    retry: Ping,
    retry_pending: bool,
    paused: bool,
}

impl DrmBackend {
    fn render(&mut self, data: &mut CalloopData) -> Result<(), Box<dyn Error>> {
        if !self.device.is_active() || !self.session.is_active() || self.paused {
            return Ok(());
        }

        let (sync, damage) = {
            let (mut buffer, age) = self.surface.next_buffer()?;
            let mut framebuffer = self.renderer.bind(&mut buffer)?;
            let result = smithay::desktop::space::render_output::<
                _,
                WaylandSurfaceRenderElement<GlesRenderer>,
                _,
                _,
            >(
                &self.output,
                &mut self.renderer,
                &mut framebuffer,
                1.0,
                age as usize,
                [&data.state.space],
                &[],
                &mut self.damage_tracker,
                [0.02, 0.08, 0.15, 1.0],
            )?;
            (result.sync, result.damage.cloned())
        };

        let frame = self.submitted_frames + 1;
        self.surface.queue_buffer(Some(sync), damage, frame)?;
        self.pending_frame_callbacks.insert(
            frame,
            data.state.space.elements().cloned().collect::<Vec<_>>(),
        );
        self.submitted_frames = frame;
        if frame == 1 {
            tracing::info!("primeiro quadro DRM submetido ao KMS");
        }
        data.display_handle.flush_clients()?;
        Ok(())
    }

    fn send_frame_callbacks(
        &mut self,
        frame: u64,
        data: &mut CalloopData,
    ) -> Result<(), Box<dyn Error>> {
        let Some(windows) = self.pending_frame_callbacks.remove(&frame) else {
            tracing::warn!(frame, "quadro DRM concluído sem snapshot de callbacks");
            return Ok(());
        };
        if !windows.is_empty() {
            tracing::debug!(
                frame,
                windows = windows.len(),
                "callbacks do quadro DRM enviados após VBlank"
            );
        }
        let state = &mut data.state;
        for window in windows {
            window.send_frame(
                &self.output,
                state.start_time.elapsed(),
                Some(Duration::ZERO),
                |_, _| Some(self.output.clone()),
            );
        }
        state.space.refresh();
        state.popups.cleanup();
        data.display_handle.flush_clients()?;
        Ok(())
    }

    fn vblank(&mut self, data: &mut CalloopData) {
        let frame = match self.surface.frame_submitted() {
            Ok(Some(frame)) => {
                self.vblanks += 1;
                tracing::debug!(
                    frame,
                    vblanks = self.vblanks,
                    submitted_frames = self.submitted_frames,
                    "VBlank DRM concluiu quadro submetido"
                );
                if self.vblanks == 1 || self.vblanks % 60 == 0 {
                    tracing::info!(frame, vblanks = self.vblanks, "marco de apresentação DRM");
                }
                frame
            }
            Ok(None) => {
                tracing::warn!("VBlank DRM sem quadro pendente; evento ignorado");
                return;
            }
            Err(error) => {
                self.record_failure(data, "page_flip/frame_submitted", &error);
                return;
            }
        };
        if let Err(error) = self.send_frame_callbacks(frame, data) {
            self.record_failure(data, "callbacks de quadro", error.as_ref());
            return;
        }
        if let Err(error) = self.render(data) {
            self.record_failure(data, "render no VBlank", error.as_ref());
        }
    }

    fn log_state(&self, stage: &str) {
        tracing::info!(
            stage,
            device_active = self.device.is_active(),
            session_active = self.session.is_active(),
            foreground_vt = foreground_vt(),
            libseat_backend = libseat_backend(),
            paused = self.paused,
            "estado DRM/libseat instrumentado"
        );
    }

    /// Registra errno/estado e transforma apenas perdas transitórias em pausa.
    /// Erros de contexto/cliente continuam encerrando o loop, como antes.
    fn record_failure(
        &mut self,
        data: &mut CalloopData,
        stage: &str,
        error: &(dyn Error + 'static),
    ) {
        let temporary = is_temporary_drm_error(error);
        let chain = error_chain(error);
        let errno = errno_of(error);
        tracing::error!(
            stage,
            %error,
            error_chain = %chain,
            errno = %errno,
            device_active = self.device.is_active(),
            session_active = self.session.is_active(),
            foreground_vt = foreground_vt(),
            libseat_backend = libseat_backend(),
            temporary,
            "falha DRM instrumentada"
        );
        if !temporary {
            data.state.loop_signal.stop();
            return;
        }
        if !self.paused {
            self.input.suspend();
            self.device.pause();
            self.paused = true;
        }
        self.schedule_retry(stage);
    }

    fn schedule_retry(&mut self, stage: &str) {
        if self.retry_pending {
            return;
        }
        self.retry_pending = true;
        tracing::warn!(
            stage,
            delay_ms = RETRY_DELAY.as_millis(),
            "perda DRM transitória: pausa temporária sem encerrar o event loop"
        );
        self.retry.ping();
    }

    /// Reativa o dispositivo após uma pausa. Falhas transitórias reaplicam a
    /// pausa; falhas de contexto encerram o loop pelo `record_failure`.
    fn resume(&mut self, data: &mut CalloopData, reason: &str) {
        if !self.session.is_active() {
            tracing::warn!(reason, "sessão libseat inativa; aguardando reativação");
            self.schedule_retry(reason);
            return;
        }
        let result = (|| -> Result<(), Box<dyn Error>> {
            self.device.activate(false)?;
            self.surface.surface().reset_state()?;
            self.input
                .resume()
                .map_err(|()| "falha ao retomar libinput".to_string())?;
            Ok(())
        })();
        if let Err(error) = result {
            self.record_failure(data, reason, error.as_ref());
            return;
        }
        self.paused = false;
        self.retry_pending = false;
        tracing::info!(reason, "dispositivo DRM e libinput reativados");
        self.log_state(reason);
        if let Err(error) = self.render(data) {
            self.record_failure(data, reason, error.as_ref());
        }
    }

    fn shutdown(mut self) -> Result<(), Box<dyn Error>> {
        self.input.suspend();
        self.log_state("início do shutdown DRM");
        if self.session.is_active() {
            // A sonda local de 2026-11-29 mostrou `clear_state` e `set_crtc`
            // com EPERM mesmo sem `PauseSession`: o fd não era master. Tentar
            // reaquisição apenas no teardown não reintroduz a pré-condição
            // fatal de inicialização, que o kernel pode conceder depois.
            match self.device.device_fd().acquire_master_lock() {
                Ok(()) => tracing::info!("master DRM readquirido antes da restauração"),
                Err(error) => tracing::warn!(
                    %error,
                    errno = %errno_of(&error),
                    foreground_vt = foreground_vt(),
                    "não foi possível readquirir DRM master no shutdown"
                ),
            }
        }
        if self.paused && self.session.is_active() {
            if let Err(error) = self.device.activate(false) {
                tracing::warn!(%error, "não foi possível reativar DRM para restaurar o KMS");
            } else {
                self.paused = false;
            }
        }
        // A superfície precisa desfazer nosso modeset antes de religarmos o
        // framebuffer anterior; o dispositivo permanece ativo e agora tentou
        // reaquisição de master.
        drop(self.surface);
        let result = self.restore_state.restore(&self.device);
        if result.is_ok() {
            // A restauração explícita substitui o Drop atômico defeituoso do
            // Smithay 0.7. pause evita uma segunda restauração inválida e
            // devolve o master antes da troca de VT.
            self.device.pause();
        }
        result
    }
}

struct KmsCrtcState {
    crtc: crtc::Handle,
    framebuffer: smithay::reexports::drm::control::framebuffer::Handle,
    position: (u32, u32),
    mode: DrmMode,
    connectors: Vec<connector::Handle>,
}

/// Estado legado mínimo necessário para religar o console após o clear_state
/// das superfícies Smithay. O Drop atômico do Smithay 0.7 não é utilizado:
/// ele devolve inclusive propriedades imutáveis/legadas e o kernel o rejeita.
struct KmsRestoreState {
    crtcs: Vec<KmsCrtcState>,
}

impl KmsRestoreState {
    fn capture(device: &DrmDeviceFd) -> Result<Self, Box<dyn Error>> {
        let resources = device.resource_handles()?;
        let mut crtcs = Vec::new();
        for crtc in resources.crtcs() {
            let info = device.get_crtc(*crtc)?;
            let Some(mode) = info.mode() else {
                continue;
            };
            let framebuffer = info.framebuffer().ok_or_else(|| {
                format!("CRTC {crtc:?} tinha modo ativo sem framebuffer para restaurar")
            })?;
            let mut connectors = Vec::new();
            for connector_handle in resources.connectors() {
                let connector = device.get_connector(*connector_handle, false)?;
                let Some(encoder_handle) = connector.current_encoder() else {
                    continue;
                };
                if device.get_encoder(encoder_handle)?.crtc() == Some(*crtc) {
                    connectors.push(*connector_handle);
                }
            }
            if connectors.is_empty() {
                return Err(format!(
                    "CRTC {crtc:?} tinha modo ativo sem conectores para restaurar"
                )
                .into());
            }
            crtcs.push(KmsCrtcState {
                crtc: *crtc,
                framebuffer,
                position: info.position(),
                mode,
                connectors,
            });
        }
        if crtcs.is_empty() {
            return Err(
                "nenhum CRTC/framebuffer anterior foi capturado; KMS não será alterado".into(),
            );
        }
        tracing::info!(
            crtcs = crtcs.len(),
            "estado KMS anterior capturado antes do modeset"
        );
        Ok(Self { crtcs })
    }

    fn restore(&self, device: &DrmDevice) -> Result<(), Box<dyn Error>> {
        for state in &self.crtcs {
            device
                .set_crtc(
                    state.crtc,
                    Some(state.framebuffer),
                    state.position,
                    &state.connectors,
                    Some(state.mode),
                )
                .map_err(|error| {
                    format!(
                        "falha ao restaurar CRTC {:?}/framebuffer {:?}: {error}",
                        state.crtc, state.framebuffer
                    )
                })?;
            tracing::info!(
                crtc = ?state.crtc,
                framebuffer = ?state.framebuffer,
                connectors = state.connectors.len(),
                "CRTC/framebuffer anterior restaurado"
            );
        }
        tracing::info!("estado KMS anterior restaurado explicitamente via CRTC/framebuffer");
        Ok(())
    }
}

struct OutputSelection {
    connector: connector::Info,
    crtc: crtc::Handle,
    mode: DrmMode,
}

fn select_output(device: &DrmDevice) -> Result<OutputSelection, Box<dyn Error>> {
    let resources = device.resource_handles()?;
    for connector_handle in resources.connectors() {
        let connector = match device.get_connector(*connector_handle, false) {
            Ok(connector) => connector,
            Err(error) => {
                tracing::warn!(%error, ?connector_handle, "falha ao consultar conector DRM");
                continue;
            }
        };
        if connector.state() != connector::State::Connected || connector.modes().is_empty() {
            continue;
        }
        let Some(mode) = connector.modes().first().copied() else {
            continue;
        };

        let current_crtc = connector
            .current_encoder()
            .and_then(|encoder| device.get_encoder(encoder).ok())
            .and_then(|encoder| encoder.crtc());
        let crtc = if let Some(crtc) = current_crtc {
            Some(crtc)
        } else {
            connector.encoders().iter().find_map(|encoder| {
                device.get_encoder(*encoder).ok().and_then(|encoder| {
                    resources
                        .filter_crtcs(encoder.possible_crtcs())
                        .first()
                        .copied()
                })
            })
        };
        if let Some(crtc) = crtc {
            return Ok(OutputSelection {
                connector,
                crtc,
                mode,
            });
        }
    }
    Err("nenhum conector DRM conectado com modo e CRTC compatíveis".into())
}

fn drm_path(session: &LibSeatSession) -> Result<PathBuf, Box<dyn Error>> {
    if let Some(path) = std::env::var_os("FW_DRM_DEVICE") {
        return Ok(PathBuf::from(path));
    }
    udev::primary_gpu(session.seat())?.ok_or_else(|| {
        format!(
            "nenhum dispositivo DRM encontrado no seat {}",
            session.seat()
        )
        .into()
    })
}

pub fn init_drm(
    event_loop: &mut EventLoop<CalloopData>,
    data: &mut CalloopData,
) -> Result<(), Box<dyn Error>> {
    let (session, session_notifier) = LibSeatSession::new()?;
    if !session.is_active() {
        return Err(
            "a sessão libseat não está ativa; execute o backend DRM diretamente em uma TTY ativa"
                .into(),
        );
    }
    let path = drm_path(&session)?;
    let mut session_for_open = session.clone();
    let fd = session_for_open.open(&path, OFlags::RDWR | OFlags::CLOEXEC)?;
    let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));
    // Não transformar o ioctl inicial SET_MASTER em pré-condição fatal: no
    // upstream 0.7 ele pode falhar mesmo quando o kernel concede master
    // automaticamente no primeiro modeset. Os page flips/VBlanks verificados
    // pelo runner são a evidência de que a sessão pode apresentar.
    let restore_state = KmsRestoreState::capture(&drm_fd).inspect_err(|error| {
        tracing::error!(
            error_chain = %error_chain(error.as_ref()),
            errno = %errno_of(error.as_ref()),
            foreground_vt = foreground_vt(),
            libseat_backend = libseat_backend(),
            "falha ao capturar estado KMS anterior"
        );
    })?;
    let (mut device, device_notifier) = DrmDevice::new(drm_fd, true)?;
    let selection = select_output(&device)?;
    let connector_name = selection.connector.to_string();
    let physical_size = selection
        .connector
        .size()
        .map(|(width, height)| (width as i32, height as i32))
        .unwrap_or((0, 0));
    let (width, height) = selection.mode.size();
    let mode = Mode {
        size: (i32::from(width), i32::from(height)).into(),
        refresh: (selection.mode.vrefresh() * 1000) as i32,
    };
    let output = Output::new(
        connector_name.clone(),
        PhysicalProperties {
            size: physical_size.into(),
            subpixel: Subpixel::Unknown,
            make: "fast-wayland".into(),
            model: "DRM/KMS".into(),
        },
    );
    let _global = output.create_global::<Compositor>(&data.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    data.state.space.map_output(&output, (0, 0));

    let drm_surface: DrmSurface = device.create_surface(
        selection.crtc,
        selection.mode,
        &[selection.connector.handle()],
    )?;
    let gbm = GbmDevice::new(device.device_fd().clone())?;
    let renderer = fw_drm_sys::create_renderer(gbm.clone())?;
    let formats = renderer
        .egl_context()
        .dmabuf_render_formats()
        .iter()
        .copied()
        .collect::<Vec<_>>();
    let allocator = GbmAllocator::new(gbm, GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
    let surface = GbmBufferedSurface::new(
        drm_surface,
        allocator,
        &[Fourcc::Argb8888, Fourcc::Xrgb8888],
        formats,
    )?;

    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input
        .udev_assign_seat(&session.seat())
        .map_err(|()| "falha ao associar libinput ao seat da sessão")?;
    let input_backend = LibinputInputBackend::new(input.clone());

    let damage_tracker = OutputDamageTracker::from_output(&output);
    let (retry, retry_source) = make_ping()?;
    let backend: SharedDrmBackend = Rc::new(RefCell::new(Some(DrmBackend {
        session,
        input,
        device,
        restore_state,
        surface,
        renderer,
        output,
        damage_tracker,
        crtc: selection.crtc,
        submitted_frames: 0,
        vblanks: 0,
        pending_frame_callbacks: BTreeMap::new(),
        retry,
        retry_pending: false,
        paused: false,
    })));
    data.drm_backend = Some(Rc::clone(&backend));

    let device_backend = Rc::clone(&backend);
    event_loop.handle().insert_source(
        device_notifier,
        move |event, metadata, data| match event {
            DrmEvent::VBlank(crtc) => {
                let mut slot = device_backend.borrow_mut();
                let Some(backend) = slot.as_mut() else {
                    return;
                };
                if crtc == backend.crtc {
                    if let Some(metadata) = metadata {
                        tracing::trace!(sequence = metadata.sequence, "evento de página KMS");
                    }
                    backend.vblank(data);
                }
            }
            DrmEvent::Error(error) => {
                let mut slot = device_backend.borrow_mut();
                let Some(backend) = slot.as_mut() else {
                    return;
                };
                backend.record_failure(data, "evento de erro do dispositivo DRM", &error);
            }
        },
    )?;

    let session_backend = Rc::clone(&backend);
    event_loop
        .handle()
        .insert_source(session_notifier, move |event, _, data| {
            let mut slot = session_backend.borrow_mut();
            let Some(backend) = slot.as_mut() else {
                return;
            };
            match event {
                SessionEvent::PauseSession => {
                    backend.log_state("sessão libseat pausada");
                    tracing::info!("sessão libseat pausada; dispositivos DRM/libinput suspensos");
                    backend.input.suspend();
                    backend.device.pause();
                    backend.paused = true;
                    backend.log_state("após pausa da sessão");
                }
                SessionEvent::ActivateSession => {
                    backend.log_state("sessão libseat reativada");
                    backend.resume(data, "reativação da sessão libseat");
                }
            }
        })?;

    event_loop
        .handle()
        .insert_source(input_backend, |event, _, data| {
            data.state.process_input_event(event);
        })?;

    let retry_backend = Rc::clone(&backend);
    event_loop
        .handle()
        .insert_source(retry_source, move |_, _, data| {
            let mut slot = retry_backend.borrow_mut();
            let Some(backend) = slot.as_mut() else {
                return;
            };
            if !backend.retry_pending || !backend.paused {
                return;
            }
            backend.retry_pending = false;
            backend.resume(data, "retomada após pausa temporária");
        })?;

    let initial_backend = Rc::clone(&backend);
    event_loop
        .handle()
        .insert_source(Timer::immediate(), move |_, _, data| {
            let mut slot = initial_backend.borrow_mut();
            if let Some(backend) = slot.as_mut() {
                if let Err(error) = backend.render(data) {
                    backend.record_failure(data, "quadro DRM inicial", error.as_ref());
                }
            }
            TimeoutAction::Drop
        })?;

    let atomic = backend
        .borrow()
        .as_ref()
        .map(|backend| backend.device.is_atomic());
    tracing::info!(
        device = %path.display(),
        connector = %connector_name,
        width,
        height,
        refresh_hz = selection.mode.vrefresh(),
        atomic,
        foreground_vt = foreground_vt(),
        libseat_backend = libseat_backend(),
        "backend DRM/KMS + libseat + libinput pronto"
    );
    Ok(())
}

pub fn shutdown(data: &mut CalloopData) -> Result<(), Box<dyn Error>> {
    let Some(shared) = data.drm_backend.take() else {
        return Ok(());
    };
    let backend = shared.borrow_mut().take();
    if let Some(backend) = backend {
        backend.shutdown()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{errno_of, error_chain, is_temporary_drm_error};
    use smithay::backend::{drm::DrmError, SwapBuffersError};
    use std::io::{self, ErrorKind};

    #[test]
    fn perda_de_master_e_dispositivo_inativo_sao_temporarios() {
        let inactive: Box<dyn std::error::Error> = Box::new(DrmError::DeviceInactive);
        assert!(is_temporary_drm_error(inactive.as_ref()));
        assert!(is_temporary_drm_error(&io::Error::from_raw_os_error(13)));
        assert!(is_temporary_drm_error(&SwapBuffersError::AlreadySwapped));
    }

    #[test]
    fn broken_pipe_nao_e_perda_de_master() {
        let error = io::Error::from(ErrorKind::BrokenPipe);
        assert!(!is_temporary_drm_error(&error));
    }

    #[test]
    fn errno_e_cadeia_sao_instrumentados() {
        let error = io::Error::from_raw_os_error(13);
        assert!(errno_of(&error).contains("errno=13"));
        assert!(error_chain(&error).contains("Permission denied"));
    }
}
