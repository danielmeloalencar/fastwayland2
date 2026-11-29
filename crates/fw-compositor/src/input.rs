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
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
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
            if let Some((window, _)) = self
                .space
                .element_under(pointer.current_location())
                .map(|(window, location)| (window.clone(), location))
            {
                let app_id = window.toplevel().and_then(|toplevel| {
                    with_states(toplevel.wl_surface(), |states| {
                        states
                            .data_map
                            .get::<XdgToplevelSurfaceData>()
                            .and_then(|data| data.lock().ok())
                            .and_then(|data| data.app_id.clone())
                    })
                });
                tracing::info!(
                    location = ?pointer.current_location(),
                    app_id,
                    "botão do ponteiro direcionado"
                );
                self.space.raise_element(&window, true);
                self.raise_shell();
                if self.shell_surface.is_some() {
                    let shell_on_top = self.shell_surface.as_ref().is_some_and(|shell| {
                        self.space.elements().last().and_then(|window| {
                            window
                                .toplevel()
                                .map(|toplevel| toplevel.wl_surface() == shell)
                        }) == Some(true)
                    });
                    tracing::info!(shell_on_top, "ordem do plano do shell após clique");
                }
                self.space.elements().for_each(|candidate| {
                    candidate.set_activated(candidate == &window);
                    if let Some(toplevel) = candidate.toplevel() {
                        toplevel.send_pending_configure();
                    }
                });
                if let Some(toplevel) = window.toplevel() {
                    keyboard.set_focus(self, Some(toplevel.wl_surface().clone()), serial);
                }
            } else {
                self.space.elements().for_each(|window| {
                    window.set_activated(false);
                    if let Some(toplevel) = window.toplevel() {
                        toplevel.send_pending_configure();
                    }
                });
                keyboard.set_focus(self, Option::<WlSurface>::None, serial);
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
