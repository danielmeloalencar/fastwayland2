mod drag;
mod scene;

use std::{
    cell::{Cell, RefCell},
    error::Error,
    fs,
    path::{Path, PathBuf},
    process,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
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
    /// Nome do output (connector) deste host, definido pelo supervisor.
    /// `None` preserva o comportamento de host único (fullscreen padrão).
    output: Option<String>,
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
        output: std::env::var_os("FW_SHELL_OUTPUT")
            .map(|value| value.to_string_lossy().into_owned()),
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
            options.output.clone(),
        );
    });
    Ok(app.run_with_args(&["fw-shell-host"]))
}

/// Monitor cujo connector casa com o output deste host. Sem correspondência
/// (por exemplo no aninhado, onde o connector é do compositor hospedeiro),
/// o caller cai no fullscreen padrão.
fn monitor_for_connector(connector: &str) -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    let monitors = display.monitors();
    for index in 0..monitors.n_items() {
        let Some(item) = monitors.item(index) else {
            continue;
        };
        let Ok(monitor) = item.downcast::<gdk::Monitor>() else {
            continue;
        };
        if monitor.connector().as_deref() == Some(connector) {
            return Some(monitor);
        }
    }
    None
}

fn build_window(
    app: &Application,
    metrics_file: Option<PathBuf>,
    content: ShellContent,
    bundle: Option<PathBuf>,
    output: Option<String>,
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
    if let Some(output) = &output {
        // A página do SDK renderiza apenas o output deste host (`Outputs`):
        // um documento por output, como manda a ARCHITECTURE §2.
        let script = webkit6::UserScript::new(
            &format!("window.__fwOutputId = {};", serde_json::json!(output)),
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        content_manager.add_script(&script);
    }
    if std::env::var_os("FW_SHELL_DEBUG_DOM").is_some() {
        // Diagnóstico opcional: o título é observado por `connect_title_notify`
        // e prova que o evento chegou ao DOM (inclusive o alvo/classe), sem
        // tocar no bundle nem no código do exemplo.
        let script = webkit6::UserScript::new(
            r#"
            ['pointerdown','pointerup','click'].forEach(function (type) {
              document.addEventListener(type, function (event) {
                var el = event.target;
                document.title = 'fw-dom ' + type + ' ' + (el && el.tagName) + ' ' +
                  String((el && el.className) || '') + ' ' +
                  Math.round(event.clientX) + ',' + Math.round(event.clientY);
              }, true);
            });
            "#,
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        content_manager.add_script(&script);
    }
    if std::env::var_os("FW_SHELL_DEBUG_PREVIEW_BG").is_some() {
        // Diagnóstico visual: injeta uma cor opaca no cartão do preview sem
        // alterar o bundle nem o exemplo.
        let script = webkit6::UserScript::new(
            r#"
            function paintPreviewBg() {
              document.querySelectorAll('.peek-preview').forEach(function (el) {
                el.style.background = 'orange';
              });
            }
            setInterval(paintPreviewBg, 100);
            "#,
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        content_manager.add_script(&script);
    }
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
                | fw_ipc::messages::ShellMessage::Regions(_)
        ) {
            tracing::warn!("ponte fw: apenas comandos e regiões são aceitos do JS");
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
    // Instrumentação leve do caminho do ponteiro: em `RUST_LOG=debug` prova se
    // o GDK/WebKit recebeu o evento antes de culparmos o DOM ou o compositor.
    let motion = gtk::EventControllerMotion::new();
    motion.connect_enter(|_, x, y| tracing::debug!(x, y, "ponteiro entrou no webview"));
    let last_motion = Rc::new(Cell::new(
        Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now),
    ));
    let motion_log = Rc::clone(&last_motion);
    motion.connect_motion(move |_, x, y| {
        if motion_log.get().elapsed() >= Duration::from_millis(250) {
            motion_log.set(Instant::now());
            tracing::debug!(x, y, "ponteiro moveu no webview");
        }
    });
    web_view.add_controller(motion);
    let click = gtk::GestureClick::new();
    click.connect_pressed(|_, button, x, y| {
        tracing::debug!(button, x, y, "botão pressionado no webview");
    });
    click.connect_released(|_, button, x, y| {
        tracing::debug!(button, x, y, "botão solto no webview");
    });
    web_view.add_controller(click);
    // Eventos GDK brutos: o GestureClick cancela no leave do grab e não
    // loga a soltura; este controlador prova se o botão chegou ao GDK.
    let legacy = gtk::EventControllerLegacy::new();
    legacy.connect_event(|_, event| {
        let kind = event.event_type();
        if matches!(
            kind,
            gdk::EventType::ButtonPress | gdk::EventType::ButtonRelease
        ) {
            let (x, y) = event.position().unwrap_or((0.0, 0.0));
            tracing::debug!(?kind, x, y, "evento GDK bruto no webview");
        }
        glib::Propagation::Proceed
    });
    web_view.add_controller(legacy);
    let bridge_view = web_view.clone();
    if let Some(stream) = snapshot_stream {
        let last_snapshot_log = Rc::new(RefCell::new(
            Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(Instant::now),
        ));
        glib::timeout_add_local(Duration::from_millis(50), move || {
            // Um único recv por tick não acompanha o fluxo de eventos de um
            // grab: o socket enche e o compositor passa a descartar snapshots
            // com EAGAIN. Drena todos os pacotes disponíveis, preservando a
            // ordem, com um limite para não tomar o main loop inteiro.
            for _ in 0..256 {
                match stream.recv() {
                    Ok(Some(packet)) => {
                        let log_snapshot = {
                            let mut last = last_snapshot_log.borrow_mut();
                            if last.elapsed() >= Duration::from_secs(1) {
                                *last = Instant::now();
                                true
                            } else {
                                false
                            }
                        };
                        if log_snapshot {
                            match fw_ipc::messages::decode(&packet) {
                                Ok(fw_ipc::messages::ShellMessage::Snapshot(snapshot)) => {
                                    let summary: Vec<_> = snapshot
                                        .windows
                                        .iter()
                                        .map(|window| {
                                            (
                                                window.app_id.as_str(),
                                                window.decorations,
                                                window.geometry,
                                            )
                                        })
                                        .collect();
                                    tracing::debug!(
                                        windows = ?summary,
                                        "snapshot entregue ao JS"
                                    );
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    tracing::warn!(%error, "pacote IPC inválido do compositor")
                                }
                            }
                        }
                        let json = String::from_utf8_lossy(&packet).into_owned();
                        let script = format!(
                            "if (window.fw && window.fw.receive) window.fw.receive({json});"
                        );
                        bridge_view.evaluate_javascript(
                            &script,
                            None,
                            None,
                            gio::Cancellable::NONE,
                            |result| {
                                if let Err(error) = result {
                                    tracing::warn!(%error, "falha ao entregar snapshot ao JS");
                                }
                            },
                        );
                    }
                    Ok(None) => {
                        tracing::info!("IPC de snapshot encerrado pelo compositor");
                        break;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) => {
                        tracing::warn!(%error, "falha ao ler snapshot do compositor");
                        break;
                    }
                }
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
        update_input_region_from_window(window, &fullscreen_content);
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

    tracing::info!(
        pid = process::id(),
        output = output.as_deref(),
        "iniciando shell transparente"
    );
    match output.as_deref().and_then(monitor_for_connector) {
        Some(monitor) => window.fullscreen_on_monitor(&monitor),
        None => window.fullscreen(),
    }
    window.present();
}

fn watch_input_region(window: &ApplicationWindow, content: ShellContent) {
    // Em GTK4 a GdkSurface ainda não existe no sinal `map` (observado no
    // ensaio: "janela mapeada sem GdkSurface"). Sem a região definida, o
    // compositor entrega o ponteiro à surface, mas o WebKit não recebe clique
    // nem hover. Tentamos até a surface aparecer e só então ligamos os
    // observadores de tamanho.
    let weak_window = window.downgrade();
    let content = Rc::new(content);
    let mut attempts = 0;
    glib::timeout_add_local(Duration::from_millis(20), move || {
        let Some(window) = weak_window.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let Some(surface) = window.surface() else {
            attempts += 1;
            if attempts == 1 || attempts % 25 == 0 {
                tracing::debug!(attempts, "aguardando GdkSurface para a região de input");
            }
            if attempts >= 200 {
                tracing::warn!(
                    "GdkSurface não apareceu; região de input do shell não foi definida"
                );
                return glib::ControlFlow::Break;
            }
            return glib::ControlFlow::Continue;
        };
        update_input_region(&surface, &content);
        let weak_window = window.downgrade();
        let height_content = Rc::clone(&content);
        surface.connect_height_notify(move |_| {
            if let Some(window) = weak_window.upgrade() {
                update_input_region_from_window(&window, &height_content);
            }
        });
        let weak_window = window.downgrade();
        let width_content = Rc::clone(&content);
        surface.connect_width_notify(move |_| {
            if let Some(window) = weak_window.upgrade() {
                update_input_region_from_window(&window, &width_content);
            }
        });
        glib::ControlFlow::Break
    });
}

fn update_input_region_from_window(window: &ApplicationWindow, content: &ShellContent) {
    if let Some(surface) = window.surface() {
        update_input_region(&surface, content);
    }
}

fn update_input_region(surface: &gdk::Surface, content: &ShellContent) {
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
