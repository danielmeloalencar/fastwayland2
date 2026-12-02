mod capture;
mod config;
mod control;
mod cursor;
mod drm;
mod geometry;
mod grab;
mod handlers;
mod input;
mod scene;
mod shell;
mod spike;
mod state;
mod winit;

use std::{
    error::Error,
    path::PathBuf,
    process::{Command, Stdio},
};

use calloop::signals::{Signal, Signals};
use config::{BackendChoice, Config};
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
    backend: Option<Backend>,
    command: Option<Vec<String>>,
    control_socket: Option<PathBuf>,
    config: Option<PathBuf>,
}

fn usage() {
    println!(
        "fw-compositor — base do compositor fast-wayland (M1)\n\nUso:\n  fw-compositor [--backend winit|drm] [--config <arquivo.json>] [--control-socket <caminho>] [--command <programa> [argumentos...]]\n\nBackends: winit (padrão, aninhado/dev/CI) e drm (sessão real: TTY ativa, libseat/logind, GBM/KMS e libinput). A configuração vem de --config, $FW_CONFIG, $XDG_CONFIG_HOME/fast-wayland/config.json ou dos defaults; a CLI tem precedência. Opções: backend, seat_name, keymap (us|abnt2), keyboard_repeat {{ delay, rate }}, control_socket. O socket Unix aceita `stop` para encerramento remoto. Super+Shift+E encerra localmente sem repassar o atalho ao cliente."
    );
}

fn options() -> Result<Option<Options>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut options = Options {
        backend: None,
        command: None,
        control_socket: std::env::var_os("FW_COMPOSITOR_CONTROL_SOCKET").map(PathBuf::from),
        config: std::env::var_os("FW_CONFIG").map(PathBuf::from),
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
                options.backend = Some(match backend.as_str() {
                    "winit" => Backend::Winit,
                    "drm" => Backend::Drm,
                    _ => return Err(format!("backend desconhecido: {backend}")),
                });
                index += 2;
            }
            "--control-socket" => {
                let Some(path) = args.get(index + 1) else {
                    return Err("--control-socket exige um caminho".into());
                };
                options.control_socket = Some(PathBuf::from(path));
                index += 2;
            }
            "--config" => {
                let Some(path) = args.get(index + 1) else {
                    return Err("--config exige um caminho".into());
                };
                options.config = Some(PathBuf::from(path));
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

fn backend_choice(backend: Option<Backend>) -> Option<BackendChoice> {
    backend.map(|backend| match backend {
        Backend::Winit => BackendChoice::Winit,
        Backend::Drm => BackendChoice::Drm,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let Some(options) = options().inspect_err(|_| usage())? else {
        return Ok(());
    };
    let config = Config::load(options.config.as_ref())?.with_overrides(
        backend_choice(options.backend),
        options.control_socket.clone(),
    );
    let backend = match config.backend {
        BackendChoice::Winit => Backend::Winit,
        BackendChoice::Drm => Backend::Drm,
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init()
        .ok();
    tracing::info!(
        ?backend,
        seat = %config.seat_name,
        "configuração do compositor carregada"
    );

    let mut event_loop: EventLoop<CalloopData> = EventLoop::try_new()?;
    init_signals(&mut event_loop)?;
    let display: Display<Compositor> = Display::new()?;
    let display_handle = display.handle();
    let state = Compositor::new(&mut event_loop, display, &config)?;
    let socket_name = state.socket_name.clone();
    let mut data = CalloopData {
        state,
        display_handle,
        drm_backend: None,
    };
    data.state.init_geometry_ipc(&mut event_loop)?;
    if let Some(path) = config.control_socket.clone() {
        control::init_control(&mut event_loop, path)?;
    }
    shell::init_shell_supervisor(&mut event_loop, data.state.shell_socket_name.clone())?;

    match backend {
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
    if matches!(backend, Backend::Drm) {
        tracing::info!(
            "recursos DRM/GBM/EGL e sessão libseat liberados após o Drop do dispositivo"
        );
    }
    run_result?;
    shutdown_result?;
    tracing::info!(?backend, "compositor encerrado");
    Ok(())
}
