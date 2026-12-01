//! Grab interativo pedido pelo cliente (`xdg_toplevel.move`/`resize`).
//!
//! O compositor é a autoridade da geometria: o movimento bruto acontece aqui
//! (mecanismo) e os eventos enviados ao host permitem que a política do
//! desktop (snap/preview) intervenha. O grab é validado pelo serial do botão
//! e pela correspondência de cliente, como exige o protocolo.

use std::time::{Duration, Instant};

use fw_ipc::messages::{Edge, Event, GrabKind, GrabPhase, Point as WirePoint};
use smithay::{
    backend::input::ButtonState,
    desktop::{Space, Window},
    input::pointer::{
        AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
        GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent,
        GestureSwipeEndEvent, GestureSwipeUpdateEvent, GrabStartData as PointerGrabStartData,
        MotionEvent, PointerGrab, PointerInnerHandle, RelativeMotionEvent,
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Size},
    wayland::shell::xdg::ToplevelSurface,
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

pub struct ClientDragGrab {
    start_data: PointerGrabStartData<Compositor>,
    toplevel: ToplevelSurface,
    window: String,
    output_id: String,
    kind: GrabKind,
    edge: Option<Edge>,
    resizing: bool,
    start_pointer: Point<f64, Logical>,
    last_pointer: Point<f64, Logical>,
    start_location: Point<i32, Logical>,
    start_size: Size<i32, Logical>,
    /// (horizontal, vertical): redimensiona para esquerda/top quando true.
    edges: (bool, bool),
    cancelled: bool,
    /// Último snapshot enviado durante o arrasto (ver `apply_motion`).
    last_snapshot: Instant,
}

impl ClientDragGrab {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        start_data: PointerGrabStartData<Compositor>,
        toplevel: ToplevelSurface,
        window: String,
        output_id: String,
        kind: GrabKind,
        edge: Option<Edge>,
        edges: (bool, bool),
        start_pointer: Point<f64, Logical>,
        start_location: Point<i32, Logical>,
        start_size: Size<i32, Logical>,
    ) -> Self {
        let resizing = kind == GrabKind::Resize;
        Self {
            start_data,
            toplevel,
            window,
            output_id,
            kind,
            edge,
            resizing,
            start_pointer,
            last_pointer: start_pointer,
            start_location,
            start_size,
            edges,
            cancelled: false,
            last_snapshot: Instant::now(),
        }
    }

    fn emit(&self, data: &Compositor, phase: GrabPhase, pointer: Point<f64, Logical>) {
        // O SDK recebe o ponteiro em coordenadas do output da janela, não do
        // espaço global: a política de snap compara com a work area local.
        let origin = data.output_origin(&self.output_id);
        data.send_event(Event::Grab {
            window: self.window.clone(),
            kind: self.kind,
            edge: self.edge,
            pointer: WirePoint {
                x: pointer.x - f64::from(origin.x),
                y: pointer.y - f64::from(origin.y),
            },
            output_id: self.output_id.clone(),
            cancelled: self.cancelled,
            phase,
        });
    }

    fn finish(&mut self, data: &mut Compositor, cancelled: bool) {
        self.cancelled = cancelled;
        if self.resizing {
            self.toplevel.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Resizing);
            });
            self.toplevel.send_pending_configure();
        }
        // Não chamar `seat.get_pointer()` aqui: o callback do grab já está
        // dentro do mutex do ponteiro e isso causaria deadlock (observado no
        // ensaio M1-07). Usamos a última posição recebida em `motion`.
        self.emit(data, GrabPhase::End, self.last_pointer);
        data.grab_capture_pending = None;
        // A cópia continua na cena até o WebKit commitar a moldura visível na
        // posição final; soltá-la antes deixaria um quadro sem decoração.
        data.grab_release_pending = Some((self.window.clone(), std::time::Instant::now()));
        data.send_snapshot();
        tracing::info!(
            window = self.window,
            ?cancelled,
            kind = ?self.kind,
            "grab do cliente encerrado"
        );
    }

    fn apply_motion(&mut self, data: &mut Compositor, pointer: Point<f64, Logical>) {
        let delta = pointer - self.start_pointer;
        let Some(window) = mapped_window(&data.space, self.toplevel.wl_surface()) else {
            return;
        };
        match self.kind {
            GrabKind::Move => {
                let location = (
                    (f64::from(self.start_location.x) + delta.x).round() as i32,
                    (f64::from(self.start_location.y) + delta.y).round() as i32,
                );
                data.space.map_element(window, location, false);
            }
            GrabKind::Resize => {
                let dx = delta.x.round() as i32;
                let dy = delta.y.round() as i32;
                let width = (self.start_size.w + if self.edges.0 { -dx } else { dx }).max(1);
                let height = (self.start_size.h + if self.edges.1 { -dy } else { dy }).max(1);
                let location = (
                    if self.edges.0 {
                        self.start_location.x + dx
                    } else {
                        self.start_location.x
                    },
                    if self.edges.1 {
                        self.start_location.y + dy
                    } else {
                        self.start_location.y
                    },
                );
                self.toplevel.with_pending_state(|state| {
                    state.size = Some(Size::<i32, Logical>::new(width, height));
                });
                self.toplevel.send_pending_configure();
                tracing::info!(width, height, ?location, "resize de cliente aplicado");
                data.space.map_element(window, location, false);
            }
        }
        // A moldura já acompanha o cliente no compositor, usando o último
        // buffer WebKit e apenas relocando o recorte. O snapshot limitado a um
        // por quadro continua útil para a política JS (snap/preview), nunca
        // como mecanismo de oclusão nem como pré-condição do movimento.
        if self.last_snapshot.elapsed() >= Duration::from_millis(16) {
            data.send_snapshot();
            self.last_snapshot = Instant::now();
        }
    }
}

impl PointerGrab<Compositor> for ClientDragGrab {
    fn motion(
        &mut self,
        data: &mut Compositor,
        handle: &mut PointerInnerHandle<'_, Compositor>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        self.last_pointer = event.location;
        self.apply_motion(data, event.location);
        self.emit(data, GrabPhase::Move, event.location);
    }

    fn relative_motion(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        _event: &RelativeMotionEvent,
    ) {
    }

    fn button(
        &mut self,
        data: &mut Compositor,
        handle: &mut PointerInnerHandle<'_, Compositor>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        if event.state == ButtonState::Released && event.button == self.start_data.button {
            self.finish(data, false);
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut Compositor,
        handle: &mut PointerInnerHandle<'_, Compositor>,
        details: AxisFrame,
    ) {
        handle.axis(data, details);
    }

    fn frame(&mut self, data: &mut Compositor, handle: &mut PointerInnerHandle<'_, Compositor>) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GestureSwipeBeginEvent,
    ) {
    }
    fn gesture_swipe_update(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GestureSwipeUpdateEvent,
    ) {
    }
    fn gesture_swipe_end(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GestureSwipeEndEvent,
    ) {
    }
    fn gesture_pinch_begin(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GesturePinchBeginEvent,
    ) {
    }
    fn gesture_pinch_update(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GesturePinchUpdateEvent,
    ) {
    }
    fn gesture_pinch_end(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GesturePinchEndEvent,
    ) {
    }
    fn gesture_hold_begin(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GestureHoldBeginEvent,
    ) {
    }
    fn gesture_hold_end(
        &mut self,
        _data: &mut Compositor,
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _event: &GestureHoldEndEvent,
    ) {
    }

    fn start_data(&self) -> &PointerGrabStartData<Compositor> {
        &self.start_data
    }

    fn unset(&mut self, _data: &mut Compositor) {
        // Chamado tanto no release normal (depois de `finish`) quanto quando o
        // grab é substituído. Não se deve restaurar a posição aqui: isso
        // desfaria o move/resize recém-aplicado.
        self.cancelled = true;
    }
}
