//! The program. For now it only says its version: the migration stages fill it in.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("qwnext {}", qwcore::VERSION);
        return ExitCode::SUCCESS;
    }
    eprintln!(
        "usage: qwnext --version\nThe client in Rust is not playable yet: see docs/plano-rust.md"
    );
    ExitCode::from(2)
}
