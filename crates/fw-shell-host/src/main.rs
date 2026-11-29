mod drag;
mod scene;

use std::{
    cell::RefCell,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use fw_ipc::{GeometryRect, Seqpacket, ShellCommand};

use webkit6::{
    gdk::{
        self,
        cairo::{RectangleInt, Region},
    },
    gio::{self, ApplicationFlags},
    glib,
    gtk::{self, Application, ApplicationWindow, CssProvider},
    prelude::*,
    UserContentManager, WebView,
};

const APP_ID: &str = "dev.fast_wayland.Shell";
const SHELL_HTML: &str = r#"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>
  * { box-sizing: border-box; }
  html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; background: transparent; }
  body { color: white; font: 16px system-ui, sans-serif; }
  #badge {
    position: fixed; left: 40px; top: 40px; width: 260px; height: 96px;
    padding: 18px 22px; border: 1px solid rgba(255,255,255,.45); border-radius: 16px;
    background: rgba(190,35,65,.50); backdrop-filter: none;
  }
  #badge strong { display: block; font-size: 20px; }
  #dot { width: 12px; height: 12px; margin-top: 12px; border-radius: 50%; background: #fff; }
  #panel {
    position: fixed; left: 24px; right: 24px; bottom: 24px; height: 72px;
    display: flex; align-items: center; justify-content: space-between; padding: 0 26px;
    border: 1px solid rgba(255,255,255,.35); border-radius: 18px;
    background: rgba(15,35,80,.55);
  }
  #metrics { font-variant-numeric: tabular-nums; }
</style>
</head>
<body>
  <div id="badge"><strong>Shell WebKitGTK</strong>alpha + input region<div id="dot"></div></div>
  <div id="panel"><span>fast-wayland · cliente privilegiado</span><span id="metrics">iniciando</span></div>
<script>
  let frames = 0;
  let previous = performance.now();
  const started = previous;
  const dot = document.getElementById('dot');
  const metrics = document.getElementById('metrics');
  function frame(now) {
    frames++;
    dot.style.transform = `translateX(${Math.round((now - started) / 12 % 180)}px)`;
    if (now - previous >= 1000) {
      const fps = frames * 1000 / (now - previous);
      const value = fps.toFixed(2);
      metrics.textContent = `${value} FPS`;
      document.title = `fw-metrics fps=${value} frames=${frames}`;
      frames = 0;
      previous = now;
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
</script>
</body>
</html>"#;

#[derive(Clone)]
enum ShellContent {
    Basic,
    Scene,
    Drag(Rc<RefCell<scene::Rect>>),
    Bundle,
}

impl ShellContent {
    fn html(&self) -> &str {
        match self {
            Self::Basic => SHELL_HTML,
            Self::Scene => scene::HTML,
            Self::Drag(_) => drag::HTML,
            // O conteúdo real vem de fw://, registrado em build_window.
            Self::Bundle => "",
        }
    }

    fn input_regions(&self, width: i32, height: i32) -> Vec<RectangleInt> {
        match self {
            Self::Basic => vec![
                RectangleInt::new(40, 40, 260, 96),
                RectangleInt::new(24, (height - 96).max(0), (width - 48).max(0), 72),
            ],
            Self::Scene => scene::input_regions(),
            Self::Drag(rect) => {
                let rect = rect.borrow();
                vec![scene::Rect::new(rect.x, rect.y, rect.width, 12).to_cairo()]
            }
            // O bundle é a página inteira do shell: precisa receber
            // ponteiro/teclado em toda a superfície. Os buracos publicados
            // pelo JS são aplicados pelo compositor em `surface_under`, que
            // desvia o input para os clientes sob o plano do shell.
            Self::Bundle => vec![RectangleInt::new(0, 0, width, height)],
        }
    }

    fn update_drag_rect(&self, next: GeometryRect) {
        if let Self::Drag(rect) = self {
            *rect.borrow_mut() = scene::Rect::new(next.x, next.y, next.width, next.height);
        }
        // O bundle usa o IPC v1; a geometria do spike não se aplica.
    }
}

struct Options {
    metrics_file: Option<PathBuf>,
    content: ShellContent,
    bundle: Option<PathBuf>,
}

fn usage() {
    println!(
        "fw-shell-host — host do shell fast-wayland (M1)\n\nUso:\n  fw-shell-host [--bundle <diretorio>] [--metrics-file <caminho>] [--scene|--drag]\n\nAbre uma WebView WebKitGTK 6.0 transparente e fullscreen no socket Wayland reservado (WAYLAND_DISPLAY). --bundle carrega <dir>/index.html via fw:// com CSP sem rede. --scene/--drag são modos dos spikes M0."
    );
}

fn options() -> Result<Option<Options>, String> {
    let mut args = std::env::args().skip(1);
    let mut options = Options {
        metrics_file: None,
        content: ShellContent::Basic,
        bundle: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                usage();
                return Ok(None);
            }
            "--metrics-file" => {
                let Some(path) = args.next() else {
                    return Err("--metrics-file exige um caminho".into());
                };
                options.metrics_file = Some(PathBuf::from(path));
            }
            "--bundle" => {
                let Some(path) = args.next() else {
                    return Err("--bundle exige um diretório".into());
                };
                options.bundle = Some(PathBuf::from(path));
            }
            "--scene" => options.content = ShellContent::Scene,
            "--drag" => {
                options.content = ShellContent::Drag(Rc::new(RefCell::new(drag::INITIAL_RECT)));
            }
            _ => return Err(format!("argumento desconhecido: {arg}")),
        }
    }
    if options.bundle.is_none() {
        options.bundle = std::env::var_os("FW_SHELL_BUNDLE").map(PathBuf::from);
    }
    Ok(Some(options))
}

fn main() -> glib::ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("fw-shell-host: {error}");
            glib::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<glib::ExitCode, Box<dyn Error>> {
    let Some(options) = options()? else {
        return Ok(glib::ExitCode::SUCCESS);
    };
    if let Some(path) = std::env::var_os("FW_SHELL_PID_FILE") {
        let _ = fs::write(PathBuf::from(path), process::id().to_string());
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init()
        .ok();

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let content = if options.bundle.is_some() {
            ShellContent::Bundle
        } else {
            options.content.clone()
        };
        build_window(
            app,
            options.metrics_file.clone(),
            content,
            options.bundle.clone(),
        );
    });
    Ok(app.run_with_args(&["fw-shell-host"]))
}

fn build_window(
    app: &Application,
    metrics_file: Option<PathBuf>,
    content: ShellContent,
    bundle: Option<PathBuf>,
) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("fast-wayland shell")
        .decorated(false)
        .default_width(1280)
        .default_height(800)
        .build();

    let provider = CssProvider::new();
    provider.load_from_data(
        "window, window.background, webview { background-color: transparent; background-image: none; box-shadow: none; }",
    );
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let ipc =
        std::env::var_os("FW_COMPOSITOR_IPC_SOCKET").and_then(|path| {
            match Seqpacket::connect(PathBuf::from(path)) {
                Ok(stream) => {
                    tracing::info!("shell conectado ao IPC de geometria");
                    Some(Arc::new(stream))
                }
                Err(error) => {
                    tracing::error!(%error, "falha ao conectar ao IPC de geometria");
                    None
                }
            }
        });
    // Leitura dos snapshots do compositor no próprio main loop do GLib:
    // o socket é não bloqueante, então uma checagem periódica basta.
    let snapshot_stream = ipc.clone();
    let content_manager = UserContentManager::new();
    if !content_manager.register_script_message_handler("fwIpc", None) {
        tracing::error!("não foi possível registrar o canal JS do shell");
    }
    let ipc = Rc::new(ipc);
    let message_ipc = Rc::clone(&ipc);
    let message_content = content.clone();
    content_manager.connect_script_message_received(Some("fwIpc"), move |_, value| {
        let Some(json) = value.to_json(0) else {
            tracing::warn!("mensagem JS sem representação JSON");
            return;
        };
        let command = match serde_json::from_str::<ShellCommand>(&json) {
            Ok(command) => command,
            Err(error) => {
                tracing::warn!(%error, "mensagem JS inválida");
                return;
            }
        };
        if let ShellCommand::SetGeometry { serial, rect, .. } = &command {
            message_content.update_drag_rect(*rect);
            tracing::debug!(serial, ?rect, "DOM da moldura atualizado");
        }
        let packet = match fw_ipc::encode_command(&command) {
            Ok(packet) => packet,
            Err(error) => {
                tracing::warn!(%error, "falha ao serializar comando do shell");
                return;
            }
        };
        if let Some(ipc) = message_ipc.as_ref() {
            if let Err(error) = ipc.send(&packet) {
                tracing::warn!(%error, "falha ao enviar comando de geometria");
            }
        } else {
            tracing::warn!("comando de geometria sem IPC disponível");
        }
    });

    // Ponte JS de produção: window.fw.command(...) envia ShellMessage::Command.
    if !content_manager.register_script_message_handler("fw", None) {
        tracing::error!("não foi possível registrar a ponte fw");
    }
    let fw_ipc = Rc::clone(&ipc);
    content_manager.connect_script_message_received(Some("fw"), move |_, value| {
        let Some(bytes) = value.to_string_as_bytes() else {
            tracing::warn!("ponte fw: mensagem sem texto");
            return;
        };
        let text = String::from_utf8_lossy(&bytes);
        let message = match fw_ipc::messages::decode(text.as_bytes()) {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!(%error, "ponte fw: mensagem inválida");
                return;
            }
        };
        if !matches!(
            message,
            fw_ipc::messages::ShellMessage::Command { .. }
                | fw_ipc::messages::ShellMessage::Holes(_)
        ) {
            tracing::warn!("ponte fw: apenas comandos e buracos são aceitos do JS");
            return;
        }
        let packet = match fw_ipc::messages::encode(&message) {
            Ok(packet) => packet,
            Err(error) => {
                tracing::warn!(%error, "ponte fw: falha ao serializar");
                return;
            }
        };
        if let Some(ipc) = fw_ipc.as_ref() {
            if let Err(error) = ipc.send(&packet) {
                tracing::warn!(%error, "ponte fw: falha ao enviar comando");
            }
        } else {
            tracing::warn!("ponte fw: IPC indisponível");
        }
    });

    let web_view = WebView::builder()
        .user_content_manager(&content_manager)
        .build();
    let bridge_view = web_view.clone();
    let repaint_view = web_view.clone();
    if let Some(stream) = snapshot_stream {
        glib::timeout_add_local(Duration::from_millis(50), move || {
            match stream.recv() {
                Ok(Some(packet)) => {
                    let json = String::from_utf8_lossy(&packet).into_owned();
                    let script =
                        format!("if (window.fw && window.fw.receive) window.fw.receive({json});");
                    let view_to_repaint = repaint_view.clone();
                    bridge_view.evaluate_javascript(
                        &script,
                        None,
                        None,
                        gio::Cancellable::NONE,
                        move |result| {
                            if let Err(error) = result {
                                tracing::warn!(%error, "falha ao entregar snapshot ao JS");
                            }
                            // O clip-path do <Desktop> muda com a geometria do
                            // snapshot. Sem pedir um draw, o WebKitGTK pode
                            // manter o buffer antigo (o compositor mostra o
                            // recorte defasado até algum outro evento pintar).
                            view_to_repaint.queue_draw();
                        },
                    );
                }
                Ok(None) => tracing::info!("IPC de snapshot encerrado pelo compositor"),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => tracing::warn!(%error, "falha ao ler snapshot do compositor"),
            }
            glib::ControlFlow::Continue
        });
    }
    web_view.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
    web_view.set_hexpand(true);
    web_view.set_vexpand(true);
    if let Some(directory) = bundle {
        if let Some(context) = web_view.context() {
            if let Some(security) = context.security_manager() {
                security.register_uri_scheme_as_secure("fw");
                security.register_uri_scheme_as_local("fw");
            }
            context.register_uri_scheme("fw", move |request| {
                // fw://shell/<caminho> → <bundle>/<caminho>; barras e `..`
                // são rejeitadas para não sair do diretório do bundle.
                let raw = request.path().unwrap_or_default();
                let relative = raw.trim_start_matches('/');
                if relative.is_empty() || relative.split('/').any(|part| part == "..") {
                    request.finish_error(&mut glib::Error::new(
                        gio::IOErrorEnum::NotFound,
                        "arquivo não encontrado no bundle fw://",
                    ));
                    return;
                }
                let path = directory.join(relative);
                let file = gio::File::for_path(&path);
                match file.read(gio::Cancellable::NONE) {
                    Ok(stream) => request.finish(&stream, -1, Some("text/html")),
                    Err(error) => request.finish_error(&mut glib::Error::new(
                        gio::IOErrorEnum::NotFound,
                        &format!("fw://{relative}: {error}"),
                    )),
                }
            });
        }
        web_view.load_uri("fw://shell/index.html");
        tracing::info!(uri = "fw://shell/index.html", "bundle local carregado");
    } else {
        web_view.load_html(content.html(), Some("about:blank"));
    }
    window.set_child(Some(&web_view));

    let map_content = content.clone();
    window.connect_map(move |window| watch_input_region(window, map_content.clone()));
    let fullscreen_content = content.clone();
    window.connect_fullscreened_notify(move |window| {
        update_input_region(window, &fullscreen_content);
    });
    web_view.connect_title_notify(move |view| {
        let Some(title) = view.title() else {
            return;
        };
        tracing::info!(%title, "título da página do shell");
        let Some(rest) = title.strip_prefix("fw-metrics ") else {
            return;
        };
        let mut fps = None;
        let mut frames = None;
        for field in rest.split_whitespace() {
            if let Some(value) = field.strip_prefix("fps=") {
                fps = value.parse::<f64>().ok();
            } else if let Some(value) = field.strip_prefix("frames=") {
                frames = value.parse::<u64>().ok();
            }
        }
        let (Some(fps), Some(frames)) = (fps, frames) else {
            tracing::warn!(%title, "título de métricas inválido");
            return;
        };
        let ui_rss_kb = resident_memory_kb(process::id()).unwrap_or(0);
        let rss_kb = process_tree_rss_kb().unwrap_or(ui_rss_kb);
        tracing::info!(fps, frames, rss_kb, ui_rss_kb, "métricas do shell");
        if let Some(path) = &metrics_file {
            if let Err(error) = write_metrics(path, fps, frames, rss_kb, ui_rss_kb) {
                tracing::warn!(%error, "não foi possível gravar métricas");
            }
        }
    });

    tracing::info!(pid = process::id(), "iniciando shell transparente");
    window.fullscreen();
    window.present();
}

fn watch_input_region(window: &ApplicationWindow, content: ShellContent) {
    update_input_region(window, &content);
    let Some(surface) = window.surface() else {
        return;
    };
    let weak_window = window.downgrade();
    let height_content = content.clone();
    surface.connect_height_notify(move |_| {
        if let Some(window) = weak_window.upgrade() {
            update_input_region(&window, &height_content);
        }
    });
    let weak_window = window.downgrade();
    surface.connect_width_notify(move |_| {
        if let Some(window) = weak_window.upgrade() {
            update_input_region(&window, &content);
        }
    });
}

fn update_input_region(window: &ApplicationWindow, content: &ShellContent) {
    let Some(surface) = window.surface() else {
        tracing::warn!("janela mapeada sem GdkSurface");
        return;
    };
    let width = surface.width().max(0);
    let height = surface.height().max(0);
    let rectangles = content.input_regions(width, height);
    surface.set_input_region(&Region::create_rectangles(&rectangles));
    tracing::debug!(width, height, "região de input do shell atualizada");
}

fn resident_memory_kb(pid: u32) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

fn process_tree_rss_kb() -> Option<u64> {
    let mut pending = vec![process::id()];
    let mut total = 0;
    while let Some(pid) = pending.pop() {
        total += resident_memory_kb(pid).unwrap_or(0);
        let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).ok()?;
        pending.extend(
            children
                .split_whitespace()
                .filter_map(|pid| pid.parse::<u32>().ok()),
        );
    }
    Some(total)
}

fn write_metrics(
    path: &Path,
    fps: f64,
    frames: u64,
    rss_kb: u64,
    ui_rss_kb: u64,
) -> std::io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(
        &temporary,
        format!(
            "pid={}\nfps={fps:.2}\nframes={frames}\nrss_kb={rss_kb}\nui_rss_kb={ui_rss_kb}\n",
            process::id()
        ),
    )?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_receives_input_on_the_whole_surface() {
        let regions = ShellContent::Bundle.input_regions(1280, 800);
        assert_eq!(regions, vec![RectangleInt::new(0, 0, 1280, 800)]);
    }
}
