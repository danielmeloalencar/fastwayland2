mod compositor;
mod xdg_shell;

use smithay::{
    delegate_cursor_shape, delegate_data_device, delegate_kde_decoration, delegate_output,
    delegate_seat, delegate_xdg_decoration,
    input::{
        pointer::{CursorImageStatus, CursorImageSurfaceData},
        Seat, SeatHandler, SeatState,
    },
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::Point,
    wayland::{
        compositor::with_states,
        output::OutputHandler,
        selection::{
            data_device::{
                set_data_device_focus, ClientDndGrabHandler, DataDeviceHandler, DataDeviceState,
                ServerDndGrabHandler,
            },
            SelectionHandler,
        },
        tablet_manager::TabletSeatHandler,
    },
};

use crate::Compositor;

impl SeatHandler for Compositor {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Compositor> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        let shape = match &image {
            CursorImageStatus::Named(icon) => Some(format!("{icon:?}")),
            CursorImageStatus::Surface(surface) => Some(format!("surface:{}", surface.id())),
            CursorImageStatus::Hidden => None,
        };
        tracing::info!(?shape, "forma do cursor do cliente");
        // O hotspot vem da própria superfície (declarado por
        // `wl_pointer.set_cursor`/`wp_cursor`); sem ele o ponteiro desenhado
        // ficaria deslocado da posição real.
        if let CursorImageStatus::Surface(surface) = &image {
            self.cursor_hotspot = with_states(surface, |states| {
                states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .map(|entry| entry.lock().unwrap().hotspot)
                    .unwrap_or_default()
            });
        } else {
            self.cursor_hotspot = Point::from((0, 0));
        }
        self.cursor_image = image;
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        tracing::info!(surface = ?focused.map(|surface| surface.id()), "foco de teclado alterado");
        let client = focused.and_then(|surface| self.display_handle.get_client(surface.id()).ok());
        set_data_device_focus(&self.display_handle, seat, client);
    }
}

delegate_seat!(Compositor);
// O delegate de cursor-shape cobre também dispositivos de tablet; o fast-wayland
// não anuncia tablet-v2 neste marco, mas o trait é exigido pelo Smithay.
impl TabletSeatHandler for Compositor {}
delegate_cursor_shape!(Compositor);

// Globals de decoração são invisíveis fora do spike (filtro em state.rs), mas
// os delegates precisam existir para que Smithay implemente os protocols.
delegate_xdg_decoration!(Compositor);
delegate_kde_decoration!(Compositor);

impl SelectionHandler for Compositor {
    type SelectionUserData = ();
}

impl DataDeviceHandler for Compositor {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for Compositor {}
impl ServerDndGrabHandler for Compositor {}
delegate_data_device!(Compositor);

impl OutputHandler for Compositor {}
delegate_output!(Compositor);
