use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    error::Error,
    io::ErrorKind,
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::Duration,
};

use calloop::ping::{make_ping, Ping};
use smithay::{
    backend::{
        allocator::{
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
            DrmDevice, DrmDeviceFd, DrmError, DrmEvent,
        },
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::gles::GlesRenderer,
        session::{libseat::LibSeatSession, Event as SessionEvent, Session},
        udev::{self, UdevBackend, UdevEvent},
        SwapBuffersError,
    },
    desktop::Window,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            EventLoop,
        },
        drm::control::{connector, crtc, Device as ControlDevice, Mode as DrmMode, ModeTypeFlags},
        input::Libinput,
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};

use crate::{
    scene::{build_elements_for_output, FwRenderElement},
    CalloopData, Compositor,
};

type ScanoutAllocator = GbmAllocator<DrmDeviceFd>;
type ScanoutExporter = GbmFramebufferExporter<DrmDeviceFd>;
type ScanoutManager = DrmOutputManager<ScanoutAllocator, ScanoutExporter, u64, DrmDeviceFd>;
type ScanoutOutput = DrmOutput<ScanoutAllocator, ScanoutExporter, u64, DrmDeviceFd>;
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

/// Cor com que o CRTC limpa o quadro antes de compor.
///
/// Num desktop em funcionamento ela não deveria aparecer — a página do shell
/// cobre o output inteiro — mas o que uma faixa exposta mostra é exatamente o
/// que deixou de ser pintado, por isso ela importa. O verde claro usado desde
/// a M1-08 era instrumentação ("o CRTC está desenhando"); num desktop real é
/// um defeito à vista. O padrão é um escuro neutro, e os ensaios de DRM que
/// ainda usam verde como evidência visual explicitam `FW_DRM_CLEAR_COLOR`.
pub fn clear_color() -> [f32; 4] {
    std::env::var("FW_DRM_CLEAR_COLOR")
        .ok()
        .and_then(|value| parse_hex_color(&value))
        .unwrap_or([0.045, 0.055, 0.07, 1.0])
}

/// `#rrggbb` (com ou sem `#`). Alfa sempre 1: a cor de limpeza é opaca.
fn parse_hex_color(value: &str) -> Option<[f32; 4]> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    let mut channels = [0.0f32; 3];
    for (index, channel) in channels.iter_mut().enumerate() {
        let byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).ok()?;
        *channel = f32::from(byte) / 255.0;
    }
    Some([channels[0], channels[1], channels[2], 1.0])
}

/// Output gerenciado pelo backend, com o global para poder removê-lo no hotplug.
pub struct ManagedOutput {
    name: String,
    crtc: crtc::Handle,
    output: Output,
    global: smithay::reexports::wayland_server::backend::GlobalId,
}

/// Diferença de outputs entre duas varreduras, mantida pura para testes.
fn output_changes(current: &[String], found: &[String]) -> (Vec<usize>, Vec<usize>) {
    let removed = current
        .iter()
        .enumerate()
        .filter_map(|(index, name)| (!found.contains(name)).then_some(index))
        .collect();
    let added = found
        .iter()
        .enumerate()
        .filter_map(|(index, name)| (!current.contains(name)).then_some(index))
        .collect();
    (removed, added)
}

pub struct DrmBackend {
    session: LibSeatSession,
    input: Libinput,
    /// Gerencia todos os CRTCs do dispositivo em conjunto: um `DrmOutput` por
    /// conector, cada um com seu próprio swapchain e scanout.
    output_manager: ScanoutManager,
    restore_state: KmsRestoreState,
    /// Um surface de scanout por CRTC conectado.
    scanout_outputs: HashMap<crtc::Handle, ScanoutOutput>,
    /// Outputs lógicos correspondentes, para elementos e callbacks de quadro.
    dm_outputs: HashMap<crtc::Handle, Output>,
    renderer: GlesRenderer,
    /// Todos os outputs conectados no início; o primeiro é o alvo de scanout.
    managed_outputs: Vec<ManagedOutput>,
    /// Posições já vistas, para que um monitor reconectado volte ao seu lugar.
    output_memory: HashMap<String, (i32, i32)>,
    submitted_frames: u64,
    /// Captura sequencial opt-in (evidência visual do Gate G1). Inerte sem
    /// `FW_COMPOSITOR_CAPTURE_SERIES`; grava PPM por output em subdiretórios.
    capture_series: Option<crate::capture::CaptureSeries>,
    capture_redraws: u64,
    /// Último quadro efetivamente apresentado em VBlank. Usado para rotular
    /// os convites de frame: o número sempre corresponde a um VBlank real.
    last_vblank_frame: u64,
    /// CRTCs que já apresentaram ao menos um quadro nesta sessão.
    presented_crtcs: HashSet<crtc::Handle>,
    vblanks: u64,
    retry: Ping,
    retry_pending: bool,
    paused: bool,
}

impl DrmBackend {
    /// Renderiza e agenda o scanout de **todos** os outputs conectados.
    /// Cada CRTC tem seu próprio `DrmOutput` (swapchain), mas compartilham o
    /// renderer e o gerenciador de dispositivo — exatamente o desenho da
    /// referência, sem copiar código (GPL-3.0).
    fn render(&mut self, data: &mut CalloopData) -> Result<(), Box<dyn Error>> {
        let crtcs: Vec<crtc::Handle> = self.scanout_outputs.keys().copied().collect();
        for crtc in crtcs {
            self.render_output(crtc, data)?;
        }
        Ok(())
    }

    fn render_output(
        &mut self,
        crtc: crtc::Handle,
        data: &mut CalloopData,
    ) -> Result<(), Box<dyn Error>> {
        if !self.output_manager.device().is_active() || !self.session.is_active() || self.paused {
            return Ok(());
        }
        {
            let Some(output) = self.dm_outputs.get(&crtc).cloned() else {
                return Ok(());
            };
            let elements =
                build_elements_for_output(&mut data.state, &mut self.renderer, &output, true)?;
            let Some(scanout) = self.scanout_outputs.get_mut(&crtc) else {
                return Ok(());
            };
            let rendered = scanout.render_frame(
                &mut self.renderer,
                &elements,
                // Cor de limpeza do CRTC. Num desktop ela não devia aparecer:
                // a página do shell cobre o output inteiro. O verde claro era a
                // instrumentação da M1-08 ("o CRTC desenha"); num desktop real
                // é um defeito visível, então o padrão é escuro neutro e os
                // ensaios que usam verde como evidência explicitam
                // `FW_DRM_CLEAR_COLOR`.
                clear_color(),
                FrameFlags::DEFAULT,
            )?;
            if rendered.is_empty {
                return Ok(());
            }
            if let Some(series) = self.capture_series.as_mut() {
                self.capture_redraws += 1;
                let redraws = self.capture_redraws;
                if redraws % series.every == 0 && series.captured < series.max {
                    series.captured += 1;
                    let path = series
                        .directory
                        .join(output.name())
                        .join(series.filename(redraws));
                    let size = output
                        .current_mode()
                        .map(|mode| mode.size)
                        .unwrap_or_default();
                    if let Err(error) = crate::capture::capture_elements(
                        &mut self.renderer,
                        &elements,
                        size,
                        clear_color(),
                        &path,
                    ) {
                        tracing::error!(%error, output = output.name(), "falha ao capturar série DRM");
                    }
                }
            }
            self.submitted_frames += 1;
            let frame = self.submitted_frames;
            scanout.queue_frame(frame)?;
            if frame == 1 {
                tracing::info!(?crtc, "primeiro quadro DRM submetido ao KMS");
            }
            data.display_handle.flush_clients()?;
        }
        Ok(())
    }

    /// Convida os clientes a pintarem. Segue o relógio do compositor, não o
    /// VBlank: um cliente que só pinta quando é convidado não gera dano, e sem
    /// dano o `DrmCompositor` não agenda quadro nem produz VBlank — o sistema
    /// travaria esperando um callback que nunca chega (observado no ensaio
    /// M1-09 com `DrmOutputManager`).
    fn send_frame_callbacks(&mut self, data: &mut CalloopData) -> Result<(), Box<dyn Error>> {
        let windows: Vec<Window> = data.state.space.elements().cloned().collect();
        let Some(output) = self.dm_outputs.values().next().cloned() else {
            return Ok(());
        };
        let frame = self.last_vblank_frame.max(1);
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
                &output,
                state.start_time.elapsed(),
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
        state.space.refresh();
        state.popups.cleanup();
        data.display_handle.flush_clients()?;
        Ok(())
    }

    fn vblank(&mut self, crtc: crtc::Handle, data: &mut CalloopData) {
        let Some(scanout) = self.scanout_outputs.get_mut(&crtc) else {
            tracing::warn!(?crtc, "VBlank de CRTC sem scanout registrado");
            return;
        };
        match scanout.frame_submitted() {
            Ok(Some(frame)) => {
                self.vblanks += 1;
                self.last_vblank_frame = self.last_vblank_frame.max(frame);
                if self.presented_crtcs.insert(crtc) {
                    tracing::info!(?crtc, frame, "scanout ativo neste CRTC");
                }
                tracing::debug!(
                    ?crtc,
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
        if let Err(error) = self.render_output(crtc, data) {
            self.record_failure(data, "render no VBlank", error.as_ref());
        }
    }

    fn log_state(&self, stage: &str) {
        tracing::info!(
            stage,
            device_active = self.output_manager.device().is_active(),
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
            device_active = self.output_manager.device().is_active(),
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
            self.output_manager.pause();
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
            self.output_manager.device_mut().activate(false)?;
            for output in self.scanout_outputs.values() {
                output.reset_buffers();
            }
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
        if self.paused && self.session.is_active() {
            if let Err(error) = self.output_manager.device_mut().activate(false) {
                tracing::warn!(%error, "não foi possível reativar DRM para restaurar o KMS");
            } else {
                self.paused = false;
            }
        }
        // Não chamar SET/DROP_MASTER: o fd veio da libseat e o daemon é o dono
        // do master. `DrmDeviceFd::new` já decidiu `privileged=false` quando o
        // ioctl inicial falhou, então pause/activate/Drop não mexem no master.
        // Restaurar ANTES de dropar a superfície evita o `clear_state` dela
        // (outro modeset) por cima do estado que acabamos de devolver.
        let result = self.restore_state.restore(self.output_manager.device());
        // Mesmo em falha, tornar o dispositivo inativo impede que o Drop da
        // superfície tente um `clear_state` adicional sem master.
        self.output_manager.pause();
        // Libera os swapchains/surfaces antes de derrubar o manager: o Drop
        // atômico do Smithay não deve fazer modeset por cima da restauração.
        self.scanout_outputs.clear();
        self.dm_outputs.clear();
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

#[derive(Clone, Debug)]
struct OutputSelection {
    connector: connector::Info,
    crtc: crtc::Handle,
    mode: DrmMode,
    /// Posição lógica do output no espaço do compositor.
    location: (i32, i32),
    /// Nome estável derivado da interface e do índice do conector.
    name: String,
}

/// Um conector com `non-desktop` é um HMD, não um monitor: não deve virar output
/// nem tomar um CRTC. Verificado na referência (GPL, apenas comportamento).
fn is_non_desktop(device: &DrmDevice, handle: connector::Handle) -> bool {
    let Ok(properties) = device.get_properties(handle) else {
        return false;
    };
    for (property, value) in properties {
        if let Ok(info) = device.get_property(property) {
            if info.name().to_str() == Ok("non-desktop") {
                return value != 0;
            }
        }
    }
    false
}

/// Posição de um output: a lembrada tem precedência (um monitor que volta não
/// troca de lugar com o vizinho); senão vai à direita de tudo que já está mapeado.
/// Mantido puro para ser testável sem hardware.
fn resolve_output_position(remembered: Option<(i32, i32)>, right_edge: i32) -> (i32, i32) {
    remembered.unwrap_or((right_edge, 0))
}

fn select_outputs(
    device: &DrmDevice,
    remembered: &HashMap<String, (i32, i32)>,
) -> Result<Vec<OutputSelection>, Box<dyn Error>> {
    let resources = device.resource_handles()?;
    let mut connectors: Vec<connector::Info> = resources
        .connectors()
        .iter()
        .filter_map(|handle| {
            // `true` força o kernel a sondar o conector: sem isso um monitor
            // recém-conectado pode continuar reportando `Disconnected`.
            match device.get_connector(*handle, true) {
                Ok(info) => Some(info),
                Err(error) => {
                    tracing::warn!(%error, ?handle, "falha ao sondar conector DRM");
                    None
                }
            }
        })
        .filter(|info| info.state() == connector::State::Connected)
        .filter(|info| !is_non_desktop(device, info.handle()))
        .collect();
    // Ordem estável: a enumeração do kernel muda após DPMS/reconnect e trocar
    // a ordem troca a posição dos monitores na mesa do usuário.
    connectors.sort_by(|a, b| {
        a.interface()
            .as_str()
            .cmp(b.interface().as_str())
            .then(a.interface_id().cmp(&b.interface_id()))
    });

    let mut selections = Vec::new();
    let mut used_crtcs: Vec<crtc::Handle> = Vec::new();
    let mut right_edge: i32 = 0;
    for connector in connectors {
        let name = format!(
            "{}-{}",
            connector.interface().as_str(),
            connector.interface_id()
        );
        let mode = connector
            .modes()
            .iter()
            .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or_else(|| connector.modes().first())
            .copied();
        let Some(mode) = mode else {
            continue;
        };

        let current_crtc = connector
            .current_encoder()
            .and_then(|encoder| device.get_encoder(encoder).ok())
            .and_then(|encoder| encoder.crtc());
        let crtc = current_crtc.or_else(|| {
            connector.encoders().iter().find_map(|encoder| {
                device.get_encoder(*encoder).ok().and_then(|encoder| {
                    resources
                        .filter_crtcs(encoder.possible_crtcs())
                        .iter()
                        .find(|candidate| !used_crtcs.contains(candidate))
                        .copied()
                })
            })
        });
        let Some(crtc) = crtc else {
            tracing::warn!(connector = %connector, "sem CRTC livre para o conector");
            continue;
        };
        if used_crtcs.contains(&crtc) {
            continue;
        }
        used_crtcs.push(crtc);
        let (width, _) = mode.size();
        let location = resolve_output_position(remembered.get(&name).copied(), right_edge);
        right_edge = right_edge.max(location.0 + i32::from(width));
        selections.push(OutputSelection {
            connector,
            crtc,
            mode,
            location,
            name,
        });
    }
    if selections.is_empty() {
        return Err("nenhum conector DRM conectado com modo e CRTC compatíveis".into());
    }
    Ok(selections)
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

/// Reconcilia outputs e scanouts após um evento udev. Nunca propaga falha de
/// varredura: um conector instável não pode encerrar a sessão gráfica.
fn handle_hotplug(event: UdevEvent, backend: &SharedDrmBackend, data: &mut CalloopData) {
    let reason = match event {
        UdevEvent::Added { path, .. } => format!("udev adicionou {}", path.display()),
        UdevEvent::Changed { device_id } => format!("udev alterou {device_id}"),
        UdevEvent::Removed { device_id } => format!("udev removeu {device_id}"),
    };
    let mut slot = backend.borrow_mut();
    let Some(managed) = slot.as_mut() else {
        return;
    };
    let found = match select_outputs(managed.output_manager.device(), &managed.output_memory) {
        Ok(selections) => selections,
        Err(error) => {
            tracing::warn!(%error, %reason, "varredura de hotplug falhou; estado preservado");
            return;
        }
    };
    let current: Vec<String> = managed
        .managed_outputs
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let found_names: Vec<String> = found.iter().map(|entry| entry.name.clone()).collect();
    let (removed, added) = output_changes(&current, &found_names);
    for index in removed.into_iter().rev() {
        let entry = managed.managed_outputs.remove(index);
        // Dropar o scanout libera o CRTC antes que um conector vizinho o
        // reivindique na mesma varredura (lição do projeto de referência).
        managed.scanout_outputs.remove(&entry.crtc);
        managed.dm_outputs.remove(&entry.crtc);
        data.state
            .display_handle
            .remove_global::<crate::Compositor>(entry.global);
        data.state.space.unmap_output(&entry.output);
        managed.output_memory.remove(&entry.name);
        tracing::info!(output = entry.name, %reason, "output removido no hotplug");
    }
    for index in added {
        let selected = &found[index];
        let (mode_width, mode_height) = selected.mode.size();
        let mode = Mode {
            size: (i32::from(mode_width), i32::from(mode_height)).into(),
            refresh: (selected.mode.vrefresh() * 1000) as i32,
        };
        let output = Output::new(
            selected.name.clone(),
            PhysicalProperties {
                size: selected
                    .connector
                    .size()
                    .map(|(width, height)| (width as i32, height as i32).into())
                    .unwrap_or_default(),
                subpixel: Subpixel::Unknown,
                make: "fast-wayland".into(),
                model: "DRM/KMS".into(),
            },
        );
        let global = output.create_global::<Compositor>(&data.display_handle);
        output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            None,
            Some(selected.location.into()),
        );
        output.set_preferred(mode);
        for candidate in selected.connector.modes() {
            let candidate_mode = Mode {
                size: (i32::from(candidate.size().0), i32::from(candidate.size().1)).into(),
                refresh: (candidate.vrefresh() * 1000) as i32,
            };
            if candidate_mode != mode {
                output.add_mode(candidate_mode);
            }
        }
        let elements = DrmOutputRenderElements::<GlesRenderer, FwRenderElement>::new();
        match managed.output_manager.initialize_output(
            selected.crtc,
            selected.mode,
            &[selected.connector.handle()],
            &output,
            None,
            &mut managed.renderer,
            &elements,
        ) {
            Ok(scanout) => {
                managed.scanout_outputs.insert(selected.crtc, scanout);
                managed.dm_outputs.insert(selected.crtc, output.clone());
            }
            Err(error) => {
                // Sem scanout o output ainda é anunciado, mas não fica com
                // um CRTC preso: o próximo Changed pode tentar de novo.
                tracing::warn!(%error, output = %selected.name, "scanout do hotplug falhou");
            }
        }
        data.state.space.map_output(&output, selected.location);
        managed
            .output_memory
            .insert(selected.name.clone(), selected.location);
        managed.managed_outputs.push(ManagedOutput {
            name: selected.name.clone(),
            crtc: selected.crtc,
            output,
            global,
        });
        tracing::info!(output = %selected.connector, %reason, "output adicionado no hotplug");
    }
    data.state.send_snapshot();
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
    let (device, device_notifier) = DrmDevice::new(drm_fd, true)?;
    let selections = select_outputs(&device, &HashMap::new())?;
    let selection = selections.first().ok_or("nenhum output DRM selecionado")?;
    let connector_name = selection.connector.to_string();
    let mut managed_outputs = Vec::new();
    for selected in &selections {
        let physical_size = selected
            .connector
            .size()
            .map(|(width, height)| (width as i32, height as i32))
            .unwrap_or((0, 0));
        let (mode_width, mode_height) = selected.mode.size();
        let mode = Mode {
            size: (i32::from(mode_width), i32::from(mode_height)).into(),
            refresh: (selected.mode.vrefresh() * 1000) as i32,
        };
        let output = Output::new(
            selected.name.clone(),
            PhysicalProperties {
                size: physical_size.into(),
                subpixel: Subpixel::Unknown,
                make: "fast-wayland".into(),
                model: "DRM/KMS".into(),
            },
        );
        let global = output.create_global::<Compositor>(&data.display_handle);
        output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            None,
            Some(selected.location.into()),
        );
        output.set_preferred(mode);
        // Anunciar todos os modos: um cliente que configura monitores não pode
        // escolher uma taxa maior se só receber o modo em uso.
        for candidate in selected.connector.modes() {
            let candidate_mode = Mode {
                size: (i32::from(candidate.size().0), i32::from(candidate.size().1)).into(),
                refresh: (candidate.vrefresh() * 1000) as i32,
            };
            if candidate_mode != mode {
                output.add_mode(candidate_mode);
            }
        }
        data.state.space.map_output(&output, selected.location);
        managed_outputs.push(ManagedOutput {
            name: selected.name.clone(),
            crtc: selected.crtc,
            output,
            global,
        });
    }
    let (width, height) = selection.mode.size();
    tracing::info!(outputs = managed_outputs.len(), "outputs DRM mapeados");

    let gbm = GbmDevice::new(device.device_fd().clone())?;
    let mut renderer = fw_drm_sys::create_renderer(gbm.clone())?;
    let renderer_formats = renderer
        .egl_context()
        .dmabuf_render_formats()
        .iter()
        .copied()
        .collect::<Vec<_>>();
    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );
    let exporter = GbmFramebufferExporter::new(gbm.clone(), None);
    let mut output_manager: ScanoutManager = DrmOutputManager::new(
        device,
        allocator,
        exporter,
        Some(gbm),
        [Fourcc::Argb8888, Fourcc::Xrgb8888],
        renderer_formats,
    );
    let mut scanout_outputs = HashMap::new();
    let mut dm_outputs = HashMap::new();
    for selected in &selections {
        let output = managed_outputs
            .iter()
            .find(|entry| entry.name == selected.name)
            .map(|entry| entry.output.clone())
            .ok_or("output lógico não encontrado")?;
        let elements = DrmOutputRenderElements::<GlesRenderer, FwRenderElement>::new();
        let scanout = output_manager
            .initialize_output(
                selected.crtc,
                selected.mode,
                &[selected.connector.handle()],
                &output,
                None,
                &mut renderer,
                &elements,
            )
            .map_err(|error| format!("falha ao inicializar scanout {}: {error}", selected.name))?;
        scanout_outputs.insert(selected.crtc, scanout);
        dm_outputs.insert(selected.crtc, output);
    }

    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input
        .udev_assign_seat(&session.seat())
        .map_err(|()| "falha ao associar libinput ao seat da sessão")?;
    let input_backend = LibinputInputBackend::new(input.clone());

    let (retry, retry_source) = make_ping()?;
    let backend: SharedDrmBackend = Rc::new(RefCell::new(Some(DrmBackend {
        session,
        input,
        output_manager,
        restore_state,
        scanout_outputs,
        dm_outputs,
        renderer,
        managed_outputs,
        output_memory: selections
            .iter()
            .map(|entry| (entry.name.clone(), entry.location))
            .collect(),
        submitted_frames: 0,
        capture_series: crate::capture::CaptureSeries::from_env()?,
        capture_redraws: 0,
        last_vblank_frame: 0,
        presented_crtcs: HashSet::new(),
        vblanks: 0,
        retry,
        retry_pending: false,
        paused: false,
    })));
    data.drm_backend = Some(Rc::clone(&backend));
    if backend
        .borrow()
        .as_ref()
        .is_some_and(|entry| entry.capture_series.is_some())
    {
        tracing::info!("captura sequencial DRM ativa (FW_COMPOSITOR_CAPTURE_SERIES)");
    }

    let device_backend = Rc::clone(&backend);
    event_loop.handle().insert_source(
        device_notifier,
        move |event, metadata, data| match event {
            DrmEvent::VBlank(crtc) => {
                let mut slot = device_backend.borrow_mut();
                let Some(backend) = slot.as_mut() else {
                    return;
                };
                if backend.scanout_outputs.contains_key(&crtc) {
                    if let Some(metadata) = metadata {
                        tracing::trace!(sequence = metadata.sequence, "evento de página KMS");
                    }
                    backend.vblank(crtc, data);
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

    // Hotplug: o notificador udev avisa quando um conector/dispositivo muda.
    // A varredura é repetida e os globals de output são reconciliados; uma
    // falha na varredura é registrada e nunca derruba o compositor.
    let udev = UdevBackend::new(
        backend
            .borrow()
            .as_ref()
            .map(|entry| entry.session.seat())
            .unwrap_or_default(),
    );
    let hotplug_backend = Rc::clone(&backend);
    let hotplug = udev.and_then(|udev| {
        event_loop
            .handle()
            .insert_source(udev, move |event, _, data| {
                handle_hotplug(event, &hotplug_backend, data);
            })
            .map_err(|error| std::io::Error::other(error.to_string()))
    });
    if let Err(error) = hotplug {
        tracing::warn!(%error, "monitor udev indisponível; hotplug desativado");
    }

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
                    backend.output_manager.pause();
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

    // Relógio de quadros: convida os clientes mesmo quando nada mudou. Sem
    // isso, um `DrmCompositor` não agenda VBlank e o cliente que espera
    // `wl_surface.frame` nunca é atendido (falha observada no ensaio real).
    let clock_backend = Rc::clone(&backend);
    event_loop
        .handle()
        .insert_source(Timer::immediate(), move |_, _, data| {
            let mut slot = clock_backend.borrow_mut();
            if let Some(backend) = slot.as_mut() {
                if let Err(error) = backend.send_frame_callbacks(data) {
                    backend.record_failure(data, "relógio de quadros DRM", error.as_ref());
                    return TimeoutAction::Drop;
                }
                if let Err(error) = backend.render(data) {
                    backend.record_failure(data, "render no relógio de quadros", error.as_ref());
                }
            }
            TimeoutAction::ToDuration(Duration::from_millis(16))
        })?;

    let atomic = backend
        .borrow()
        .as_ref()
        .map(|backend| backend.output_manager.device().is_atomic());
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
    fn cor_de_limpeza_vem_de_um_hex_explicito() {
        use super::parse_hex_color;
        let green = parse_hex_color("#1fbf1f").expect("verde do ensaio M1-08");
        assert!((green[0] - 31.0 / 255.0).abs() < 1e-6);
        assert!((green[1] - 191.0 / 255.0).abs() < 1e-6);
        assert!((green[2] - 31.0 / 255.0).abs() < 1e-6);
        assert_eq!(green[3], 1.0);
        assert_eq!(parse_hex_color("1fbf1f"), parse_hex_color("#1FBF1F"));
        assert_eq!(parse_hex_color("1f"), None);
        assert_eq!(parse_hex_color("zzzzzz"), None);
    }

    #[test]
    fn outputs_sao_distribuidos_lado_a_lado() {
        use super::resolve_output_position;
        assert_eq!(resolve_output_position(None, 0), (0, 0));
        assert_eq!(resolve_output_position(None, 1920), (1920, 0));
        assert_eq!(resolve_output_position(Some((0, 0)), 1920), (0, 0));
    }

    #[test]
    fn hotplug_reconcilia_sem_panico() {
        use super::output_changes;
        let current = ["HDMI-A-1".to_string(), "DP-1".to_string()];
        let found = ["DP-1".to_string(), "DP-2".to_string()];
        assert_eq!(output_changes(&current, &found), (vec![0], vec![1]));
        assert_eq!(output_changes(&current, &current), (vec![], vec![]));
        let empty: Vec<String> = Vec::new();
        assert_eq!(output_changes(&empty, &found), (vec![], vec![0, 1]));
    }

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
