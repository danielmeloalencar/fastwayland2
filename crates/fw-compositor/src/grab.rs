//! Grab interativo pedido pelo cliente (`xdg_toplevel.move`/`resize`).
//!
//! O compositor é a autoridade da geometria: o movimento bruto acontece aqui
//! (mecanismo) e os eventos enviados ao host permitem que a política do
//! desktop (snap/preview) intervenha. O grab é validado pelo serial do botão
//! e pela correspondência de cliente, como exige o protocolo.

use std::time::{Duration, Instant};

use fw_ipc::{
    messages::{Edge, Event, GrabKind, GrabPhase, Point as WirePoint},
    GeometryRect,
};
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
    wayland::{
        compositor::with_states, shell::xdg::SurfaceCachedState, shell::xdg::ToplevelSurface,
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
            // O resize acabou: um ack tardio do shell não pode armar a captura
            // do fundo limpo depois do `end`. O fundo já capturado permanece
            // até o commit final (ver `grab_release_pending`).
            data.resize_capture = None;
        }
        // Não chamar `seat.get_pointer()` aqui: o callback do grab já está
        // dentro do mutex do ponteiro e isso causaria deadlock (observado no
        // ensaio M1-07). Usamos a última posição recebida em `motion`.
        self.emit(data, GrabPhase::End, self.last_pointer);
        data.grab_capture_pending = None;
        // A cópia continua na cena até o WebKit commitar a moldura visível na
        // posição final; soltá-la antes deixaria um quadro sem decoração.
        data.grab_release_pending = Some((self.window.clone(), std::time::Instant::now()));
        // O snapshot volta à geometria viva. O resize_targets persiste até a
        // cópia ser liberada (commit pós-release): limpá-lo aqui faria a moldura
        // piscar de volta ao tamanho congelado antes de o DOM descongelar.
        data.window_geometry_targets.remove(&self.window);
        if cancelled {
            data.resize_targets.remove(&self.window);
        }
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
                // Respeita o tamanho mínimo do cliente: reduzir abaixo dele
                // cortava texto/botões da barra (fragmentos esticavam no
                // 9-slice ao re-expandir). O piso protege a decoração.
                let min = with_states(self.toplevel.wl_surface(), |states| {
                    states
                        .cached_state
                        .get::<SurfaceCachedState>()
                        .current()
                        .min_size
                });
                let width = (self.start_size.w + if self.edges.0 { -dx } else { dx })
                    .max(min.w)
                    .max(1);
                let height = (self.start_size.h + if self.edges.1 { -dy } else { dy })
                    .max(min.h)
                    .max(1);
                let eff_dx = if self.edges.0 {
                    self.start_size.w - width
                } else {
                    width - self.start_size.w
                };
                let eff_dy = if self.edges.1 {
                    self.start_size.h - height
                } else {
                    height - self.start_size.h
                };
                let location = (
                    if self.edges.0 {
                        self.start_location.x + eff_dx
                    } else {
                        self.start_location.x
                    },
                    if self.edges.1 {
                        self.start_location.y + eff_dy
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
                // Alvo dirigido pelo ponteiro: a moldura congelada o segue a
                // cada quadro (sem atraso); o snapshot o publica até o commit.
                let target = GeometryRect {
                    x: location.0,
                    y: location.1,
                    width,
                    height,
                };
                data.resize_targets.insert(self.window.clone(), target);
                data.window_geometry_targets
                    .insert(self.window.clone(), target);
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
        _handle: &mut PointerInnerHandle<'_, Compositor>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // Não limpa o foco durante o grab: o leave faria o WebKit cancelar o
        // press ativo — o pointerup nunca chegaria ao DOM, o botão ficaria
        // "preso" (seleção de texto no arrasto seguinte, cliques engolidos).
        // O movimento bruto é aplicado pelo compositor; a superfície sob o
        // ponteiro recebe motion+botão de novo na soltura (pending_grab_release).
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
        if event.state == ButtonState::Released && event.button == self.start_data.button {
            self.finish(data, false);
            handle.unset_grab(self, data, event.serial, event.time, false);
            // A soltura é reentregue pelo caminho normal de input logo após
            // este callback (ver `pointer_button`): dentro do grab o foco
            // interno foi limpo pelos motions e o botão não chegava ao
            // WebKit/cliente — o DOM ficava com o botão "preso", selecionava
            // texto no arrasto seguinte e engolia o próximo clique (nível 1
            // do G1: resize após move). Reentregar aqui dentro causaria
            // deadlock no mutex do ponteiro; por isso o adiamento.
            data.pending_grab_release = Some((event.button, self.last_pointer, event.time));
        } else {
            handle.button(data, event);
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

    fn unset(&mut self, data: &mut Compositor) {
        // Chamado tanto no release normal (depois de `finish`) quanto quando o
        // grab é substituído. Não se deve restaurar a posição aqui: isso
        // desfaria o move/resize recém-aplicado.
        self.cancelled = true;
        // Sem grab não há quem esconda a moldura: não deixar um handshake de
        // resize pendente capturar um fundo que já não pertence a arrasto algum.
        data.resize_capture = None;
    }
}
