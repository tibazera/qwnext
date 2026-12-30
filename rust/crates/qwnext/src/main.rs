//! Version reporting and deterministic headless demo playback during migration.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("qwnext {}", qwcore::VERSION);
        return ExitCode::SUCCESS;
    }
    if args.len() == 2 && args[0] == "--demo" {
        let result = (|| -> Result<(), qwcore::demo::DemoError> {
            let mut demo = qwcore::demo::player::DemoPlayer::open(&args[1])?;
            let length = demo.length()?;
            while !demo.finished() {
                demo.advance(0.1)?;
            }
            println!(
                "demo: length={length:.3}s serverdata={} marks={} finished=true",
                demo.serverdata_count(),
                demo.marks()
            );
            Ok(())
        })();
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("demo: {error}");
                ExitCode::FAILURE
            }
        };
    }
    eprintln!(
        "usage: qwnext --version | --demo PATH\nThe client in Rust is not playable yet: see docs/plano-rust.md"
    );
    ExitCode::from(2)
}
