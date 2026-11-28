use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const REQUIRED_PACKAGES: &[&str] = &[
    "build-essential",
    "pkg-config",
    "rustc",
    "cargo",
    "libwayland-dev",
    "wayland-protocols",
    "libinput-dev",
    "libseat-dev",
    "libudev-dev",
    "libgbm-dev",
    "libdrm-dev",
    "libegl-dev",
    "libgles-dev",
    "libxkbcommon-dev",
    "libgtk-4-dev",
    "libwebkitgtk-6.0-dev",
    "libwpe-1.0-dev",
    "libwpewebkit-2.0-dev",
    "mesa-vulkan-drivers",
    "xwayland",
];

const OPTIONAL_PACKAGES: &[&str] = &[
    "wayland-utils",
    "vulkan-tools",
    "mesa-utils",
    "wpewebkit-driver",
    "gnome-text-editor",
    "kate",
    "mousepad",
    "firefox-esr",
    "chromium",
];

const REQUIRED_PKG_CONFIG: &[&str] = &[
    "wayland-client",
    "wayland-server",
    "wayland-egl",
    "wayland-cursor",
    "xkbcommon",
    "libinput",
    "libseat",
    "libudev",
    "gbm",
    "libdrm",
    "egl",
    "glesv2",
    "gtk4",
    "webkitgtk-6.0",
    "wpe-1.0",
    "wpe-webkit-2.0",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Level {
    Ok,
    Warning,
    Failure,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warning => "AVISO",
            Self::Failure => "FALHA",
        }
    }
}

#[derive(Debug)]
struct Check {
    section: &'static str,
    name: String,
    level: Level,
    details: String,
}

impl Check {
    fn new(
        section: &'static str,
        name: impl Into<String>,
        level: Level,
        details: impl Into<String>,
    ) -> Self {
        Self {
            section,
            name: name.into(),
            level,
            details: details.into(),
        }
    }
}

#[derive(Default)]
struct Report {
    checks: Vec<Check>,
    hardware: Vec<(String, String)>,
    apt_policy: String,
    protocols: Vec<String>,
}

impl Report {
    fn failures(&self) -> usize {
        self.checks
            .iter()
            .filter(|check| check.level == Level::Failure)
            .count()
    }

    fn warnings(&self) -> usize {
        self.checks
            .iter()
            .filter(|check| check.level == Level::Warning)
            .count()
    }
}

pub fn run(args: &[String]) -> Result<u8, String> {
    let markdown = match args {
        [] => false,
        [option] if option == "--markdown" => true,
        [option] if option == "--help" || option == "-h" => {
            println!("Uso: fw doctor [--markdown]\n\nSem argumentos, mostra o diagnóstico legível. --markdown gera o inventário ADR-000.");
            return Ok(0);
        }
        _ => return Err("argumento inválido; use `fw doctor [--markdown]`".to_string()),
    };

    let report = collect_report();
    if markdown {
        print!("{}", render_markdown(&report));
    } else {
        print!("{}", render_human(&report));
    }
    Ok(if report.failures() == 0 { 0 } else { 1 })
}

fn collect_report() -> Report {
    let mut report = Report::default();
    check_os(&mut report);
    check_tool(&mut report, "rustc", "1.85.1");
    check_tool(&mut report, "cargo", "1.85.1");
    check_tool(&mut report, "node", "20.19.0");
    check_tool(&mut report, "pnpm", "12.0.0");
    check_tool(&mut report, "python3", "3.11.0");

    for package in REQUIRED_PACKAGES {
        check_package(&mut report, package, true);
    }
    for package in OPTIONAL_PACKAGES {
        check_package(&mut report, package, false);
    }
    for module in REQUIRED_PKG_CONFIG {
        check_pkg_config(&mut report, module);
    }

    check_protocols(&mut report);
    check_smithay(&mut report);
    collect_hardware(&mut report);

    let policy_args: Vec<&str> = std::iter::once("policy")
        .chain(REQUIRED_PACKAGES.iter().copied())
        .chain(OPTIONAL_PACKAGES.iter().copied())
        .collect();
    report.apt_policy = command_output("apt-cache", &policy_args)
        .unwrap_or_else(|error| format!("apt-cache indisponível: {error}\n"));
    report
}

fn check_os(report: &mut Report) {
    let contents = match fs::read_to_string("/etc/os-release") {
        Ok(contents) => contents,
        Err(error) => {
            report.checks.push(Check::new(
                "Sistema",
                "Debian trixie",
                Level::Failure,
                format!("não foi possível ler /etc/os-release: {error}"),
            ));
            return;
        }
    };
    let id = os_release_value(&contents, "ID").unwrap_or_default();
    let version = os_release_value(&contents, "VERSION_ID").unwrap_or_default();
    let pretty = os_release_value(&contents, "PRETTY_NAME")
        .unwrap_or_else(|| "sistema desconhecido".to_string());
    let supported = id == "debian" && version == "13";
    report.checks.push(Check::new(
        "Sistema",
        "Debian trixie",
        if supported { Level::Ok } else { Level::Failure },
        pretty,
    ));
}

fn os_release_value(contents: &str, key: &str) -> Option<String> {
    contents.lines().find_map(|line| {
        let (candidate, value) = line.split_once('=')?;
        if candidate != key {
            return None;
        }
        Some(value.trim_matches('"').to_string())
    })
}

fn check_tool(report: &mut Report, tool: &'static str, minimum: &'static str) {
    match command_output(tool, &["--version"]) {
        Ok(output) => {
            let version = output
                .split_whitespace()
                .find(|token| token.chars().any(|character| character.is_ascii_digit()))
                .unwrap_or_default();
            let numeric = version.trim_start_matches('v');
            let supported = version_at_least(numeric, minimum);
            report.checks.push(Check::new(
                "Ferramentas",
                tool,
                if supported { Level::Ok } else { Level::Failure },
                format!(
                    "{} (mínimo {minimum})",
                    output.lines().next().unwrap_or("versão desconhecida")
                ),
            ));
        }
        Err(error) => report
            .checks
            .push(Check::new("Ferramentas", tool, Level::Failure, error)),
    }
}

fn version_at_least(actual: &str, minimum: &str) -> bool {
    let mut actual = numeric_version(actual);
    let mut minimum = numeric_version(minimum);
    if actual.is_empty() || minimum.is_empty() {
        return false;
    }
    let width = actual.len().max(minimum.len());
    actual.resize(width, 0);
    minimum.resize(width, 0);
    actual >= minimum
}

fn numeric_version(version: &str) -> Vec<u64> {
    version
        .split(['.', '-', '+'])
        .take_while(|part| !part.is_empty())
        .map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

fn check_package(report: &mut Report, package: &'static str, required: bool) {
    let format = "${db:Status-Abbrev} ${Version}";
    match Command::new("dpkg-query")
        .args(["-W", "-f", format, package])
        .output()
    {
        Ok(output) if output.status.success() => {
            let details = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let installed = details.starts_with("ii ");
            let level = if installed {
                Level::Ok
            } else if required {
                Level::Failure
            } else {
                Level::Warning
            };
            report
                .checks
                .push(Check::new("Pacotes", package, level, details));
        }
        Ok(output) => {
            let details = String::from_utf8_lossy(&output.stderr);
            report.checks.push(Check::new(
                "Pacotes",
                package,
                if required {
                    Level::Failure
                } else {
                    Level::Warning
                },
                format!("não instalado ({})", details.trim()),
            ));
        }
        Err(error) => report.checks.push(Check::new(
            "Pacotes",
            package,
            if required {
                Level::Failure
            } else {
                Level::Warning
            },
            format!("dpkg-query indisponível: {error}"),
        )),
    }
}

fn check_pkg_config(report: &mut Report, module: &'static str) {
    match command_output("pkg-config", &["--modversion", module]) {
        Ok(version) => {
            report
                .checks
                .push(Check::new("pkg-config", module, Level::Ok, version.trim()))
        }
        Err(error) => report
            .checks
            .push(Check::new("pkg-config", module, Level::Failure, error)),
    }
}

fn check_protocols(report: &mut Report) {
    let root = Path::new("/usr/share/wayland-protocols");
    let mut xml_files = Vec::new();
    match collect_xml(root, root, &mut xml_files) {
        Ok(()) => {
            xml_files.sort();
            let count = xml_files.len();
            report.protocols = xml_files;
            report.checks.push(Check::new(
                "Wayland",
                "inventário de protocolos",
                if count > 0 { Level::Ok } else { Level::Failure },
                format!("{count} XMLs em {}", root.display()),
            ));
        }
        Err(error) => report.checks.push(Check::new(
            "Wayland",
            "inventário de protocolos",
            Level::Failure,
            error,
        )),
    }
}

fn collect_xml(root: &Path, directory: &Path, output: &mut Vec<String>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("não foi possível ler {}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("erro ao ler diretório: {error}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_xml(root, &path, output)?;
        } else if path.extension().is_some_and(|extension| extension == "xml") {
            let relative = path.strip_prefix(root).map_err(|error| error.to_string())?;
            output.push(relative.to_string_lossy().into_owned());
        }
    }
    Ok(())
}

fn check_smithay(report: &mut Report) {
    let lock = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let locked = fs::read_to_string(lock)
        .map(|contents| contents.lines().any(|line| line == "name = \"smithay\""))
        .unwrap_or(false);
    report.checks.push(Check::new(
        "Rust",
        "Smithay",
        Level::Warning,
        if locked {
            "presente no Cargo.lock; MSRV do grafo deve ser compilado"
        } else {
            "0.7.0 planejado (MSRV declarado 1.80.1); o grafo será fixado e compilado na M0-04"
        },
    ));
}

fn collect_hardware(report: &mut Report) {
    if let Ok(kernel) = command_output("uname", &["-srmo"]) {
        report
            .hardware
            .push(("Kernel".to_string(), kernel.trim().to_string()));
    }
    if let Ok(cpu) = command_output("lscpu", &[]) {
        for (key, label) in [
            ("Architecture:", "Arquitetura"),
            ("CPU(s):", "CPUs"),
            ("Model name:", "CPU"),
            ("Nome do modelo:", "CPU"),
        ] {
            if let Some(value) = cpu.lines().find_map(|line| {
                let (candidate, value) = line.split_once(':')?;
                (format!("{candidate}:") == key).then(|| value.trim().to_string())
            }) {
                report.hardware.push((label.to_string(), value));
            }
        }
    }
    if let Ok(memory) = command_output("free", &["-h"]) {
        if let Some(line) = memory.lines().nth(1) {
            report.hardware.push((
                "Memória".to_string(),
                line.split_whitespace().collect::<Vec<_>>().join(" "),
            ));
        }
    }
    if let Ok(pci) = command_output("lspci", &["-nn"]) {
        for line in pci.lines().filter(|line| {
            let lower = line.to_lowercase();
            lower.contains("vga")
                || lower.contains("3d controller")
                || lower.contains("display controller")
        }) {
            report.hardware.push(("GPU".to_string(), line.to_string()));
        }
    }
    match fs::read_dir("/dev/dri") {
        Ok(entries) => {
            let mut devices: Vec<String> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with("card") || name.starts_with("renderD"))
                .collect();
            devices.sort();
            report
                .hardware
                .push(("/dev/dri".to_string(), devices.join(" ")));
        }
        Err(error) => report
            .hardware
            .push(("/dev/dri".to_string(), format!("indisponível: {error}"))),
    }
    report.hardware.push((
        "Sessão atual".to_string(),
        format!(
            "XDG_SESSION_TYPE={} XDG_CURRENT_DESKTOP={} WAYLAND_DISPLAY={}",
            env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            env::var("WAYLAND_DISPLAY").unwrap_or_default(),
        ),
    ));
}

fn command_output(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("não foi possível executar {program}: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{program} falhou: {}", stderr.trim()));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("saída inválida de {program}: {error}"))
}

fn render_human(report: &Report) -> String {
    let mut output = String::from("fast-wayland doctor\n\n");
    let mut section = "";
    for check in &report.checks {
        if section != check.section {
            section = check.section;
            let _ = writeln!(output, "\n[{section}]");
        }
        let _ = writeln!(
            output,
            "{:<6} {:<30} {}",
            check.level.label(),
            check.name,
            check.details
        );
    }
    let _ = writeln!(
        output,
        "\nResumo: {} falha(s), {} aviso(s).",
        report.failures(),
        report.warnings()
    );
    output
}

fn render_markdown(report: &Report) -> String {
    let mut output = String::from(
        "# ADR-000 — Ambiente Debian trixie\n\n\
         - Status: aceito\n\
         - Data: 2026-11-28\n\
         - Tarefa: M0-03\n\
         - Fonte: inventário gerado por `fw doctor --markdown`\n\n\
         ## Decisão\n\
         O host de referência é Debian trixie. O shell usará WebKitGTK 6.0 em processo separado; WPE permanece alternativa para o spike M0-10. Nenhum pacote é instalado pelo diagnóstico. A toolchain só muda por ADR após compilar o grafo Smithay completo.\n\n\
         ## Resumo das verificações\n\n\
         | Resultado | Área | Item | Detalhes |\n\
         |---|---|---|---|\n",
    );
    for check in &report.checks {
        let _ = writeln!(
            output,
            "| {} | {} | {} | {} |",
            check.level.label(),
            check.section,
            check.name,
            check.details.replace('|', "\\|").replace('\n', " ")
        );
    }
    output.push_str("\n## Hardware e sessão\n\n| Item | Valor |\n|---|---|\n");
    for (name, value) in &report.hardware {
        let _ = writeln!(output, "| {name} | {} |", value.replace('|', "\\|"));
    }
    output.push_str("\n## `apt-cache policy`\n\n```text\n");
    output.push_str(&report.apt_policy);
    output.push_str("```\n\n## Inventário de `/usr/share/wayland-protocols`\n\n");
    let _ = writeln!(
        output,
        "{} XMLs encontrados:\n\n```text",
        report.protocols.len()
    );
    for protocol in &report.protocols {
        output.push_str(protocol);
        output.push('\n');
    }
    output.push_str("```\n");
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_parser_handles_quotes() {
        let contents = "ID=debian\nVERSION_ID=\"13\"\n";
        assert_eq!(os_release_value(contents, "ID").as_deref(), Some("debian"));
        assert_eq!(
            os_release_value(contents, "VERSION_ID").as_deref(),
            Some("13")
        );
    }

    #[test]
    fn versions_are_compared_numerically() {
        assert!(version_at_least("20.19.2", "20.19.0"));
        assert!(version_at_least("22.12.0", "20.19.0"));
        assert!(!version_at_least("20.9.0", "20.19.0"));
        assert!(!version_at_least("unknown", "20.19.0"));
    }

    #[test]
    fn report_counts_failures_and_warnings() {
        let mut report = Report::default();
        report.checks.push(Check::new("teste", "ok", Level::Ok, ""));
        report
            .checks
            .push(Check::new("teste", "aviso", Level::Warning, ""));
        report
            .checks
            .push(Check::new("teste", "falha", Level::Failure, ""));
        assert_eq!(report.failures(), 1);
        assert_eq!(report.warnings(), 1);
    }
}
