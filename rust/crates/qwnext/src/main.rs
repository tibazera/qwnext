//! Version reporting and deterministic headless demo playback during migration.

use std::{io, process::ExitCode};

/// Ends an update that was cut short, or goes back to the version before. True: the files are another version's now, so
/// this program stops and the player opens it again.
fn startup(rollback: bool) -> io::Result<bool> {
    let exe = std::env::current_exe()?;
    let root = exe
        .parent()
        .ok_or_else(|| io::Error::other("missing program directory"))?;
    if rollback && !qwweb::recovery_pending(root)? {
        qwweb::begin_rollback(root)?;
    }
    let pending = qwweb::recovery_pending(root)?;
    qwweb::recover(root)?;
    Ok(pending)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let rollback = args.len() == 1 && args[0] == "--rollback";
    match startup(rollback) {
        Ok(true) => return ExitCode::SUCCESS,
        Ok(false) => {}
        Err(error) => {
            eprintln!("update: {error}");
            return ExitCode::FAILURE;
        }
    }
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
        "usage: qwnext --version | --demo PATH | --rollback\nThe client in Rust is not playable yet: see docs/plano-rust.md"
    );
    ExitCode::from(2)
}
