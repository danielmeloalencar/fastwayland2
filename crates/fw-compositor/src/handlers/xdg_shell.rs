use smithay::{
    delegate_xdg_shell,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, PopupKind, PopupManager, Space, Window,
    },
    input::{
        pointer::{Focus, GrabStartData as PointerGrabStartData},
        Seat,
    },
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

use fw_ipc::{
    messages::{
        Edge as WireEdge, Event, GrabKind, GrabPhase, Point as WirePoint,
        WindowRequest as WireRequest,
    },
    GeometryRect,
};

use crate::{grab::ClientDragGrab, state::WindowFlags, Compositor};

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
        self.send_snapshot();
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        // Sem este callback o Window continua no Space e o snapshot publica
        // o app fechado: a taskbar do north-star mantém o botão para sempre.
        let wl_surface = surface.wl_surface();
        let id = wl_surface.id().to_string();
        if let Some(window) = mapped_window(&self.space, wl_surface) {
            self.space.unmap_elem(&window);
        }
        self.window_flags.remove(&id);
        self.surface_decorations.remove(&id);
        self.restore_geometry.remove(&id);
        self.window_geometry_targets.remove(&id);
        self.resize_targets.remove(&id);
        if self.spike_last_mapped.as_ref() == Some(wl_surface) {
            self.spike_last_mapped = None;
        }
        self.shell_surfaces.retain(|_, entry| entry != wl_surface);
        tracing::info!(%id, "toplevel destruído; janela removida do snapshot");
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
            // A associação ao output acontece no fullscreen_request: cada host
            // faz fullscreen no SEU monitor e o compositor registra a superfície
            // naquele output (ARCHITECTURE §2, um host por output).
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

    fn title_changed(&mut self, _surface: ToplevelSurface) {
        // O título aparece na dica da taskbar e no peek; precisa seguir o
        // snapshot sem esperar outro evento de geometria.
        self.send_snapshot();
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        if self.is_privileged_surface(surface.wl_surface()) {
            self.map_shell_to_output(&surface, output.as_ref());
            return;
        }
        self.emit_window_request(&surface, WireRequest::Fullscreen);
        self.apply_window_state(&surface, false, true);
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

    fn move_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: smithay::utils::Serial,
    ) {
        self.start_client_drag(&surface, seat, serial, GrabKind::Move, None, (false, false));
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: smithay::utils::Serial,
        edges: ResizeEdge,
    ) {
        let (edge, directions) = match edges {
            ResizeEdge::TopLeft => (WireEdge::TopLeft, (true, true)),
            ResizeEdge::Top => (WireEdge::Top, (false, true)),
            ResizeEdge::TopRight => (WireEdge::TopRight, (false, true)),
            ResizeEdge::Right => (WireEdge::Right, (false, false)),
            ResizeEdge::BottomRight => (WireEdge::BottomRight, (false, false)),
            ResizeEdge::Bottom => (WireEdge::Bottom, (false, false)),
            ResizeEdge::BottomLeft => (WireEdge::BottomLeft, (true, false)),
            ResizeEdge::Left => (WireEdge::Left, (true, false)),
            _ => return,
        };
        self.start_client_drag(
            &surface,
            seat,
            serial,
            GrabKind::Resize,
            Some(edge),
            directions,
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
        if !grab || !focus_matches {
            tracing::warn!(app_id = ?app_id_of(&surface), "show_window_menu com serial inválido");
            surface.send_configure();
            return;
        }
        // O protocolo fornece coordenadas surface-local; o SDK recebe coordenadas
        // do output (ADR-005 §6), locais do output real da janela.
        let window = mapped_window(&self.space, surface.wl_surface());
        let origin = window
            .as_ref()
            .and_then(|window| self.space.element_geometry(window))
            .map(|geometry| geometry.loc)
            .unwrap_or_default();
        let output_origin = window
            .as_ref()
            .map(|window| self.output_origin(&self.window_output_id(window)))
            .unwrap_or_default();
        self.send_event(Event::WindowMenu {
            window: surface.wl_surface().id().to_string(),
            at: WirePoint {
                x: f64::from(location.x + origin.x - output_origin.x),
                y: f64::from(location.y + origin.y - output_origin.y),
            },
        });
        surface.send_configure();
        self.send_snapshot();
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        self.emit_window_request(&surface, WireRequest::Minimize);
        let id = surface.wl_surface().id().to_string();
        let output = self.output_of_window_id(&id);
        self.grab_capture_pending = Some((id, false, output));
        // xdg-shell não tem estado `minimized`, mas exige o configure de ack.
        surface.send_configure();
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.emit_window_request(&surface, WireRequest::Maximize);
        self.apply_window_state(&surface, true, false);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.emit_window_request(&surface, WireRequest::Unmaximize);
        self.apply_window_state(&surface, false, false);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if self.is_privileged_surface(surface.wl_surface()) {
            // O host nunca sai de fullscreen; se sair, continua ocupando o
            // output associado (ou o primary como fallback).
            self.map_shell_to_output(&surface, None);
            return;
        }
        self.emit_window_request(&surface, WireRequest::Unfullscreen);
        self.apply_window_state(&surface, false, false);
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
    /// Registra a superfície do shell no output pedido pelo host (fullscreen
    /// no monitor dele) e a posiciona na origem desse output. Sem output no
    /// pedido, usa o primeiro — comportamento do host único anterior.
    fn map_shell_to_output(
        &mut self,
        surface: &ToplevelSurface,
        requested: Option<&smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        let output = requested
            .and_then(smithay::output::Output::from_resource)
            .or_else(|| self.space.outputs().next().cloned());
        let Some(output) = output else {
            tracing::warn!("fullscreen do shell sem output mapeado");
            return;
        };
        let name = output.name();
        let location = self.space.output_geometry(&output).map(|geo| geo.loc);
        let mode = output.current_mode();
        self.shell_surfaces
            .retain(|_, entry| entry != surface.wl_surface());
        self.shell_surfaces
            .insert(name.clone(), surface.wl_surface().clone());
        if let Some(window) = mapped_window(&self.space, surface.wl_surface()) {
            window.set_activated(false);
            if let Some(location) = location {
                self.space.map_element(window, location, false);
            }
        }
        if let Some(mode) = mode {
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Fullscreen);
                state.size = Some(mode.size.to_logical(1));
            });
            surface.send_pending_configure();
        }
        tracing::info!(output = %name, "plano do shell associado ao output");
        self.send_snapshot();
    }

    fn emit_window_request(&self, surface: &ToplevelSurface, request: WireRequest) {
        tracing::info!(app_id = ?app_id_of(surface), ?request, "pedido de estado do cliente");
        self.send_event(Event::WindowRequest {
            window: surface.wl_surface().id().to_string(),
            request,
        });
    }

    /// Valida o serial do botão e o cliente sob o ponteiro antes de instalar
    /// o grab. Um pedido sem essas condições não pode originar de um clique
    /// real na decoração do próprio cliente.
    fn start_client_drag(
        &mut self,
        surface: &ToplevelSurface,
        seat_resource: wl_seat::WlSeat,
        serial: smithay::utils::Serial,
        kind: GrabKind,
        edge: Option<WireEdge>,
        edges: (bool, bool),
    ) {
        let Some(seat) = Seat::<Compositor>::from_resource(&seat_resource) else {
            return;
        };
        let Some(pointer) = seat.get_pointer() else {
            return;
        };
        if !pointer.has_grab(serial) {
            tracing::warn!(app_id = ?app_id_of(surface), "pedido de drag sem grab válido");
            surface.send_configure();
            return;
        }
        let Some(start_data) = pointer.grab_start_data() else {
            return;
        };
        let Some((focus, _)) = start_data.focus.as_ref() else {
            return;
        };
        if !focus.id().same_client_as(&surface.wl_surface().id()) {
            tracing::warn!(app_id = ?app_id_of(surface), "pedido de drag de outro cliente");
            surface.send_configure();
            return;
        }
        let Some(window) = mapped_window(&self.space, surface.wl_surface()) else {
            surface.send_configure();
            return;
        };
        let Some(element_geometry) = self.space.element_geometry(&window) else {
            return;
        };
        let geometry = window.geometry();
        let window_id = surface.wl_surface().id().to_string();
        // Um arrasto move a janela de verdade: qualquer geometria alvo de
        // maximize/restore pendente deixa de valer.
        self.window_geometry_targets.remove(&window_id);
        let output_id = self.window_output_id(&window);
        let output_origin = self.output_origin(&output_id);
        if kind == GrabKind::Resize {
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Resizing);
            });
            surface.send_pending_configure();
        }
        let grab = ClientDragGrab::new(
            start_data,
            surface.clone(),
            window_id.clone(),
            output_id.clone(),
            kind,
            edge,
            edges,
            pointer.current_location(),
            element_geometry.loc,
            geometry.size,
        );
        // Focus::Keep mantém a superfície de origem durante o grab: com
        // Focus::Clear a soltura do botão era consumida pelo grab e nunca
        // chegava ao WebKit/cliente — o DOM ficava com o botão "preso" e
        // engolia o próximo clique (observado no nível 1 do G1: resize após
        // move). Os motions continuam isolados pelo grab (handle.motion None).
        pointer.set_grab(self, grab, serial, Focus::Keep);
        self.grab_capture_pending = Some((window_id.clone(), true, output_id.clone()));
        self.grab_shell_snapshot = None;
        self.resize_capture = (kind == GrabKind::Resize).then(|| crate::state::ResizeCapture {
            window: window_id.clone(),
            output: output_id.clone(),
            edge,
            stage: crate::state::ResizeCaptureStage::Snapshot,
            armed_commit: 0,
            started_at: std::time::Instant::now(),
        });
        self.resize_background = None;
        self.grab_release_pending = None;
        self.minimize_pending = None;
        self.send_event(Event::Grab {
            window: window_id,
            kind,
            edge,
            pointer: WirePoint {
                x: pointer.current_location().x - f64::from(output_origin.x),
                y: pointer.current_location().y - f64::from(output_origin.y),
            },
            output_id,
            cancelled: false,
            phase: GrabPhase::Start,
        });
        tracing::info!(app_id = ?app_id_of(surface), ?kind, ?edge, "grab do cliente iniciado");
    }

    /// Arrastos pedidos pela decoração desenhada pelo shell (SSD). Não há
    /// serial de cliente para validar aqui: o shell é o cliente privilegiado e
    /// o botão já está pressionado quando o comando chega pelo IPC.
    pub(crate) fn start_shell_drag(
        &mut self,
        window_id: &str,
        kind: GrabKind,
        edge: Option<WireEdge>,
    ) {
        let Some(window) = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface().id().to_string() == window_id)
            })
            .cloned()
        else {
            tracing::warn!(window = window_id, "arrasto do shell sem janela mapeada");
            return;
        };
        self.window_geometry_targets.remove(window_id);
        let Some(toplevel) = window.toplevel().cloned() else {
            return;
        };
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let Some(element_geometry) = self.space.element_geometry(&window) else {
            return;
        };
        let output_id = self.window_output_id(&window);
        let output_origin = self.output_origin(&output_id);
        let pointer_at = pointer.current_location();
        let shell_surface = self.shell_surface_for(&output_id);
        let start_data = pointer
            .grab_start_data()
            .unwrap_or_else(|| PointerGrabStartData {
                focus: shell_surface
                    .as_ref()
                    .map(|surface| (surface.clone(), pointer_at)),
                button: 0x110,
                location: pointer_at,
            });
        let directions = edge
            .map(|edge| match edge {
                WireEdge::TopLeft => (true, true),
                WireEdge::Top => (false, true),
                WireEdge::TopRight => (false, true),
                WireEdge::Right => (false, false),
                WireEdge::BottomRight => (false, false),
                WireEdge::Bottom => (false, false),
                WireEdge::BottomLeft => (true, false),
                WireEdge::Left => (true, false),
            })
            .unwrap_or((false, false));
        if kind == GrabKind::Resize {
            toplevel.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Resizing);
            });
            toplevel.send_pending_configure();
        }
        let grab = ClientDragGrab::new(
            start_data,
            toplevel,
            window_id.to_owned(),
            output_id.clone(),
            kind,
            edge,
            directions,
            pointer_at,
            element_geometry.loc,
            window.geometry().size,
        );
        // Mesmo contrato do grab do cliente: a soltura precisa chegar ao
        // WebKit para o DOM não ficar com o botão preso após o arrasto.
        pointer.set_grab(self, grab, SERIAL_COUNTER.next_serial(), Focus::Keep);
        // Os dois kinds copiam a moldura antes de o DOM escondê-la. No move a
        // cópia desenha o arrasto inteiro (ghost-free). No resize ela cobre só
        // o intervalo em que a moldura fica escondida: o compositor captura a
        // página sem ela e usa esse fundo limpo nas faixas expostas pelo
        // encolhimento (sem rastro da moldura/sombra antigas).
        self.grab_capture_pending = Some((window_id.to_owned(), true, output_id.clone()));
        self.grab_shell_snapshot = None;
        self.resize_capture = (kind == GrabKind::Resize).then(|| crate::state::ResizeCapture {
            window: window_id.to_owned(),
            output: output_id.clone(),
            edge,
            stage: crate::state::ResizeCaptureStage::Snapshot,
            armed_commit: 0,
            started_at: std::time::Instant::now(),
        });
        self.resize_background = None;
        self.grab_release_pending = None;
        self.minimize_pending = None;
        self.send_event(Event::Grab {
            window: window_id.to_owned(),
            kind,
            edge,
            pointer: WirePoint {
                x: pointer_at.x - f64::from(output_origin.x),
                y: pointer_at.y - f64::from(output_origin.y),
            },
            output_id,
            cancelled: false,
            phase: GrabPhase::Start,
        });
        tracing::info!(
            window = window_id,
            ?kind,
            "arrasto iniciado pela decoração do shell"
        );
    }

    /// Política padrão: aceita maximizar/fullscreen e restaura a geometria
    /// visível anterior. O evento enviado acima permite que o desktop
    /// implemente uma política diferente.
    pub(crate) fn apply_window_state(
        &mut self,
        surface: &ToplevelSurface,
        maximized: bool,
        fullscreen: bool,
    ) {
        let id = surface.wl_surface().id().to_string();
        let was_expanded = self
            .window_flags
            .get(&id)
            .is_some_and(|flags| flags.maximized || flags.fullscreen);
        if (maximized || fullscreen) && !was_expanded {
            if let Some(geometry) = mapped_window(&self.space, surface.wl_surface())
                .and_then(|window| self.space.element_geometry(&window))
            {
                self.restore_geometry.insert(
                    id.clone(),
                    GeometryRect {
                        x: geometry.loc.x,
                        y: geometry.loc.y,
                        width: geometry.size.w,
                        height: geometry.size.h,
                    },
                );
            }
        }
        // Maximize/fullscreen usam o output REAL da janela: a work area e o
        // modo são dele, e a origem no Space desloca pela posição do output.
        let output_id = mapped_window(&self.space, surface.wl_surface())
            .map(|window| self.window_output_id(&window))
            .unwrap_or_else(|| self.primary_output_id());
        let output_origin = self.output_origin(&output_id);
        let area = if fullscreen {
            self.space
                .outputs()
                .find(|output| output.name() == output_id)
                .and_then(|output| output.current_mode())
                .map(|mode| {
                    let size = mode.size.to_logical(1);
                    fw_ipc::messages::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: f64::from(size.w),
                        height: f64::from(size.h),
                    }
                })
                .unwrap_or_else(|| self.work_area(&output_id))
        } else {
            self.work_area(&output_id)
        };
        let restore = if maximized || fullscreen {
            None
        } else {
            self.restore_geometry.get(&id).copied()
        };
        let (left, top, right, bottom) = if maximized && !fullscreen {
            self.shell_decoration_insets(&id)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        let size = if let Some(rect) = restore {
            (rect.width, rect.height).into()
        } else {
            (
                (area.width - left - right).round().max(1.0) as i32,
                (area.height - top - bottom).round().max(1.0) as i32,
            )
                .into()
        };
        let origin = if let Some(rect) = restore {
            (rect.x, rect.y)
        } else {
            (
                output_origin.x + (area.x + left).round() as i32,
                output_origin.y + (area.y + top).round() as i32,
            )
        };
        surface.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Maximized);
            state.states.unset(xdg_toplevel::State::Fullscreen);
            if maximized {
                state.states.set(xdg_toplevel::State::Maximized);
            }
            if fullscreen {
                state.states.set(xdg_toplevel::State::Fullscreen);
            }
            if maximized || fullscreen || restore.is_some() {
                state.size = Some(size);
            }
        });
        surface.send_pending_configure();
        if let Some(window) = mapped_window(&self.space, surface.wl_surface()) {
            if maximized || fullscreen {
                self.space.map_element(window, origin, false);
            } else if restore.is_some() {
                self.space.map_element(window, origin, false);
                self.restore_geometry.remove(&id);
            }
        }
        // O Space já tem a nova origem, mas o tamanho só muda no commit do
        // cliente. Publica a geometria alvo no snapshot até lá para o shell
        // não desenhar a moldura com tamanho misto (restore de maximize).
        self.window_geometry_targets.insert(
            id.clone(),
            GeometryRect {
                x: origin.0,
                y: origin.1,
                width: size.w,
                height: size.h,
            },
        );
        self.window_flags.insert(
            id,
            WindowFlags {
                minimized: false,
                maximized,
                fullscreen,
            },
        );
        self.send_snapshot();
    }
}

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
        // O shell privilegiado nunca recebe moldura: ele já é a própria página.
        let mode = if self.is_privileged_surface(toplevel.wl_surface()) {
            DecorationMode::ClientSide
        } else {
            match self.decoration_policy {
                crate::config::DecorationPolicy::Auto => DecorationMode::ServerSide,
                _ => self.decoration_mode(None),
            }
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
        // `auto` concede SSD por padrão também no protocolo KDE: é assim que
        // clientes Qt sem CSD ganham a moldura do desktop. Pedidos explícitos
        // de CSD são honrados em request_mode. O shell não tem moldura.
        let mode = if self.is_privileged_surface(surface) {
            DecorationMode::ClientSide
        } else {
            match self.decoration_policy {
                crate::config::DecorationPolicy::Auto => DecorationMode::ServerSide,
                _ => self.decoration_mode(None),
            }
        };
        self.answer_kde_decoration(surface, decoration, mode);
        self.send_snapshot();
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<KdeMode>,
    ) {
        // O cliente pode pedir CSD explicitamente (GTK3). Em `auto` honramos
        // esse pedido uma única vez: responder repetidamente gerava um loop de
        // feedback com milhares de eventos em segundos.
        let requested = match mode {
            WEnum::Value(KdeMode::Server) => Some(DecorationMode::ServerSide),
            WEnum::Value(KdeMode::Client) => Some(DecorationMode::ClientSide),
            WEnum::Unknown(_) | WEnum::Value(_) => None,
        };
        let Some(requested) = requested else {
            tracing::warn!(surface = ?surface.id(), ?mode, "modo KDE desconhecido ignorado");
            return;
        };
        if !matches!(
            self.decoration_policy,
            crate::config::DecorationPolicy::Auto
        ) {
            return;
        }
        let id = surface.id().to_string();
        let wire = match requested {
            DecorationMode::ServerSide => fw_ipc::messages::DecorationMode::Server,
            _ => fw_ipc::messages::DecorationMode::Client,
        };
        if self.surface_decorations.get(&id) == Some(&wire) {
            return;
        }
        tracing::info!(app_id = ?app_id_of_surface(surface), surface = %id, ?mode, "KDE pediu modo de decoração");
        self.answer_kde_decoration(surface, decoration, requested);
        self.send_snapshot();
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
