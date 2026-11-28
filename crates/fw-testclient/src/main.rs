use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    os::fd::AsFd,
};

use wayland_client::{
    delegate_noop,
    protocol::{wl_buffer, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_surface},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

struct State {
    running: bool,
    base_surface: Option<wl_surface::WlSurface>,
    buffer: Option<wl_buffer::WlBuffer>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    xdg_surface: Option<(xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel)>,
    configured: bool,
}

fn usage() {
    println!(
        "fw-testclient (spike M0-05)\n\nUso:\n  fw-testclient --solid\n\nAbre um toplevel fullscreen verde sólido via xdg-shell/wl_shm."
    );
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        usage();
        return Ok(());
    }
    if args.first().map(String::as_str) != Some("--solid") || args.len() != 1 {
        usage();
        return Err("argumentos inválidos".into());
    }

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
    };
    println!("cliente sólido iniciado");
    while state.running {
        event_queue.blocking_dispatch(&mut state)?;
    }
    Ok(())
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
                    match solid_buffer(&shm, qh) {
                        Ok(buffer) => {
                            state.buffer = Some(buffer);
                            state.attach_buffer();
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
        toplevel.set_title("fast-wayland solid client".into());
        toplevel.set_app_id("dev.fast_wayland.TestSolid".into());
        toplevel.set_fullscreen(None);
        surface.commit();
        self.xdg_surface = Some((xdg_surface, toplevel));
    }

    fn attach_buffer(&self) {
        if !self.configured {
            return;
        }
        let (Some(surface), Some(buffer)) = (&self.base_surface, &self.buffer) else {
            return;
        };
        surface.attach(Some(buffer), 0, 0);
        surface.commit();
    }
}

fn solid_buffer(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<State>,
) -> Result<wl_buffer::WlBuffer, Box<dyn Error>> {
    let mut file = tempfile::tempfile()?;
    draw_solid(&mut file)?;
    let pool = shm.create_pool(file.as_fd(), (WIDTH * HEIGHT * 4) as i32, qh, ());
    Ok(pool.create_buffer(
        0,
        WIDTH as i32,
        HEIGHT as i32,
        (WIDTH * 4) as i32,
        wl_shm::Format::Argb8888,
        qh,
        (),
    ))
}

fn draw_solid(file: &mut File) -> std::io::Result<()> {
    let mut writer = BufWriter::new(file);
    for _ in 0..WIDTH * HEIGHT {
        writer.write_all(&[0x20, 0xc0, 0x20, 0xff])?;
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

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surface.ack_configure(serial);
            state.configured = true;
            state.attach_buffer();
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
