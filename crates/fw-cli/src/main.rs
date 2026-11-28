mod doctor;

use std::env;
use std::process::ExitCode;

fn usage() {
    println!("fast-wayland CLI\n\nUso:\n  fw doctor [--markdown]\n  fw --help");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("doctor") => match doctor::run(&args[1..]) {
            Ok(code) => ExitCode::from(code),
            Err(message) => {
                eprintln!("fw doctor: {message}");
                ExitCode::from(2)
            }
        },
        Some("--help" | "-h") | None => {
            usage();
            ExitCode::SUCCESS
        }
        Some(command) => {
            eprintln!("fw: comando desconhecido: {command}");
            usage();
            ExitCode::from(2)
        }
    }
}
