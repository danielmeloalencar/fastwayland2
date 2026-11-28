mod scene;

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process,
};

use webkit6::{
    gdk::{
        self,
        cairo::{RectangleInt, Region},
    },
    gio::ApplicationFlags,
    glib,
    gtk::{self, Application, ApplicationWindow, CssProvider},
    prelude::*,
    WebView,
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

struct Options {
    metrics_file: Option<PathBuf>,
    scene: bool,
}

fn usage() {
    println!(
        "fw-shell-host (spikes M0-05/M0-06)\n\nUso:\n  fw-shell-host [--metrics-file <caminho>] [--scene]\n\nAbre uma WebView WebKitGTK 6.0 transparente, fullscreen e com regiões de input explícitas. --scene monta três molduras recortadas e um overlay."
    );
}

fn options() -> Result<Option<Options>, String> {
    let mut args = std::env::args().skip(1);
    let mut options = Options {
        metrics_file: None,
        scene: false,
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
            "--scene" => options.scene = true,
            _ => return Err(format!("argumento desconhecido: {arg}")),
        }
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
        build_window(app, options.metrics_file.clone(), options.scene);
    });
    Ok(app.run_with_args(&["fw-shell-host"]))
}

fn build_window(app: &Application, metrics_file: Option<PathBuf>, scene: bool) {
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

    let web_view = WebView::new();
    web_view.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
    web_view.set_hexpand(true);
    web_view.set_vexpand(true);
    web_view.load_html(
        if scene { scene::HTML } else { SHELL_HTML },
        Some("about:blank"),
    );
    window.set_child(Some(&web_view));

    window.connect_map(move |window| watch_input_region(window, scene));
    window.connect_fullscreened_notify(move |window| update_input_region(window, scene));
    web_view.connect_title_notify(move |view| {
        let Some(title) = view.title() else {
            return;
        };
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

fn watch_input_region(window: &ApplicationWindow, scene: bool) {
    update_input_region(window, scene);
    let Some(surface) = window.surface() else {
        return;
    };
    let weak_window = window.downgrade();
    surface.connect_height_notify(move |_| {
        if let Some(window) = weak_window.upgrade() {
            update_input_region(&window, scene);
        }
    });
    let weak_window = window.downgrade();
    surface.connect_width_notify(move |_| {
        if let Some(window) = weak_window.upgrade() {
            update_input_region(&window, scene);
        }
    });
}

fn update_input_region(window: &ApplicationWindow, scene_mode: bool) {
    let Some(surface) = window.surface() else {
        tracing::warn!("janela mapeada sem GdkSurface");
        return;
    };
    let width = surface.width().max(0);
    let height = surface.height().max(0);
    let rectangles = if scene_mode {
        scene::input_regions()
    } else {
        vec![
            RectangleInt::new(40, 40, 260, 96),
            RectangleInt::new(24, (height - 96).max(0), (width - 48).max(0), 72),
        ]
    };
    surface.set_input_region(&Region::create_rectangles(&rectangles));
    tracing::info!(
        width,
        height,
        scene_mode,
        "região de input do shell atualizada"
    );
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
