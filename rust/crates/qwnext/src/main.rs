//! The program. It has no window yet: it lists the servers, and joins one to watch or to test the movement.

mod headless;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use headless::Visit;

const USAGE: &str = "\
usage: qwnext --version
       qwnext --browse [MASTER:PORT ...]
       qwnext HOST[:PORT] [--play] [--seconds N] [--basedir FOLDER] [--name NAME] [--say TEXT]

  --browse   lists the QuakeWorld servers that answer
  HOST       joins the server and shows what it says; --play joins as a player, runs and jumps by itself, and checks that
             the movement here ends where the server's does
  --basedir  the folder with id1 and qw; the one of the program when left out

The client in Rust is not playable yet: see docs/plano-rust.md";

enum Task {
    Version,
    Browse(Vec<String>),
    Visit(Visit),
}

/// `None` = not something we know.
fn read_args(args: Vec<String>) -> Option<Task> {
    let mut args = args.into_iter();
    let first = args.next()?;
    match first.as_str() {
        "--version" => return args.next().is_none().then_some(Task::Version),
        "--browse" => return Some(Task::Browse(args.collect())),
        _ if first.starts_with('-') => return None,
        _ => {}
    }
    let mut visit = Visit {
        server: first,
        play: false,
        time: Duration::from_secs(20),
        base: None,
        name: "qwnext-rust".to_owned(),
        say: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--play" => visit.play = true,
            "--seconds" => visit.time = Duration::from_secs(args.next()?.parse().ok()?),
            "--basedir" => visit.base = Some(PathBuf::from(args.next()?)),
            "--name" => visit.name = args.next()?,
            "--say" => visit.say = Some(args.next()?),
            _ => return None,
        }
    }
    Some(Task::Visit(visit))
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1);
    let args = args.map(|a| a.to_string_lossy().into_owned()).collect();
    let done = match read_args(args) {
        Some(Task::Version) => {
            println!("qwnext {}", qwcore::VERSION);
            Ok(())
        }
        Some(Task::Browse(masters)) => headless::browse(masters),
        Some(Task::Visit(visit)) => headless::visit(visit),
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
