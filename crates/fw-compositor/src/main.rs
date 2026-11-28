mod geometry;
mod handlers;
mod input;
mod state;
mod winit;

use std::error::Error;
use std::process::{Command, Stdio};

use smithay::reexports::{
    calloop::EventLoop,
    wayland_server::{Display, DisplayHandle},
};
use state::Compositor;

pub struct CalloopData {
    state: Compositor,
    display_handle: DisplayHandle,
}

fn usage() {
    println!(
        "fw-compositor (spike M0-04)\n\nUso:\n  fw-compositor\n  fw-compositor --command <programa> [argumentos...]\n\nO backend aninhado winit cria um socket Wayland próprio e o exporta para o comando."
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
    let command = match args.first().map(String::as_str) {
        None => None,
        Some("--command") if args.len() > 1 => Some(&args[1..]),
        _ => {
            usage();
            return Err("argumentos inválidos".into());
        }
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init()
        .ok();

    let mut event_loop: EventLoop<CalloopData> = EventLoop::try_new()?;
    let display: Display<Compositor> = Display::new()?;
    let display_handle = display.handle();
    let state = Compositor::new(&mut event_loop, display)?;
    let socket_name = state.socket_name.clone();
    let mut data = CalloopData {
        state,
        display_handle,
    };
    data.state.init_geometry_ipc(&mut event_loop)?;

    winit::init_winit(&mut event_loop, &mut data)?;
    tracing::info!(socket = ?socket_name, "compositor winit pronto");

    if let Some(command) = command {
        let mut child = Command::new(&command[0]);
        child
            .args(&command[1..])
            .env("WAYLAND_DISPLAY", &socket_name)
            .stdin(Stdio::null());
        match child.spawn() {
            Ok(child) => tracing::info!(pid = child.id(), "cliente inicial iniciado"),
            Err(error) => tracing::error!(%error, "não foi possível iniciar o cliente inicial"),
        }
    }

    event_loop.run(None, &mut data, |_| {})?;
    Ok(())
}
