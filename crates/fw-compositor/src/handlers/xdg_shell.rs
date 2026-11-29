use smithay::{
    delegate_xdg_shell,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, PopupKind, PopupManager, Space, Window,
    },
    input::Seat,
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel::{self, ResizeEdge},
        },
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
            Mode as KdeMode, OrgKdeKwinServerDecoration,
        },
        wayland_server::{
            protocol::{wl_seat, wl_surface::WlSurface},
            Resource, WEnum,
        },
    },
    utils::SERIAL_COUNTER,
    wayland::{
        compositor::with_states,
        shell::{
            kde::decoration::KdeDecorationHandler,
            xdg::{
                decoration::XdgDecorationHandler, PopupSurface, PositionerState, ToplevelSurface,
                XdgShellHandler, XdgShellState, XdgToplevelSurfaceData,
            },
        },
    },
};

use crate::{spike::SpikeState, Compositor};

fn mapped_window(space: &Space<Window>, surface: &WlSurface) -> Option<Window> {
    space
        .elements()
        .find(|window| {
            window
                .toplevel()
                .is_some_and(|toplevel| toplevel.wl_surface() == surface)
        })
        .cloned()
}

fn app_id_of_surface(surface: &WlSurface) -> Option<String> {
    with_states(surface, |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok())
            .and_then(|data| data.app_id.clone())
    })
}

fn app_id_of(surface: &ToplevelSurface) -> Option<String> {
    with_states(surface.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok())
            .and_then(|data| data.app_id.clone())
    })
}

/// O spike registra se o serial do pedido corresponde a um grab real e se o
/// foco do botão era o mesmo cliente: sem isso não há como distinguir um
/// cliente que segue o protocolo de um pedido espúrio.
fn grab_diagnostics(
    surface: &ToplevelSurface,
    seat: &wl_seat::WlSeat,
    serial: smithay::utils::Serial,
) -> (bool, bool) {
    let Some(seat) = Seat::<Compositor>::from_resource(seat) else {
        return (false, false);
    };
    let Some(pointer) = seat.get_pointer() else {
        return (false, false);
    };
    let has_grab = pointer.has_grab(serial);
    let focus_matches = pointer
        .grab_start_data()
        .and_then(|start| start.focus)
        .is_some_and(|(focus, _)| focus.id().same_client_as(&surface.wl_surface().id()));
    (has_grab, focus_matches)
}

impl XdgShellHandler for Compositor {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let wl_surface = surface.wl_surface().clone();
        let (app_id, title) = with_states(&wl_surface, |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .map(|data| (data.app_id.clone(), data.title.clone()))
                .unwrap_or_default()
        });
        tracing::info!(surface = ?wl_surface.id(), app_id, title, "toplevel mapeado");
        self.space.elements().for_each(|window| {
            window.set_activated(false);
        });
        self.spike_last_mapped = Some(wl_surface.clone());
        let window = Window::new_wayland_window(surface.clone());
        window.set_activated(true);
        let offset = (self.space.elements().count() as i32 * 32, 32);
        self.space.map_element(window, offset, false);
        // Clients Qt esperam o configure inicial antes de comitar; sem ele a
        // janela nunca desenha (observado com kate no spike M0-09).
        surface.send_configure();
        tracing::info!(surface = ?wl_surface.id(), "configure inicial enviado ao toplevel");
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(wl_surface), SERIAL_COUNTER.next_serial());
        }
        self.raise_shell();
        self.send_snapshot();
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        let app_id = with_states(surface.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .and_then(|data| data.app_id.clone())
        });
        tracing::info!(surface = ?surface.wl_surface().id(), app_id, "app_id do toplevel alterado");
        let legacy = app_id.as_deref() == Some("dev.fast_wayland.Shell")
            && std::env::var_os("FW_LEGACY_SHELL_APP_ID").is_some();
        if self.is_privileged_surface(surface.wl_surface()) || legacy {
            self.shell_surface = Some(surface.wl_surface().clone());
            if let Some(window) = mapped_window(&self.space, surface.wl_surface()) {
                window.set_activated(false);
                self.space.map_element(window, (0, 0), false);
            }
            tracing::info!("plano do shell privilegiado reconhecido");
        }
        self.send_snapshot();
        if !self.is_privileged_surface(surface.wl_surface()) {
            let scene_location = match app_id.as_deref() {
                Some("dev.fast_wayland.TestA") => Some((120, 140)),
                Some("dev.fast_wayland.TestB") => Some((320, 240)),
                Some("dev.fast_wayland.TestC") => Some((520, 340)),
                _ => None,
            };
            if let (Some(location), Some(window)) = (
                scene_location,
                mapped_window(&self.space, surface.wl_surface()),
            ) {
                self.space.map_element(window, location, false);
                tracing::info!(?location, "janela da cena de oclusão posicionada");
            }
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        let size = self
            .space
            .outputs()
            .find_map(|output| output.current_mode().map(|mode| mode.size.to_logical(1)));
        surface.with_pending_state(|state| {
            state.size = size;
            state.states.set(xdg_toplevel::State::Fullscreen);
        });
        surface.send_configure();
        if let Some(window) = mapped_window(&self.space, surface.wl_surface()) {
            self.space.map_element(window, (0, 0), false);
        }
        self.raise_shell();
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        if let Err(error) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!(?error, "popup já estava registrado");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    // Pedidos abaixo são instrumentação do spike M0-09. O fast-wayland não
    // implementa as políticas de grab/decoração até M1-06/M1-07; aqui apenas
    // observamos o que cada toolkit realmente envia.

    fn move_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: smithay::utils::Serial,
    ) {
        let (grab, focus_matches) = grab_diagnostics(&surface, &seat, serial);
        tracing::info!(
            app_id = ?app_id_of(&surface),
            serial = ?serial,
            grab,
            focus_matches,
            "spike: xdg_toplevel.move"
        );
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: smithay::utils::Serial,
        edges: ResizeEdge,
    ) {
        let (grab, focus_matches) = grab_diagnostics(&surface, &seat, serial);
        tracing::info!(
            app_id = ?app_id_of(&surface),
            serial = ?serial,
            ?edges,
            grab,
            focus_matches,
            "spike: xdg_toplevel.resize"
        );
    }

    fn show_window_menu(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: smithay::utils::Serial,
        location: smithay::utils::Point<i32, smithay::utils::Logical>,
    ) {
        let (grab, focus_matches) = grab_diagnostics(&surface, &seat, serial);
        tracing::info!(
            app_id = ?app_id_of(&surface),
            ?location,
            grab,
            focus_matches,
            "spike: xdg_toplevel.show_window_menu"
        );
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        tracing::info!(app_id = ?app_id_of(&surface), "spike: xdg_toplevel.set_minimized");
        surface.send_configure();
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        tracing::info!(app_id = ?app_id_of(&surface), "spike: xdg_toplevel.set_maximized");
        self.spike_set_state(surface.wl_surface(), SpikeState::Maximized);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        tracing::info!(app_id = ?app_id_of(&surface), "spike: xdg_toplevel.unset_maximized");
        self.spike_set_state(surface.wl_surface(), SpikeState::None);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        tracing::info!(app_id = ?app_id_of(&surface), "spike: xdg_toplevel.unset_fullscreen");
        self.spike_set_state(surface.wl_surface(), SpikeState::None);
    }

    fn grab(
        &mut self,
        _surface: PopupSurface,
        _seat: smithay::reexports::wayland_server::protocol::wl_seat::WlSeat,
        _serial: smithay::utils::Serial,
    ) {
        // Popup grabs completos entram com a política de janelas em M2.
    }
}

delegate_xdg_shell!(Compositor);

impl Compositor {
    /// `auto` honra o pedido do cliente; sem pedido assume CSD. `server` e
    /// `client` são preferências expressas pela política do desktop.
    fn decoration_mode(&self, requested: Option<DecorationMode>) -> DecorationMode {
        use crate::config::DecorationPolicy as P;
        match self.decoration_policy {
            P::Auto => requested.unwrap_or(DecorationMode::ClientSide),
            P::Server => DecorationMode::ServerSide,
            P::Client => DecorationMode::ClientSide,
        }
    }
}

impl XdgDecorationHandler for Compositor {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        // Clientes que negociam xdg-decoration e não pedem modo (Qt) recebem
        // SSD; quem pede ClientSide (Chromium) é atendido em request_mode.
        let mode = match self.decoration_policy {
            crate::config::DecorationPolicy::Auto => DecorationMode::ServerSide,
            _ => self.decoration_mode(None),
        };
        tracing::info!(
            app_id = ?app_id_of(&toplevel),
            surface = ?toplevel.wl_surface().id(),
            ?mode,
            "zxdg_toplevel_decoration criado"
        );
        self.answer_decoration(&toplevel, mode);
        self.send_snapshot();
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, requested: DecorationMode) {
        let mode = self.decoration_mode(Some(requested));
        tracing::info!(
            app_id = ?app_id_of(&toplevel),
            ?requested,
            ?mode,
            "cliente pediu modo de decoração"
        );
        self.answer_decoration(&toplevel, mode);
        self.send_snapshot();
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        // O Qt libera o objeto de decoração após o configure inicial. Responder
        // de novo com o default trocaria SSD por CSD; mantemos o modo negociado.
        tracing::info!(app_id = ?app_id_of(&toplevel), "cliente unset_mode (modo mantido)");
    }
}

impl Compositor {
    fn answer_decoration(&mut self, toplevel: &ToplevelSurface, mode: DecorationMode) {
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(mode);
        });
        let surface = toplevel.wl_surface().id().to_string();
        let wire = match mode {
            DecorationMode::ServerSide => fw_ipc::messages::DecorationMode::Server,
            _ => fw_ipc::messages::DecorationMode::Client,
        };
        self.surface_decorations.insert(surface.clone(), wire);
        toplevel.send_configure();
        tracing::info!(
            app_id = ?app_id_of(toplevel),
            surface = %surface,
            ?mode,
            "configure de decoração enviado"
        );
    }
}

impl KdeDecorationHandler for Compositor {
    fn kde_decoration_state(
        &self,
    ) -> &smithay::wayland::shell::kde::decoration::KdeDecorationState {
        &self.kde_decoration_state
    }

    fn new_decoration(&mut self, surface: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        tracing::info!(
            app_id = ?app_id_of_surface(surface),
            surface = ?surface.id(),
            "org_kde_kwin_server_decoration criado"
        );
        let mode = self.decoration_mode(None);
        self.answer_kde_decoration(surface, decoration, mode);
        self.send_snapshot();
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        _decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<KdeMode>,
    ) {
        // Responder de novo a cada request_mode do GTK3 gera um loop de
        // feedback (observado: milhares de eventos em segundos). O spike
        // registra o pedido e responde apenas em new_decoration.
        tracing::info!(
            app_id = ?app_id_of_surface(surface),
            surface = ?surface.id(),
            ?mode,
            "spike: KDE pediu modo de decoração (sem reconfigurar)"
        );
    }
}

impl Compositor {
    fn answer_kde_decoration(
        &mut self,
        surface: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: DecorationMode,
    ) {
        let wire = match mode {
            DecorationMode::ServerSide => fw_ipc::messages::DecorationMode::Server,
            _ => fw_ipc::messages::DecorationMode::Client,
        };
        self.surface_decorations
            .insert(surface.id().to_string(), wire);
        decoration.mode(match mode {
            DecorationMode::ServerSide => KdeMode::Server,
            _ => KdeMode::Client,
        });
    }
}

pub fn handle_commit(popups: &mut PopupManager, space: &Space<Window>, surface: &WlSurface) {
    if let Some(window) = space
        .elements()
        .find(|window| {
            window
                .toplevel()
                .is_some_and(|toplevel| toplevel.wl_surface() == surface)
        })
        .cloned()
    {
        let initial_configure_sent = with_states(surface, |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .is_some_and(|data| data.initial_configure_sent)
        });
        if !initial_configure_sent {
            if let Some(toplevel) = window.toplevel() {
                toplevel.send_configure();
            }
        }
    }

    popups.commit(surface);
    if let Some(PopupKind::Xdg(popup)) = popups.find_popup(surface) {
        if !popup.is_initial_configure_sent() {
            if let Err(error) = popup.send_configure() {
                tracing::warn!(?error, "falha ao configurar popup inicial");
            }
        }
    }
}

impl Compositor {
    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };
        let Some(window) = self.space.elements().find(|window| {
            window
                .toplevel()
                .is_some_and(|toplevel| toplevel.wl_surface() == &root)
        }) else {
            return;
        };
        let Some(output) = self.space.outputs().next() else {
            return;
        };
        let (Some(output_geometry), Some(window_geometry)) = (
            self.space.output_geometry(output),
            self.space.element_geometry(window),
        ) else {
            return;
        };

        let mut target = output_geometry;
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= window_geometry.loc;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}
