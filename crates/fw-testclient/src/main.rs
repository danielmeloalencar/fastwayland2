use std::{
    error::Error,
    fs::File,
    io::{BufWriter, ErrorKind, Read, Write},
    os::fd::{AsFd, AsRawFd},
};

use wayland_client::{
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
    Connection, Dispatch, DispatchError, QueueHandle,
};
use wayland_protocols::{
    wp::cursor_shape::v1::client::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
};

#[derive(Clone, Copy)]
struct SurfaceSpec {
    width: u32,
    height: u32,
    color: [u8; 4],
    app_id: &'static str,
    title: &'static str,
    fullscreen: bool,
    /// Modo de instrumentação CSD: responde a cliques com pedidos do protocolo.
    csd: bool,
    /// Modo de instrumentação de seat: teclado e cursor-shape.
    input: bool,
}

struct State {
    running: bool,
    base_surface: Option<wl_surface::WlSurface>,
    buffer: Option<wl_buffer::WlBuffer>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    xdg_surface: Option<(xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel)>,
    configured: bool,
    frame_reported: bool,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    spec: SurfaceSpec,
    csd_step: u32,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    cursor_manager: Option<WpCursorShapeManagerV1>,
    cursor_device: Option<WpCursorShapeDeviceV1>,
}

fn usage() {
    println!(
        "fw-testclient (spikes M0-05/M0-06 e instrumentação CSD M1-07)\n\nUso:\n  fw-testclient --solid\n  fw-testclient --scene <a|b|c>\n  fw-testclient --csd\n  fw-testclient --input\n\n`--csd` abre uma janela com window geometry deslocada (sombras) e, a cada\nclique, pede move/resize/menu/maximize/unmaximize/fullscreen/unfullscreen/\nminimize, em ciclo, usando o serial real do botão. `--input` informa o\nkeymap recebido, teclas e pedidos wp_cursor_shape."
    );
}

/// Cor do cliente de teste. `FW_TESTCLIENT_COLOR=rrggbb` permite diferenciar
/// visualmente sessões consecutivas do ensaio de DRM (verde → magenta).
fn test_color() -> [u8; 4] {
    let Some(raw) = std::env::var_os("FW_TESTCLIENT_COLOR") else {
        return [0x30, 0xff, 0x30, 0xff];
    };
    let raw = raw.to_string_lossy();
    let raw = raw.trim_start_matches('#');
    if raw.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&raw[0..2], 16),
            u8::from_str_radix(&raw[2..4], 16),
            u8::from_str_radix(&raw[4..6], 16),
        ) {
            return [r, g, b, 0xff];
        }
    }
    [0x30, 0xff, 0x30, 0xff]
}

fn options() -> Result<Option<SurfaceSpec>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        usage();
        return Ok(None);
    }
    let solid = SurfaceSpec {
        width: 1280,
        height: 800,
        color: test_color(),
        app_id: "dev.fast_wayland.TestSolid",
        title: "fast-wayland solid client",
        fullscreen: true,
        csd: false,
        input: false,
    };
    match args.as_slice() {
        [mode] if mode == "--solid" => Ok(Some(solid)),
        [mode] if mode == "--input" => Ok(Some(SurfaceSpec {
            app_id: "dev.fast_wayland.TestInput",
            title: "fast-wayland input client",
            fullscreen: false,
            input: true,
            ..solid
        })),
        [mode] if mode == "--csd" => Ok(Some(SurfaceSpec {
            width: 360,
            height: 260,
            color: [0x30, 0x60, 0xc0, 0xff],
            app_id: "dev.fast_wayland.TestA",
            title: "fast-wayland csd client",
            fullscreen: false,
            csd: true,
            input: false,
        })),
        [mode, name] if mode == "--scene" => {
            let (color, app_id, title) = match name.as_str() {
                "a" => (
                    [0x20, 0x20, 0xd0, 0xff],
                    "dev.fast_wayland.TestA",
                    "scene A",
                ),
                "b" => (
                    [0x30, 0xff, 0x30, 0xff],
                    "dev.fast_wayland.TestB",
                    "scene B",
                ),
                "c" => (
                    [0xd0, 0x40, 0x20, 0xff],
                    "dev.fast_wayland.TestC",
                    "scene C",
                ),
                _ => return Err("--scene exige a, b ou c".into()),
            };
            Ok(Some(SurfaceSpec {
                width: 360,
                height: 260,
                color,
                app_id,
                title,
                fullscreen: false,
                csd: false,
                input: false,
            }))
        }
        _ => {
            usage();
            Err("argumentos inválidos".into())
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let Some(spec) = options()? else {
        return Ok(());
    };
    let connection = Connection::connect_to_env()?;
    let mut event_queue = connection.new_event_queue();
    let qh = event_queue.handle();
    connection.display().get_registry(&qh, ());
    let mut state = State {
        running: true,
        base_surface: None,
        buffer: None,
        wm_base: None,
        xdg_surface: None,
        configured: false,
        frame_reported: false,
        seat: None,
        pointer: None,
        spec,
        csd_step: 0,
        keyboard: None,
        cursor_manager: None,
        cursor_device: None,
    };
    println!("cliente {} iniciado", spec.app_id);
    while state.running {
        match event_queue.blocking_dispatch(&mut state) {
            Ok(_) => {}
            // O compositor fecha o socket ao encerrar uma sessão de teste;
            // EPIPE aqui é o fim esperado, não uma falha do cliente.
            Err(error) if is_expected_compositor_disconnect(&error) => {
                println!("conexão Wayland fechada pelo compositor; cliente encerrado");
                break;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn is_expected_compositor_disconnect(error: &DispatchError) -> bool {
    matches!(
        error,
        DispatchError::Backend(WaylandError::Io(io_error))
            if io_error.kind() == ErrorKind::BrokenPipe
    )
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    let compositor =
                        registry.bind::<wl_compositor::WlCompositor, _, _>(name, 4, qh, ());
                    state.base_surface = Some(compositor.create_surface(qh, ()));
                    state.init_xdg_surface(qh);
                }
                "wl_shm" => {
                    let shm = registry.bind::<wl_shm::WlShm, _, _>(name, 1, qh, ());
                    match solid_buffer(&shm, qh, state.spec) {
                        Ok(buffer) => {
                            state.buffer = Some(buffer);
                            state.attach_buffer(qh);
                        }
                        Err(error) => {
                            eprintln!("não foi possível criar buffer: {error}");
                            state.running = false;
                        }
                    }
                }
                "xdg_wm_base" => {
                    state.wm_base = Some(registry.bind(name, 6, qh, ()));
                    state.init_xdg_surface(qh);
                }
                "wl_seat" => {
                    let seat = registry.bind::<wl_seat::WlSeat, _, _>(name, 1, qh, ());
                    state.pointer = Some(seat.get_pointer(qh, ()));
                    if state.spec.input {
                        state.keyboard = Some(seat.get_keyboard(qh, ()));
                        if let (Some(pointer), Some(manager)) =
                            (&state.pointer, &state.cursor_manager)
                        {
                            state.cursor_device = Some(manager.get_pointer(pointer, qh, ()));
                        }
                    }
                    state.seat = Some(seat);
                }
                "wp_cursor_shape_manager_v1" if state.spec.input => {
                    let manager = registry.bind::<WpCursorShapeManagerV1, _, _>(name, 1, qh, ());
                    if let Some(pointer) = &state.pointer {
                        state.cursor_device = Some(manager.get_pointer(pointer, qh, ()));
                    }
                    state.cursor_manager = Some(manager);
                    println!("input: cursor_shape_manager disponível");
                }
                _ => {}
            }
        }
    }
}

impl State {
    fn init_xdg_surface(&mut self, qh: &QueueHandle<Self>) {
        if self.xdg_surface.is_some() {
            return;
        }
        let (Some(wm_base), Some(surface)) = (&self.wm_base, &self.base_surface) else {
            return;
        };
        let xdg_surface = wm_base.get_xdg_surface(surface, qh, ());
        let toplevel = xdg_surface.get_toplevel(qh, ());
        toplevel.set_title(self.spec.title.into());
        toplevel.set_app_id(self.spec.app_id.into());
        if self.spec.csd {
            // Origem deslocada dentro do buffer: margens de sombra CSD.
            xdg_surface.set_window_geometry(20, 15, 320, 230);
        }
        if self.spec.fullscreen {
            toplevel.set_fullscreen(None);
        }
        surface.commit();
        self.xdg_surface = Some((xdg_surface, toplevel));
    }

    fn attach_buffer(&self, qh: &QueueHandle<Self>) {
        if !self.configured {
            return;
        }
        let (Some(surface), Some(buffer)) = (&self.base_surface, &self.buffer) else {
            return;
        };
        surface.attach(Some(buffer), 0, 0);
        surface.frame(qh, ());
        surface.commit();
    }
}

fn solid_buffer(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<State>,
    spec: SurfaceSpec,
) -> Result<wl_buffer::WlBuffer, Box<dyn Error>> {
    let mut file = tempfile::tempfile()?;
    draw_solid(&mut file, spec)?;
    let pool = shm.create_pool(file.as_fd(), (spec.width * spec.height * 4) as i32, qh, ());
    Ok(pool.create_buffer(
        0,
        spec.width as i32,
        spec.height as i32,
        (spec.width * 4) as i32,
        wl_shm::Format::Argb8888,
        qh,
        (),
    ))
}

fn draw_solid(file: &mut File, spec: SurfaceSpec) -> std::io::Result<()> {
    let mut writer = BufWriter::new(file);
    for _ in 0..spec.width * spec.height {
        writer.write_all(&spec.color)?;
    }
    writer.flush()
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_callback::Event::Done { .. }) && !state.frame_reported {
            state.frame_reported = true;
            println!("primeiro quadro do cliente confirmado pelo compositor");
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surface.ack_configure(serial);
            state.configured = true;
            state.attach_buffer(qh);
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Close = event {
            state.running = false;
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if !state.spec.input {
            return;
        }
        match event {
            wl_keyboard::Event::Keymap {
                format: wayland_client::WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                // `/proc/self/fd` evita assumir a propriedade de um fd emprestado.
                let path = format!("/proc/self/fd/{}", fd.as_raw_fd());
                let mut keymap = vec![0_u8; size as usize];
                if let Ok(mut file) = File::open(&path) {
                    if file.read_exact(&mut keymap).is_ok() {
                        let text = String::from_utf8_lossy(&keymap);
                        let heads: Vec<&str> = text
                            .lines()
                            .filter(|line| {
                                line.contains("xkb_symbols") || line.contains("name[Group1]")
                            })
                            .take(4)
                            .collect();
                        println!("input: keymap-head={}", heads.join(" | "));
                        let layout = if text.contains("Portuguese (Brazil)") {
                            "abnt2"
                        } else if text.contains("English (US)") {
                            "us"
                        } else {
                            "unknown"
                        };
                        println!("input: keymap={layout}");
                    }
                }
            }
            wl_keyboard::Event::Enter { serial, .. } => {
                if let Some(device) = &state.cursor_device {
                    device.set_shape(serial, Shape::Pointer);
                    println!("input: cursor_shape definido serial={serial}");
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                println!("input: key {key} {key_state:?}");
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.spec.input {
            if let wl_pointer::Event::Enter { serial, .. } = event {
                if let Some(device) = &state.cursor_device {
                    device.set_shape(serial, Shape::Pointer);
                    println!("input: cursor_shape definido no enter serial={serial}");
                }
                return;
            }
        }
        if !state.spec.csd {
            return;
        }
        let wl_pointer::Event::Button {
            serial,
            button,
            state: wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        else {
            return;
        };
        let (Some(seat), Some((_, toplevel))) = (&state.seat, &state.xdg_surface) else {
            return;
        };
        let step = state.csd_step;
        state.csd_step += 1;
        let _ = button;
        match step % 8 {
            0 => {
                toplevel._move(seat, serial);
                println!("csd: move serial={serial}");
            }
            1 => {
                toplevel.resize(seat, serial, xdg_toplevel::ResizeEdge::BottomRight);
                println!("csd: resize serial={serial}");
            }
            2 => {
                toplevel.show_window_menu(seat, serial, 10, 10);
                println!("csd: show_window_menu serial={serial}");
            }
            3 => {
                toplevel.set_maximized();
                println!("csd: set_maximized");
            }
            4 => {
                toplevel.unset_maximized();
                println!("csd: unset_maximized");
            }
            5 => {
                toplevel.set_fullscreen(None);
                println!("csd: set_fullscreen");
            }
            6 => {
                toplevel.unset_fullscreen();
                println!("csd: unset_fullscreen");
            }
            _ => {
                toplevel.set_minimized();
                println!("csd: set_minimized");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_expected_compositor_disconnect;
    use wayland_client::{backend::WaylandError, DispatchError};

    #[test]
    fn broken_pipe_no_fim_do_compositor_e_encerramento_normal() {
        let error = DispatchError::Backend(WaylandError::Io(std::io::Error::from_raw_os_error(32)));
        assert!(is_expected_compositor_disconnect(&error));
    }
}
