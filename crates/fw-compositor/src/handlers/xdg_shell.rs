use smithay::{
    delegate_xdg_shell,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, PopupKind, PopupManager, Space, Window,
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{protocol::wl_surface::WlSurface, Resource},
    },
    utils::SERIAL_COUNTER,
    wayland::{
        compositor::with_states,
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
    },
};

use crate::Compositor;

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
        let window = Window::new_wayland_window(surface);
        window.set_activated(true);
        let offset = (self.space.elements().count() as i32 * 32, 32);
        self.space.map_element(window, offset, false);
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(wl_surface), SERIAL_COUNTER.next_serial());
        }
        self.raise_shell();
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
        if app_id.as_deref() == Some("dev.fast_wayland.Shell") {
            self.shell_surface = Some(surface.wl_surface().clone());
            if let Some(window) = mapped_window(&self.space, surface.wl_surface()) {
                window.set_activated(false);
                self.space.map_element(window, (0, 0), false);
            }
            tracing::info!("plano do shell privilegiado reconhecido");
        } else {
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
