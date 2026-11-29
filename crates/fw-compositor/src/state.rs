use std::{collections::HashMap, error::Error, ffi::OsString, sync::Arc};

use fw_ipc::GeometryRect;
use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{keyboard::XkbConfig, Seat, SeatState},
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

pub struct Compositor {
    pub start_time: std::time::Instant,
    pub socket_name: OsString,
    pub shell_socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub space: Space<Window>,
    pub shell_surface: Option<WlSurface>,
    /// Último toplevel mapeado, usado apenas pela instrumentação do spike M0-09.
    pub spike_last_mapped: Option<WlSurface>,
    /// Buracos declarados pelo shell via IPC; o ponteiro atravessa essas áreas.
    pub shell_holes: Vec<GeometryRect>,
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
    /// Último formato pedido por um cliente (observação/política do shell).
    pub cursor_shape: Option<String>,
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
            shell_surface: None,
            spike_last_mapped: None,
            shell_holes: Vec::new(),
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
            cursor_shape: None,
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

    pub fn raise_shell(&mut self) {
        let Some(surface) = self.shell_surface.as_ref() else {
            return;
        };
        let Some(window) = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == surface)
            })
            .cloned()
        else {
            return;
        };
        self.space.map_element(window, (0, 0), false);
    }

    pub fn surface_under(
        &self,
        position: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let in_hole = self.shell_holes.iter().any(|hole| {
            position.x >= f64::from(hole.x)
                && position.x < f64::from(hole.x + hole.width)
                && position.y >= f64::from(hole.y)
                && position.y < f64::from(hole.y + hole.height)
        });
        // Dentro de um buraco o ponteiro atravessa o plano do shell e chega
        // ao cliente logo abaixo (ADR-004).
        for window in self.space.elements().rev() {
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            if in_hole && self.shell_surface.as_ref() == Some(toplevel.wl_surface()) {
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
            // `surface_under` espera um ponto relativo à origem do buffer.
            // `element_geometry` já inclui o deslocamento de
            // `xdg_surface.set_window_geometry`, então subtraímos esse offset
            // para não deslocar o hit-test das margens CSD (ADR-005 §4).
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
