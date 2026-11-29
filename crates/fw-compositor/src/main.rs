mod control;
mod drm;
mod geometry;
mod handlers;
mod input;
mod spike;
mod state;
mod winit;

use std::{
    error::Error,
    path::PathBuf,
    process::{Command, Stdio},
};

use calloop::signals::{Signal, Signals};
use smithay::reexports::{
    calloop::EventLoop,
    wayland_server::{Display, DisplayHandle},
};
use state::Compositor;

pub struct CalloopData {
    state: Compositor,
    display_handle: DisplayHandle,
    drm_backend: Option<drm::SharedDrmBackend>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Backend {
    Winit,
    Drm,
}

struct Options {
    backend: Backend,
    command: Option<Vec<String>>,
    control_socket: Option<PathBuf>,
}

fn usage() {
    println!(
        "fw-compositor (spikes M0-04/M0-08)\n\nUso:\n  fw-compositor [--backend winit|drm] [--control-socket <caminho>] [--command <programa> [argumentos...]]\n\nO backend padrão é winit. O backend DRM exige uma TTY ativa, libseat, GBM/KMS e libinput. O socket Unix aceita o datagrama `stop` para encerramento remoto. Super+Shift+E encerra localmente sem repassar o atalho ao cliente."
    );
}

fn options() -> Result<Option<Options>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut options = Options {
        backend: Backend::Winit,
        command: None,
        control_socket: std::env::var_os("FW_COMPOSITOR_CONTROL_SOCKET").map(PathBuf::from),
    };
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => {
                usage();
                return Ok(None);
            }
            "--backend" => {
                let Some(backend) = args.get(index + 1) else {
                    return Err("--backend exige winit ou drm".into());
                };
                options.backend = match backend.as_str() {
                    "winit" => Backend::Winit,
                    "drm" => Backend::Drm,
                    _ => return Err(format!("backend desconhecido: {backend}")),
                };
                index += 2;
            }
            "--control-socket" => {
                let Some(path) = args.get(index + 1) else {
                    return Err("--control-socket exige um caminho".into());
                };
                options.control_socket = Some(PathBuf::from(path));
                index += 2;
            }
            "--command" => {
                if index + 1 >= args.len() {
                    return Err("--command exige um programa".into());
                }
                options.command = Some(args[index + 1..].to_vec());
                break;
            }
            argument => return Err(format!("argumento desconhecido: {argument}")),
        }
    }
    Ok(Some(options))
}

fn init_signals(event_loop: &mut EventLoop<CalloopData>) -> Result<(), Box<dyn Error>> {
    let signals = Signals::new(&[Signal::SIGTERM, Signal::SIGINT, Signal::SIGHUP])?;
    event_loop
        .handle()
        .insert_source(signals, |event, _, data| {
            tracing::info!(signal = ?event.signal(), "sinal de encerramento recebido");
            data.state.loop_signal.stop();
        })?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let Some(options) = options().inspect_err(|_| usage())? else {
        return Ok(());
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init()
        .ok();

    let mut event_loop: EventLoop<CalloopData> = EventLoop::try_new()?;
    init_signals(&mut event_loop)?;
    let display: Display<Compositor> = Display::new()?;
    let display_handle = display.handle();
    let state = Compositor::new(&mut event_loop, display)?;
    let socket_name = state.socket_name.clone();
    let mut data = CalloopData {
        state,
        display_handle,
        drm_backend: None,
    };
    data.state.init_geometry_ipc(&mut event_loop)?;
    if let Some(path) = options.control_socket {
        control::init_control(&mut event_loop, path)?;
    }

    match options.backend {
        Backend::Winit => {
            winit::init_winit(&mut event_loop, &mut data)?;
            tracing::info!(socket = ?socket_name, "compositor winit pronto");
        }
        Backend::Drm => {
            if let Err(error) = drm::init_drm(&mut event_loop, &mut data) {
                if let Err(shutdown_error) = drm::shutdown(&mut data) {
                    tracing::error!(%shutdown_error, "falha adicional ao liberar DRM após erro de inicialização");
                }
                return Err(error);
            }
            tracing::info!(socket = ?socket_name, "compositor DRM pronto");
        }
    }

    if let Some(command) = options.command {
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

    let run_result = event_loop.run(None, &mut data, |_| {});
    let shutdown_result = drm::shutdown(&mut data);
    // Os notifiers possuem as últimas referências fortes ao DRM e à libseat.
    // Derrubá-los aqui conclui a liberação antes da saída, em vez de deixar
    // recursos vivos até a finalização implícita do processo.
    drop(event_loop);
    if matches!(options.backend, Backend::Drm) {
        tracing::info!(
            "recursos DRM/GBM/EGL e sessão libseat liberados após o Drop do dispositivo"
        );
    }
    run_result?;
    shutdown_result?;
    tracing::info!(backend = ?options.backend, "compositor encerrado");
    Ok(())
}
