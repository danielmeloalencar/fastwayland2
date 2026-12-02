use std::{collections::HashMap, error::Error, ffi::OsString, sync::Arc};

use fw_ipc::{
    messages::{Rect, ShellRegion, ShellRegionKind},
    GeometryRect,
};
use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{keyboard::XkbConfig, pointer::CursorImageStatus, Seat, SeatState},
    reexports::{
        calloop::{generic::Generic, EventLoop, Interest, LoopSignal, Mode, PostAction},
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as KdeDefaultMode,
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
            Display, DisplayHandle, Resource,
        },
    },
    utils::{Logical, Point},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        cursor_shape::CursorShapeManagerState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::{
            kde::decoration::KdeDecorationState, xdg::decoration::XdgDecorationState,
            xdg::XdgShellState,
        },
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};

use crate::{
    config::{Config, DecorationPolicy},
    geometry::GeometryTransactions,
    CalloopData,
};

/// Cópia da página WebKit feita no início de um grab, antes de o SDK esconder
/// a moldura. O compositor move esta imagem sem depender de um novo commit.
#[derive(Clone)]
pub(crate) struct GrabShellSnapshot {
    pub window: String,
    pub buffer: MemoryRenderBuffer,
    /// Retângulos publicados (moldura e buraco da superfície) no instante da
    /// cópia. A origem do crop durante o grab TEM de ser congelada aqui: o
    /// `committed_regions` acompanha a geometria alvo do resize, mas a cópia
    /// só tem pixels até o tamanho original — usá-lo amostraria preto.
    pub frame_source: Rect,
    pub surface_source: Rect,
    /// Amostras de pixels dentro da moldura copiada. O compositor compara com
    /// o buffer vivo para saber se o commit já é o da página sem a moldura.
    pub samples: Vec<FrameSample>,
}

/// `(offset no buffer, rgba)` de um ponto dentro da moldura.
pub(crate) type FrameSample = (usize, [u8; 4]);

/// Página do shell capturada com a moldura redimensionada escondida. As faixas
/// expostas pelo encolhimento amostram este buffer em vez do último commit do
/// WebKit, que ainda contém a moldura/sombra antigas (rastro do resize).
pub(crate) struct ResizeBackground {
    pub output: String,
    pub buffer: MemoryRenderBuffer,
}

/// Estágio do handshake que produz o fundo limpo de um resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResizeCaptureStage {
    /// Moldura ainda não copiada; o shell não deve esconder nada.
    Snapshot,
    /// Cópia feita e evento `Snapshot` entregue; espera o shell confirmar.
    WaitHidden,
    /// Shell confirmou; o próximo commit já pode ser a página sem a moldura.
    WaitCommit,
    /// Fundo capturado; espera o commit com a moldura visível de novo.
    WaitResumeCommit,
}

pub(crate) struct ResizeCapture {
    pub window: String,
    pub output: String,
    pub edge: Option<fw_ipc::messages::Edge>,
    pub stage: ResizeCaptureStage,
    /// `shell_commits` no instante do ack/da captura: somente um commit
    /// posterior pode ser usado, o anterior ainda pode ter a moldura.
    pub armed_commit: u64,
    pub started_at: std::time::Instant,
}

pub struct Compositor {
    pub start_time: std::time::Instant,
    pub socket_name: OsString,
    pub shell_socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub space: Space<Window>,
    /// Superfície do shell (host) de cada output, pelo nome real do output.
    /// ARCHITECTURE §2: um `fw-shell-host` por output; o supervisor acompanha
    /// o hotplug. Um único `Option` sobrescreveria o host do segundo monitor.
    pub shell_surfaces: HashMap<String, WlSurface>,
    /// Último toplevel mapeado, usado apenas pela instrumentação do spike M0-09.
    pub spike_last_mapped: Option<WlSurface>,
    /// Buracos legados dos spikes M0-06/M0-07.
    pub shell_holes: Vec<GeometryRect>,
    /// Regiões tipadas da ADR-007, indexadas pelo nome do output.
    pub shell_regions: HashMap<String, Vec<fw_ipc::messages::ShellRegion>>,
    /// Regiões correspondentes ao último buffer WebKit commitado. O destino
    /// usa `shell_regions`; a origem do crop só avança aqui, no commit.
    pub shell_committed_regions: HashMap<String, Vec<fw_ipc::messages::ShellRegion>>,
    /// Área útil por output, publicada pela política do desktop via `Regions`.
    pub work_areas: HashMap<String, Rect>,
    pub shell_region_ids: HashMap<String, smithay::backend::renderer::element::Id>,
    /// Geometria do cliente no instante em que cada região DOM foi publicada.
    /// A diferença para a posição atual move a moldura junto durante um grab.
    pub shell_region_window_geometries: HashMap<String, GeometryRect>,
    /// Janela cuja moldura precisa ser copiada no próximo quadro, com o output
    /// dela e o sinalizador que distingue um grab (evento `grab`/`snapshot`) de
    /// um minimize (`frameCaptured`). O output é obrigatório: com dois outputs,
    /// o primeiro a compor não pode consumir a pendência do outro — a página
    /// errada dá origem de recorte `0×0` e a decoração some durante o arrasto
    /// (visto no Gate G1 com kate em DP-3).
    pub grab_capture_pending: Option<(String, bool, String)>,
    /// Pixels da página no instante em que o grab começou.
    pub grab_shell_snapshot: Option<GrabShellSnapshot>,
    /// Handshake do fundo limpo no resize com decoração do servidor.
    pub resize_capture: Option<ResizeCapture>,
    /// Página sem a moldura do resize, usada no plano de fundo até o commit
    /// final do shell (inclui o intervalo pós-release).
    pub resize_background: Option<ResizeBackground>,
    /// Commits do shell por output. O resize usa o contador para só capturar
    /// um buffer posterior ao ack do DOM (nunca um commit já em trânsito).
    pub shell_commits: HashMap<String, u64>,
    /// Fim do grab aguardando o commit que torna a moldura do DOM visível.
    pub grab_release_pending: Option<(String, std::time::Instant)>,
    /// Soltura de botão adiada pelo fim de um grab de arrasto: reentregue
    /// pelo caminho normal de input assim que o mutex do ponteiro é liberado.
    pub pending_grab_release: Option<(u32, Point<f64, Logical>, u32)>,
    /// Minimize aguardando o commit em que o DOM já escondeu a moldura.
    pub minimize_pending: Option<(String, std::time::Instant)>,
    /// Geometria alvo publicada no snapshot enquanto o cliente ainda não
    /// comita o novo tamanho (maximize/restore movem a janela no Space antes
    /// do commit do buffer). Sem isso o shell recebe posição nova com tamanho
    /// antigo e a moldura fica com tamanho errado até outro evento.
    pub window_geometry_targets: HashMap<String, GeometryRect>,
    /// Geometria alvo (dirigida pelo ponteiro) de um resize em curso. A cópia
    /// congelada da moldura é realocada para este alvo a cada quadro, seguindo
    /// o ponteiro sem atraso; o 9-slice mantém texto/botões em tamanho natural.
    pub resize_targets: HashMap<String, GeometryRect>,
    pub decoration_policy: DecorationPolicy,
    /// Conexões IPC ativas para envio de snapshot/patch ao host.
    pub ipc_clients: Vec<Arc<fw_ipc::Seqpacket>>,
    /// Último modo negociado por superfície (o protocolo KDE chama unset_mode
    /// e o Smithay limpa o campo antes do snapshot).
    pub surface_decorations: HashMap<String, fw_ipc::messages::DecorationMode>,
    /// Estados de janela aplicados pelo compositor (o xdg-shell não tem estado
    /// para minimizado e o snapshot precisa dos três sinais de forma estável).
    pub window_flags: HashMap<String, WindowFlags>,
    /// Geometria visível antes de maximizar/fullscreen, para restaurar depois.
    pub restore_geometry: HashMap<String, GeometryRect>,
    pub geometry: GeometryTransactions,
    pub loop_signal: LoopSignal,
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    /// Global do spike M0-09: criado sempre, invisível sem `FW_CSD_SPIKE=1`.
    /// O field precisa viver para manter o global; o acesso é feito pelo
    /// delegate do Smithay, não por leitura direta.
    #[allow(dead_code)]
    pub xdg_decoration_state: XdgDecorationState,
    pub kde_decoration_state: KdeDecorationState,
    pub shm_state: ShmState,
    pub _output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Compositor>,
    /// Global wp_cursor_shape_manager_v1; clientes informam o formato do cursor.
    #[allow(dead_code)]
    pub cursor_shape_state: CursorShapeManagerState,
    /// O que o cliente pediu para desenhar no ponteiro (superfície, nome CSS ou
    /// nada). No DRM não existe cursor do sistema: o compositor é o único que
    /// pode desenhá-lo, e é isso que `scene::pointer_cursor_element` faz.
    pub cursor_image: CursorImageStatus,
    /// Hotspot declarado pela superfície de cursor, em coordenadas lógicas.
    pub cursor_hotspot: Point<i32, Logical>,
    /// Tema XCursor do sistema para os nomes CSS (`XCURSOR_THEME`/`XCURSOR_SIZE`).
    pub cursor_theme: crate::cursor::Theme,
    /// Identidade estável do elemento do cursor no damage tracker: sem ela cada
    /// quadro apresentaria o ponteiro como um elemento novo.
    pub cursor_element_id: smithay::backend::renderer::element::Id,
    pub data_device_state: DataDeviceState,
    pub popups: PopupManager,
    pub seat: Seat<Self>,
}

impl Compositor {
    pub fn new(
        event_loop: &mut EventLoop<CalloopData>,
        display: Display<Self>,
        config: &Config,
    ) -> Result<Self, Box<dyn Error>> {
        let display_handle = display.handle();
        let compositor_state = CompositorState::new::<Self>(&display_handle);
        let xdg_shell_state = XdgShellState::new::<Self>(&display_handle);
        // Decoração é capacidade de produção desde M1-06; M0-09 só introduziu
        // a instrumentação, não a existência dos globals.
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&display_handle);
        let kde_decoration_state =
            KdeDecorationState::new::<Self>(&display_handle, KdeDefaultMode::Client);
        let shm_state = ShmState::new::<Self>(&display_handle, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&display_handle);
        let mut seat_state = SeatState::new();
        let data_device_state = DataDeviceState::new::<Self>(&display_handle);
        let mut seat = seat_state.new_wl_seat(&display_handle, &config.seat_name);
        let keymap = XkbConfig {
            rules: "evdev",
            model: "pc105",
            layout: config.keymap.layout(),
            variant: config.keymap.variant(),
            options: None,
        };
        seat.add_keyboard(
            keymap,
            config.keyboard_repeat.delay.into(),
            config.keyboard_repeat.rate.into(),
        )?;
        seat.add_pointer();
        let cursor_shape_state = CursorShapeManagerState::new::<Self>(&display_handle);

        let (socket_name, shell_socket_name) = Self::init_wayland_listener(display, event_loop)?;
        let loop_signal = event_loop.get_signal();
        Ok(Self {
            start_time: std::time::Instant::now(),
            socket_name,
            shell_socket_name,
            display_handle,
            space: Space::default(),
            shell_surfaces: HashMap::new(),
            spike_last_mapped: None,
            shell_holes: Vec::new(),
            shell_regions: HashMap::new(),
            shell_committed_regions: HashMap::new(),
            work_areas: HashMap::new(),
            shell_region_ids: HashMap::new(),
            shell_region_window_geometries: HashMap::new(),
            grab_capture_pending: None,
            grab_shell_snapshot: None,
            resize_capture: None,
            resize_background: None,
            shell_commits: HashMap::new(),
            grab_release_pending: None,
            pending_grab_release: None,
            minimize_pending: None,
            window_geometry_targets: HashMap::new(),
            resize_targets: HashMap::new(),
            decoration_policy: config.decorations,
            ipc_clients: Vec::new(),
            surface_decorations: HashMap::new(),
            window_flags: HashMap::new(),
            restore_geometry: HashMap::new(),
            geometry: GeometryTransactions::from_env(),
            loop_signal,
            compositor_state,
            xdg_shell_state,
            xdg_decoration_state,
            kde_decoration_state,
            shm_state,
            _output_manager_state: output_manager_state,
            seat_state,
            cursor_shape_state,
            cursor_image: CursorImageStatus::default_named(),
            cursor_hotspot: Point::from((0, 0)),
            cursor_theme: crate::cursor::Theme::from_env(),
            cursor_element_id: smithay::backend::renderer::element::Id::new(),
            data_device_state,
            popups: PopupManager::default(),
            seat,
        })
    }

    fn init_wayland_listener(
        display: Display<Self>,
        event_loop: &mut EventLoop<CalloopData>,
    ) -> Result<(OsString, OsString), Box<dyn Error>> {
        let listening_socket = ListeningSocketSource::new_auto()?;
        let socket_name = listening_socket.socket_name().to_os_string();
        let shell_listener = ListeningSocketSource::new_auto()?;
        let shell_socket_name = shell_listener.socket_name().to_os_string();
        let loop_handle = event_loop.handle();

        loop_handle.insert_source(listening_socket, |client_stream, _, data| {
            if let Err(error) = data
                .display_handle
                .insert_client(client_stream, Arc::new(ClientState::default()))
            {
                tracing::error!(%error, "falha ao aceitar cliente Wayland");
            }
        })?;
        // Socket reservado ao shell: clientes comuns nunca o veem. O plano do
        // shell é identificado pelo ClientState deste listener, não por app_id.
        loop_handle.insert_source(shell_listener, |client_stream, _, data| {
            if let Err(error) = data.display_handle.insert_client(
                client_stream,
                Arc::new(ClientState {
                    privileged: true,
                    ..ClientState::default()
                }),
            ) {
                tracing::error!(%error, "falha ao aceitar cliente Wayland privilegiado");
            }
        })?;

        loop_handle.insert_source(
            Generic::new(display, Interest::READ, Mode::Level),
            |_, display, data| {
                if let Err(error) = fw_ipc::dispatch_clients(display, &mut data.state) {
                    tracing::error!(%error, "falha ao despachar clientes Wayland");
                    data.state.loop_signal.stop();
                }
                if let Err(error) = data.display_handle.flush_clients() {
                    tracing::error!(%error, "falha ao enviar eventos após dispatch");
                }
                Ok(PostAction::Continue)
            },
        )?;
        Ok((socket_name, shell_socket_name))
    }

    /// Identificação do plano do shell pelo socket privilegiado, não por
    /// `app_id` (qualquer cliente pode mentir o app_id).
    pub fn is_privileged_surface(&self, surface: &WlSurface) -> bool {
        let Ok(client) = self.display_handle.get_client(surface.id()) else {
            return false;
        };
        client
            .get_data::<ClientState>()
            .is_some_and(|state| state.privileged)
    }

    /// Superfície do shell daquele output, se o host já anunciou fullscreen.
    pub fn shell_surface_for(&self, output_name: &str) -> Option<WlSurface> {
        self.shell_surfaces.get(output_name).cloned()
    }

    /// Verdadeiro para qualquer superfície de shell já registrada.
    pub fn is_shell_surface(&self, surface: &WlSurface) -> bool {
        self.shell_surfaces.values().any(|entry| entry == surface)
    }

    /// Output real da janela pelo id da superfície raiz. Os pedidos que chegam
    /// sem a [`Window`] (minimize por comando, minimize do xdg-shell) precisam
    /// dele para marcar a pendência de cópia no output certo.
    pub fn output_of_window_id(&self, window_id: &str) -> String {
        self.space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface().id().to_string() == window_id)
            })
            .map(|window| self.window_output_id(window))
            .unwrap_or_else(|| self.primary_output_id())
    }

    /// Output ao qual a superfície de shell está associada.
    pub fn shell_output_of(&self, surface: &WlSurface) -> Option<String> {
        self.shell_surfaces
            .iter()
            .find_map(|(name, entry)| (entry == surface).then(|| name.clone()))
    }

    /// Output real da janela: o que contém o centro da geometria no Space.
    /// Snapshots, grabs e maximize precisam do output da janela, não do
    /// primeiro da lista (o segundo monitor tem nome e origem próprios).
    pub fn window_output_id(&self, window: &Window) -> String {
        if let Some(geometry) = self.space.element_geometry(window) {
            let center = (
                geometry.loc.x + geometry.size.w / 2,
                geometry.loc.y + geometry.size.h / 2,
            );
            for output in self.space.outputs() {
                if let Some(output_geo) = self.space.output_geometry(output) {
                    if center.0 >= output_geo.loc.x
                        && center.0 < output_geo.loc.x + output_geo.size.w
                        && center.1 >= output_geo.loc.y
                        && center.1 < output_geo.loc.y + output_geo.size.h
                    {
                        return output.name();
                    }
                }
            }
        }
        self.primary_output_id()
    }

    /// Origem do output no espaço global do compositor.
    pub fn output_origin(&self, output_name: &str) -> Point<i32, Logical> {
        self.space
            .outputs()
            .find(|output| output.name() == output_name)
            .and_then(|output| self.space.output_geometry(output))
            .map(|geometry| geometry.loc)
            .unwrap_or_default()
    }

    /// Devolve a superfície do shell junto com a ORIGEM dela no espaço, como
    /// `smithay::input::pointer` espera: o `wl_pointer.motion` é calculado
    /// internamente como `event.location - origem`. Devolver a coordenada
    /// local do ponteiro aqui fazia o WebKit receber sempre (0,0), sem hover
    /// nem clique na taskbar.
    fn shell_focus(
        &self,
        output_name: &str,
        output_loc: Point<i32, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let surface = self.shell_surface_for(output_name)?;
        let origin = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == &surface)
            })
            .and_then(|window| {
                let geometry = self.space.element_geometry(window)?;
                Some(geometry.loc - window.geometry().loc)
            })
            .unwrap_or(output_loc);
        Some((surface, origin.to_f64()))
    }

    /// Id do output usado no IPC. snapshots, janelas, eventos de grab e as
    /// regiões publicadas pelo SDK precisam concordar: o React filtra janelas
    /// por `window.outputId === output.id`.
    pub(crate) fn primary_output_id(&self) -> String {
        self.space
            .outputs()
            .next()
            .map(|output| output.name())
            .unwrap_or_else(|| "output-0".into())
    }

    /// Área livre do output: o retângulo publicado pelo SDK when disponível,
    /// ou o modo inteiro antes da primeira publicação.
    pub(crate) fn work_area(&self, output_name: &str) -> Rect {
        self.work_areas
            .get(output_name)
            .copied()
            .or_else(|| {
                self.space
                    .outputs()
                    .find(|output| output.name() == output_name)
                    .and_then(|output| output.current_mode())
                    .map(|mode| {
                        let size = mode.size.to_logical(1);
                        Rect {
                            x: 0.0,
                            y: 0.0,
                            width: f64::from(size.w),
                            height: f64::from(size.h),
                        }
                    })
            })
            .unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 800.0,
            })
    }

    pub(crate) fn region_rect(&self, region: &ShellRegion, window: &Window) -> Rect {
        let rect = region.rect;
        let Some(toplevel) = window.toplevel() else {
            return rect;
        };
        let id = toplevel.wl_surface().id().to_string();
        let Some(current) = self.space.element_geometry(window) else {
            return rect;
        };
        let current = GeometryRect {
            x: current.loc.x,
            y: current.loc.y,
            width: current.size.w,
            height: current.size.h,
        };
        // Resize em curso: a moldura e o buraco seguem a geometria ALVO dirigida
        // pelo ponteiro (não a commitada pelo cliente, que atrasa). A cópia
        // congelada realocada para o alvo segue o ponteiro sem atraso/saltos.
        if let Some(target) = self.resize_targets.get(&id).copied() {
            if let Some(rect) = self.resize_region_rect(region, window, &id, target) {
                return rect;
            }
        }
        // Molduras (frame e o buraco passthrough da superfície) são ancoradas
        // na geometria real da janela neste quadro: o retângulo publicado só
        // define o respiro (frame − surface). Publicações intermediárias com
        // posição nova e tamanho antigo (restore de maximize) não deslocam a
        // decoração.
        if region.kind == ShellRegionKind::Frame && region.window.is_some() {
            let surface = self
                .shell_regions
                .get(&self.window_output_id(window))
                .and_then(|regions| {
                    regions.iter().find(|candidate| {
                        candidate.kind == ShellRegionKind::Frame
                            && candidate.window.as_deref() == Some(id.as_str())
                            && candidate.passthrough
                    })
                })
                .map(|candidate| candidate.rect);
            if let Some(surface) = surface {
                return anchor_frame_to_window(rect, surface, current);
            }
        }
        let Some(base) = self.shell_region_window_geometries.get(&id).copied() else {
            return rect;
        };
        move_region_with_window(rect, base, current)
    }

    /// Destino de uma região durante o resize, a partir da geometria alvo e
    /// do respiro publicado (frame − superfície). O buraco da superfície vira
    /// o retângulo alvo do cliente; a moldura cresce pelo respiro em volta.
    fn resize_region_rect(
        &self,
        region: &ShellRegion,
        window: &Window,
        id: &str,
        target: GeometryRect,
    ) -> Option<Rect> {
        let output = self.window_output_id(window);
        let regions = self.shell_regions.get(&output)?;
        let frame = regions
            .iter()
            .find(|candidate| {
                candidate.kind == ShellRegionKind::Frame
                    && candidate.window.as_deref() == Some(id)
                    && !candidate.passthrough
            })?
            .rect;
        let surface = regions
            .iter()
            .find(|candidate| {
                candidate.kind == ShellRegionKind::Frame
                    && candidate.window.as_deref() == Some(id)
                    && candidate.passthrough
            })?
            .rect;
        let left = surface.x - frame.x;
        let top = surface.y - frame.y;
        let right = (frame.x + frame.width) - (surface.x + surface.width);
        let bottom = (frame.y + frame.height) - (surface.y + surface.height);
        if region.passthrough {
            Some(Rect {
                x: f64::from(target.x),
                y: f64::from(target.y),
                width: f64::from(target.width),
                height: f64::from(target.height),
            })
        } else {
            Some(Rect {
                x: f64::from(target.x) - left,
                y: f64::from(target.y) - top,
                width: f64::from(target.width) + left + right,
                height: f64::from(target.height) + top + bottom,
            })
        }
    }

    /// Espessura da decoração medida pelo DOM: (esquerda, topo, direita, base).
    /// O snapshot continua descrevendo a área do cliente; maximize desconta
    /// essas margens para que Frame + cliente caibam exatamente na work area.
    pub(crate) fn shell_decoration_insets(&self, window_id: &str) -> (f64, f64, f64, f64) {
        let output_id = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface().id().to_string() == window_id)
            })
            .map(|window| self.window_output_id(window))
            .unwrap_or_else(|| self.primary_output_id());
        let Some(regions) = self.shell_regions.get(&output_id) else {
            return (0.0, 0.0, 0.0, 0.0);
        };
        let frame = regions.iter().find(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(window_id)
                && !region.passthrough
        });
        let surface = regions.iter().find(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(window_id)
                && region.passthrough
        });
        let (Some(frame), Some(surface)) = (frame, surface) else {
            return (0.0, 0.0, 0.0, 0.0);
        };
        let frame = frame.rect;
        let surface = surface.rect;
        (
            (surface.x - frame.x).max(0.0),
            (surface.y - frame.y).max(0.0),
            (frame.x + frame.width - surface.x - surface.width).max(0.0),
            (frame.y + frame.height - surface.y - surface.height).max(0.0),
        )
    }

    pub fn surface_under(
        &self,
        position: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let typed = self.space.output_under(position).next().and_then(|output| {
            let output_loc = self.space.output_geometry(output)?.loc;
            let regions = self.shell_regions.get(&output.name())?;
            Some((output.name(), output_loc, regions))
        });

        if let Some((output_name, output_loc, regions)) = typed {
            let local = position - output_loc.to_f64();
            for region in regions.iter().rev().filter(|region| {
                region.kind == ShellRegionKind::Overlay && rect_contains(region.rect, local)
            }) {
                if !region.passthrough {
                    return self.shell_focus(&output_name, output_loc);
                }
            }

            // As molduras são desenhadas acima dos clientes (ADR-007), então
            // o hit-test delas precisa ser global: um cliente maior que está
            // mais alto no Space não pode roubar o clique do título visível.
            for window in self.space.elements().rev() {
                let Some(toplevel) = window.toplevel() else {
                    continue;
                };
                if self.is_shell_surface(toplevel.wl_surface())
                    || self.is_privileged_surface(toplevel.wl_surface())
                {
                    continue;
                }
                let id = toplevel.wl_surface().id().to_string();
                if self
                    .window_flags
                    .get(&id)
                    .is_some_and(|flags| flags.minimized)
                {
                    continue;
                }
                for region in regions.iter().rev().filter(|region| {
                    region.kind == ShellRegionKind::Frame
                        && region.window.as_deref() == Some(id.as_str())
                        && !region.passthrough
                }) {
                    let frame = self.region_rect(region, window);
                    if !rect_contains(frame, local) {
                        continue;
                    }
                    // Alças de resize (hit_only) ficam sobre o buraco da
                    // superfície e vencem o passthrough: são input da moldura,
                    // não pintura. Sem isso o clique cairia no cliente e o
                    // redimensionamento SSD nunca chegaria ao shell.
                    if region.hit_only {
                        return self.shell_focus(&output_name, output_loc);
                    }
                    let in_client_hole = regions.iter().any(|hole| {
                        hole.kind == ShellRegionKind::Frame
                            && hole.window.as_deref() == Some(id.as_str())
                            && hole.passthrough
                            && rect_contains(self.region_rect(hole, window), local)
                    });
                    if !in_client_hole {
                        return self.shell_focus(&output_name, output_loc);
                    }
                }
            }

            for window in self.space.elements().rev() {
                let Some(toplevel) = window.toplevel() else {
                    continue;
                };
                if self.is_shell_surface(toplevel.wl_surface())
                    || self.is_privileged_surface(toplevel.wl_surface())
                {
                    continue;
                }
                if self
                    .window_flags
                    .get(&toplevel.wl_surface().id().to_string())
                    .is_some_and(|flags| flags.minimized)
                {
                    continue;
                }
                let Some(geometry) = self.space.element_geometry(window) else {
                    continue;
                };
                let buffer_loc = geometry.loc - window.geometry().loc;
                if let Some((surface, point)) =
                    window.surface_under(position - buffer_loc.to_f64(), WindowSurfaceType::ALL)
                {
                    return Some((surface, (point + buffer_loc).to_f64()));
                }
            }

            if regions.iter().rev().any(|region| {
                region.kind == ShellRegionKind::Background
                    && !region.passthrough
                    && rect_contains(region.rect, local)
            }) {
                return self.shell_focus(&output_name, output_loc);
            }
            return None;
        }

        // Compatibilidade exclusiva com os spikes baseados em holes.
        let in_hole = self.shell_holes.iter().any(|hole| {
            position.x >= f64::from(hole.x)
                && position.x < f64::from(hole.x + hole.width)
                && position.y >= f64::from(hole.y)
                && position.y < f64::from(hole.y + hole.height)
        });
        for window in self.space.elements().rev() {
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            if in_hole && self.is_shell_surface(toplevel.wl_surface()) {
                continue;
            }
            let Some(geometry) = self.space.element_geometry(window) else {
                continue;
            };
            if self
                .window_flags
                .get(&toplevel.wl_surface().id().to_string())
                .is_some_and(|flags| flags.minimized)
            {
                continue;
            }
            let buffer_loc = geometry.loc - window.geometry().loc;
            if let Some((surface, point)) =
                window.surface_under(position - buffer_loc.to_f64(), WindowSurfaceType::ALL)
            {
                return Some((surface, (point + buffer_loc).to_f64()));
            }
        }
        None
    }
}

fn rect_contains(rect: Rect, point: Point<f64, Logical>) -> bool {
    point.x >= rect.x
        && point.x < rect.x + rect.width
        && point.y >= rect.y
        && point.y < rect.y + rect.height
}

/// Desloca uma região publicada pelo DOM pela diferença entre a geometria
/// atual do cliente e a geometria-base capturada na publicação (ADR-007 §5).
fn move_region_with_window(mut rect: Rect, base: GeometryRect, current: GeometryRect) -> Rect {
    rect.x += f64::from(current.x - base.x);
    rect.y += f64::from(current.y - base.y);
    rect
}

/// Posiciona a moldura publicada para que o buraco da superfície caia
/// exatamente sobre a geometria atual da janela, no mesmo quadro. O respiro
/// (surface − frame) vem da publicação; a posição, sempre do cliente real.
fn anchor_frame_to_window(frame: Rect, surface: Rect, current: GeometryRect) -> Rect {
    Rect {
        x: f64::from(current.x) - (surface.x - frame.x),
        y: f64::from(current.y) - (surface.y - frame.y),
        width: frame.width,
        height: frame.height,
    }
}

/// Estados que o compositor aplica como política padrão e publica no snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowFlags {
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    /// Verdadeiro para clientes que chegaram pelo socket reservado ao shell.
    pub privileged: bool,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

#[cfg(test)]
mod tests {
    use super::{anchor_frame_to_window, move_region_with_window, rect_contains};
    use fw_ipc::{messages::Rect, GeometryRect};
    use smithay::utils::{Logical, Point};

    #[test]
    fn frame_is_anchored_to_the_live_window_geometry_not_the_published_one() {
        // Frame publicado com a geometria antiga (maximizada): o buraco da
        // superfície fica 32px abaixo do frame (titlebar).
        let frame = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 752.0,
        };
        let surface = Rect {
            x: 0.0,
            y: 32.0,
            width: 1280.0,
            height: 720.0,
        };
        // Janela restaurada: posição nova, tamanho novo — no mesmo quadro.
        let restored = GeometryRect {
            x: 344,
            y: 128,
            width: 696,
            height: 494,
        };
        let dest = anchor_frame_to_window(frame, surface, restored);
        assert_eq!(
            dest,
            Rect {
                x: 344.0,
                y: 96.0,
                width: 1280.0,
                height: 752.0
            }
        );
    }

    #[test]
    fn surface_hole_lands_exactly_on_the_live_window_geometry() {
        let surface = Rect {
            x: 303.0,
            y: 119.0,
            width: 696.0,
            height: 494.0,
        };
        let current = GeometryRect {
            x: 219,
            y: 121,
            width: 696,
            height: 494,
        };
        // A própria região passthrough tem respiro zero: vira a geometria real.
        let dest = anchor_frame_to_window(surface, surface, current);
        assert_eq!(
            dest,
            Rect {
                x: 219.0,
                y: 121.0,
                width: 696.0,
                height: 494.0
            }
        );
    }

    #[test]
    fn frame_region_follows_the_client_between_repaints() {
        let region = Rect {
            x: 12.5,
            y: 30.0,
            width: 8.0,
            height: 4.0,
        };
        let base = GeometryRect {
            x: 10,
            y: 20,
            width: 400,
            height: 300,
        };
        let moved = GeometryRect {
            x: 35,
            y: 5,
            width: 400,
            height: 300,
        };
        assert_eq!(
            move_region_with_window(region, base, moved),
            Rect {
                x: 37.5,
                y: 15.0,
                width: 8.0,
                height: 4.0
            }
        );
    }

    #[test]
    fn rect_contains_uses_half_open_intervals() {
        let rect = Rect {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 40.0,
        };
        assert!(rect_contains(
            rect,
            Point::<f64, Logical>::from((10.0, 20.0))
        ));
        assert!(!rect_contains(
            rect,
            Point::<f64, Logical>::from((40.0, 20.0))
        ));
        assert!(!rect_contains(
            rect,
            Point::<f64, Logical>::from((10.0, 60.0))
        ));
    }
}
