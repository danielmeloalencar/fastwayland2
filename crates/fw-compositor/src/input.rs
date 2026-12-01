use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Device, Event, InputBackend,
        InputEvent, KeyState, KeyboardKeyEvent, Keycode, PointerAxisEvent, PointerButtonEvent,
        PointerMotionEvent,
    },
    input::{
        keyboard::{keysyms, FilterResult, Keysym, ModifiersState},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::compositor::get_parent,
};

use crate::Compositor;

fn is_emergency_shortcut(modifiers: &ModifiersState, keysym: Keysym) -> bool {
    // Super+Shift+E. Diferente de Ctrl+Alt+Shift+Esc, esta combinação não é
    // uma Secure Attention Key do console do kernel.
    modifiers.logo && modifiers.shift && keysym == keysyms::KEY_E.into()
}

impl Compositor {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::DeviceAdded { device, .. } => {
                tracing::info!(device = device.name(), "dispositivo libinput adicionado");
            }
            InputEvent::DeviceRemoved { device, .. } => {
                tracing::info!(device = device.name(), "dispositivo libinput removido");
            }
            InputEvent::Keyboard { event, .. } => {
                self.keyboard_input(event.key_code(), event.state(), event.time_msec());
            }
            InputEvent::PointerMotion { event, .. } => {
                let Some(pointer) = self.seat.get_pointer() else {
                    return;
                };
                let mut location = pointer.current_location() + event.delta();
                if let Some(geometry) = self
                    .space
                    .outputs()
                    .next()
                    .and_then(|output| self.space.output_geometry(output))
                {
                    let max_x = geometry.loc.x + (geometry.size.w - 1).max(0);
                    let max_y = geometry.loc.y + (geometry.size.h - 1).max(0);
                    location.x = location.x.clamp(geometry.loc.x as f64, max_x as f64);
                    location.y = location.y.clamp(geometry.loc.y as f64, max_y as f64);
                }
                self.pointer_motion(location, event.time_msec());
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(output) = self.space.outputs().next() else {
                    return;
                };
                let Some(output_geometry) = self.space.output_geometry(output) else {
                    return;
                };
                let location =
                    event.position_transformed(output_geometry.size) + output_geometry.loc.to_f64();
                self.pointer_motion(location, event.time_msec());
            }
            InputEvent::PointerButton { event, .. } => {
                self.pointer_button(event.button_code(), event.state(), event.time_msec());
            }
            InputEvent::PointerAxis { event, .. } => {
                let Some(pointer) = self.seat.get_pointer() else {
                    return;
                };
                let horizontal = event.amount(Axis::Horizontal).unwrap_or_else(|| {
                    event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.0
                });
                let vertical = event.amount(Axis::Vertical).unwrap_or_else(|| {
                    event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.0
                });
                let mut frame = AxisFrame::new(event.time_msec()).source(event.source());
                if horizontal != 0.0 {
                    frame = frame.value(Axis::Horizontal, horizontal);
                    if let Some(discrete) = event.amount_v120(Axis::Horizontal) {
                        frame = frame.v120(Axis::Horizontal, discrete as i32);
                    }
                }
                if vertical != 0.0 {
                    frame = frame.value(Axis::Vertical, vertical);
                    if let Some(discrete) = event.amount_v120(Axis::Vertical) {
                        frame = frame.v120(Axis::Vertical, discrete as i32);
                    }
                }
                if event.source() == AxisSource::Finger {
                    if event.amount(Axis::Horizontal) == Some(0.0) {
                        frame = frame.stop(Axis::Horizontal);
                    }
                    if event.amount(Axis::Vertical) == Some(0.0) {
                        frame = frame.stop(Axis::Vertical);
                    }
                }
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
    }

    /// Encaminha uma tecla ao cliente focado. O atalho de emergência é
    /// interceptado antes do cliente e usado também pelo socket de controle
    /// dos ensaios (M1-08).
    pub fn keyboard_input(&mut self, code: Keycode, state: KeyState, time: u32) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let pressed = state == KeyState::Pressed;
        keyboard.input::<(), _>(
            self,
            code,
            state,
            SERIAL_COUNTER.next_serial(),
            time,
            |compositor, modifiers, keysym| {
                let keysym = keysym.modified_sym();
                if pressed && is_emergency_shortcut(modifiers, keysym) {
                    tracing::info!("atalho de emergência Super+Shift+E recebido");
                    compositor.loop_signal.stop();
                    FilterResult::Intercept(())
                } else {
                    if pressed {
                        tracing::info!(?keysym, ?code, "tecla repassada ao cliente");
                    }
                    FilterResult::Forward
                }
            },
        );
    }

    pub fn pointer_motion(&mut self, location: Point<f64, Logical>, time: u32) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let under = self.surface_under(location);
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: u32) {
        let (Some(pointer), Some(keyboard)) = (self.seat.get_pointer(), self.seat.get_keyboard())
        else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        if state == ButtonState::Pressed && !pointer.is_grabbed() {
            let target = self
                .surface_under(pointer.current_location())
                .map(|(surface, _)| {
                    let mut root = surface;
                    while let Some(parent) = get_parent(&root) {
                        root = parent;
                    }
                    root
                });
            let window = target.as_ref().and_then(|surface| {
                self.space
                    .elements()
                    .find(|window| {
                        window
                            .toplevel()
                            .is_some_and(|toplevel| toplevel.wl_surface() == surface)
                    })
                    .cloned()
            });
            let is_shell = target
                .as_ref()
                .is_some_and(|surface| self.is_shell_surface(surface));
            tracing::info!(
                location = ?pointer.current_location(),
                is_shell,
                has_client = window.is_some(),
                "botão do ponteiro direcionado"
            );
            if let (Some(window), false) = (window.as_ref(), is_shell) {
                self.space.raise_element(window, true);
            }
            self.space.elements().for_each(|candidate| {
                let activated = !is_shell && Some(candidate) == window.as_ref();
                candidate.set_activated(activated);
                if let Some(toplevel) = candidate.toplevel() {
                    toplevel.send_pending_configure();
                }
            });
            match target {
                Some(surface) => keyboard.set_focus(self, Some(surface), serial),
                None => keyboard.set_focus(self, Option::<WlSurface>::None, serial),
            }
        }
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial,
                time,
            },
        );
        pointer.frame(self);
        // Soltura adiada pelo fim de um grab de arrasto: o mutex do ponteiro
        // já foi liberado; reentrega motion+botão pelo caminho normal, com o
        // foco recalculado sob o ponteiro (o mesmo de qualquer clique).
        if let Some((button, location, time)) = self.pending_grab_release.take() {
            self.pointer_motion(location, time);
            self.pointer_button(button, ButtonState::Released, time);
        }
    }
}

#[cfg(test)]
mod tests {
    use smithay::input::keyboard::{keysyms, ModifiersState};

    use super::is_emergency_shortcut;

    #[test]
    fn emergency_shortcut_requires_super_shift_and_e() {
        let modifiers = ModifiersState {
            logo: true,
            shift: true,
            ..Default::default()
        };
        assert!(is_emergency_shortcut(&modifiers, keysyms::KEY_E.into()));
        assert!(!is_emergency_shortcut(&modifiers, keysyms::KEY_R.into()));
        assert!(!is_emergency_shortcut(
            &ModifiersState {
                logo: false,
                ..modifiers
            },
            keysyms::KEY_E.into()
        ));
        assert!(!is_emergency_shortcut(
            &ModifiersState {
                shift: false,
                ..modifiers
            },
            keysyms::KEY_E.into()
        ));
        // O atalho antigo não deve mais encerrar o compositor.
        let old = ModifiersState {
            ctrl: true,
            alt: true,
            shift: true,
            ..Default::default()
        };
        assert!(!is_emergency_shortcut(&old, keysyms::KEY_Escape.into()));
    }
}
