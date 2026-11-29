mod stats;

use std::{
    collections::HashMap,
    error::Error,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

const HTML: &str = r#"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>
  html, body { margin: 0; width: 100%; height: 100%; overflow: hidden; background: #101828; }
  #dot { position: fixed; width: 24px; height: 24px; border-radius: 50%; background: #4cc2ff; }
  #label { color: white; font: 18px system-ui, sans-serif; padding: 24px; }
</style>
</head>
<body>
<div id="label">fast-wayland · spike WPE</div><div id="dot"></div>
<script>
  const dot = document.getElementById('dot');
  function frame(now) {
    dot.style.transform = `translate(${Math.round((now / 8) % 1200)}px, ${Math.round(Math.sin(now / 400) * 120 + 200)}px)`;
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
</script>
</body>
</html>"#;

struct Options {
    seconds: u32,
    width: u32,
    height: u32,
    frames: PathBuf,
    rss: PathBuf,
    result: PathBuf,
}

fn usage() {
    println!(
        "fw-wpe-spike (M0-10)\n\nUso:\n  fw-wpe-spike --seconds N --width W --height H --frames <arquivo> --rss <arquivo> --result <arquivo>\n\nRoda WPE WebKit em processo com backend FDO SHM e mede quadros/RSS."
    );
}

fn options() -> Result<Option<Options>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        usage();
        return Ok(None);
    }
    let mut options = Options {
        seconds: 60,
        width: 1280,
        height: 800,
        frames: PathBuf::new(),
        rss: PathBuf::new(),
        result: PathBuf::new(),
    };
    let mut index = 0;
    while index < args.len() {
        let value = || -> Result<String, String> {
            args.get(index + 1)
                .cloned()
                .ok_or_else(|| format!("{} exige um valor", args[index]))
        };
        match args[index].as_str() {
            "--seconds" => {
                options.seconds = value()?
                    .parse()
                    .map_err(|_| "seconds inválido".to_owned())?
            }
            "--width" => {
                options.width = value()?.parse().map_err(|_| "width inválido".to_owned())?
            }
            "--height" => {
                options.height = value()?.parse().map_err(|_| "height inválido".to_owned())?
            }
            "--frames" => options.frames = PathBuf::from(value()?),
            "--rss" => options.rss = PathBuf::from(value()?),
            "--result" => options.result = PathBuf::from(value()?),
            other => return Err(format!("argumento desconhecido: {other}")),
        }
        index += 2;
    }
    if options.frames.as_os_str().is_empty()
        || options.rss.as_os_str().is_empty()
        || options.result.as_os_str().is_empty()
    {
        return Err("--frames, --rss e --result são obrigatórios".into());
    }
    Ok(Some(options))
}

/// RSS do processo mais todos os filhos (WebProcess/NetworkProcess), para
/// comparação justa com a árvore do `fw-shell-host` na hipótese B.
fn rss_tree_kb() -> u64 {
    let root = std::process::id();
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
                continue;
            };
            if let Some(parent) = stats::parse_stat_ppid(&stat) {
                children.entry(parent).or_default().push(name);
            }
        }
    }
    let mut stack = vec![root];
    let mut total = 0;
    while let Some(pid) = stack.pop() {
        if let Ok(status) = fs::read_to_string(format!("/proc/{pid}/status")) {
            total += stats::parse_vmrss(&status).unwrap_or(0);
        }
        if let Some(descendants) = children.get(&pid) {
            stack.extend(descendants.iter().copied());
        }
    }
    total
}

fn sample_rss(path: &PathBuf, stop: Arc<AtomicBool>) -> Vec<u64> {
    let mut samples = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        samples.push(rss_tree_kb());
        thread::sleep(Duration::from_secs(1));
    }
    samples.push(rss_tree_kb());
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let content = samples
        .iter()
        .map(|rss| rss.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    if let Err(error) = fs::write(path, format!("{content}\n")) {
        eprintln!("fw-wpe-spike: não foi possível gravar RSS: {error}");
    }
    samples
}

fn run() -> Result<(), Box<dyn Error>> {
    let Some(options) = options().inspect_err(|_| usage())? else {
        return Ok(());
    };
    let stop = Arc::new(AtomicBool::new(false));
    let sampler_stop = Arc::clone(&stop);
    let rss_path = options.rss.clone();
    let sampler = thread::spawn(move || sample_rss(&rss_path, sampler_stop));

    let result = fw_wpe_sys::run(
        HTML,
        options.width,
        options.height,
        options.seconds,
        &options.frames,
    );
    stop.store(true, Ordering::Relaxed);
    let rss_samples = sampler.join().unwrap_or_default();

    let frames: Vec<u64> = fs::read_to_string(&options.frames)?
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    let summary = stats::summarize(&frames, &rss_samples);
    let content = format!(
        "variant=A\n\
         duration_s={}\n\
         frames={}\n\
         fps={}\n\
         p50_ms={}\n\
         p95_ms={}\n\
         rss_min_kb={}\n\
         rss_max_kb={}\n\
         rss_avg_kb={}\n\
         rss_delta_kb={}\n\
         rss_samples={}\n",
        options.seconds,
        summary.frames,
        summary.fps,
        summary.p50_ms,
        summary.p95_ms,
        summary.rss_min_kb,
        summary.rss_max_kb,
        summary.rss_avg_kb,
        summary.rss_delta_kb,
        rss_samples.len(),
    );
    if let Some(parent) = options.result.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&options.result, &content)?;
    println!("{content}");
    result.map(|_| ()).map_err(Into::into)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("fw-wpe-spike: {error}");
        std::process::exit(1);
    }
}
