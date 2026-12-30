//! The program: a game on a server in a window; or, without one, the list of servers, a visit that tests the movement, and
//! pictures for comparing with the C++ client.

mod assets;
mod game;
mod headless;
mod hud;
mod picture;
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use qwcore::client::live::{Options, Session};
use qwcore::client::look::Look;
use qwcore::client::scene::Entity;

/// Why the program ends; only for being read.
type Failure = Box<dyn std::error::Error>;

const USAGE: &str = "\
usage: qwnext --version
       qwnext --browse [MASTER:PORT ...]
       qwnext HOST[:PORT] [--watch] [--basedir FOLDER] [--name NAME] [--fov DEGREES] [--sensitivity N] [--gamma N]
              [--fullscreen] [--vsync] [--set NAME VALUE ...]
       qwnext HOST[:PORT] --headless [--play] [--seconds N] [--say TEXT] [--basedir FOLDER] [--name NAME]
       qwnext HOST[:PORT] --picture FILE.ppm [--watch] [--seconds N] [--size WxH] [--basedir FOLDER]
              [--set NAME VALUE ...]
       qwnext --map NAME --picture FILE.ppm [--pos X Y Z] [--angles P Y R] [--model NAME X Y Z YAW FRAME] [--time S]
              [--size WxH] [--fov DEGREES] [--basedir FOLDER] [--set NAME VALUE ...]

  --browse    lists the QuakeWorld servers that answer
  HOST        joins the server and plays; --watch only watches
  --headless  without a window: shows what the server says; --play joins as a player, runs and jumps by itself, and checks
              that the movement here ends where the server's does
  --picture   without a window: writes what it would show
  --set       NAME VALUE, as often as needed: a graphics option by the name that it has in a .cfg, as r_fastsky 1
  --basedir   the folder with id1 and qw; the one of the program when left out

keys: W A S D walk, Space or right button jump, left button or Ctrl shoots, 1 to 8 and the wheel choose the weapon,
      Tab scores, T or Enter writes (/ready, /kill, /join and other commands start with /), Esc lets go of the mouse,
      F11 full screen, F10 leaves. Watching: the left button goes to the next player, Space flies.";

#[derive(Debug)]
struct Args {
    server: Option<String>,
    map: Option<String>,
    picture: Option<PathBuf>,
    base: Option<PathBuf>,
    name: String,
    say: Option<String>,
    seconds: u64,
    watch: bool,
    headless: bool,
    play: bool,
    vsync: bool,
    fullscreen: bool,
    fov: f32,
    sensitivity: f32,
    look: Look,
    size: [u32; 2],
    pos: Option<[f32; 3]>,
    angles: [f32; 3],
    time: f64,
    models: Vec<Entity>,
}

impl Default for Args {
    fn default() -> Self {
        Args {
            server: None,
            map: None,
            picture: None,
            base: None,
            name: "qwnext-rust".to_owned(),
            say: None,
            seconds: 20,
            watch: false,
            headless: false,
            play: false,
            vsync: false,
            fullscreen: false,
            fov: 90.0,
            sensitivity: 3.0,
            look: Look::default(),
            size: [640, 480],
            pos: None,
            angles: [0.0; 3],
            time: 0.0,
            models: Vec::new(),
        }
    }
}

enum Task {
    Version,
    Browse(Vec<String>),
    Game(Box<Args>),
}

/// The next word as a number that is one.
fn number(args: &mut impl Iterator<Item = String>) -> Option<f32> {
    let n: f32 = args.next()?.parse().ok()?;
    n.is_finite().then_some(n)
}

fn numbers<const N: usize>(args: &mut impl Iterator<Item = String>) -> Option<[f32; N]> {
    let mut all = [0.0; N];
    for n in &mut all {
        *n = number(args)?;
    }
    Some(all)
}

/// `None` = not something we know.
fn read_args(args: Vec<String>) -> Option<Task> {
    let mut args = args.into_iter().peekable();
    match args.peek()?.as_str() {
        "--version" => return (args.len() == 1).then_some(Task::Version),
        "--browse" => return Some(Task::Browse(args.skip(1).collect())),
        _ => {}
    }
    let mut a = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--map" => a.map = Some(args.next()?),
            "--picture" => a.picture = Some(args.next()?.into()),
            "--basedir" => a.base = Some(args.next()?.into()),
            "--name" => a.name = args.next()?,
            "--say" => a.say = Some(args.next()?),
            "--seconds" => a.seconds = args.next()?.parse().ok()?,
            "--watch" => a.watch = true,
            "--headless" => a.headless = true,
            "--play" => a.play = true,
            "--vsync" => a.vsync = true,
            "--fullscreen" => a.fullscreen = true,
            "--fov" => a.fov = number(&mut args)?.clamp(10.0, 170.0),
            "--sensitivity" => a.sensitivity = number(&mut args)?,
            "--gamma" => a.look.gamma = number(&mut args)?.clamp(0.3, 3.0),
            "--set" => {
                let name = args.next()?;
                if !a.look.set(&name, &args.next()?) {
                    return None;
                }
            }
            "--time" => a.time = number(&mut args)?.into(),
            "--pos" => a.pos = Some(numbers(&mut args)?),
            "--angles" => a.angles = numbers(&mut args)?,
            "--size" => {
                let size = args.next()?;
                let (w, h) = size.split_once('x')?;
                a.size = [w.parse().ok()?, h.parse().ok()?];
                if a.size.iter().any(|n| !(16..=8192).contains(n)) {
                    return None;
                }
            }
            "--model" => {
                let model = args.next()?.into_bytes();
                let [x, y, z, yaw, frame] = numbers(&mut args)?;
                a.models.push(Entity {
                    model,
                    origin: [x, y, z],
                    angles: [0.0, yaw, 0.0],
                    frame: frame as i32,
                    ..Default::default()
                });
            }
            _ if !arg.starts_with('-') && a.server.is_none() => a.server = Some(arg),
            _ => return None,
        }
    }
    let known = match (&a.server, &a.map, &a.picture) {
        (Some(_), None, None) => true,
        (Some(_), None, Some(_)) => !a.headless,
        (None, Some(_), Some(_)) => true,
        _ => false,
    };
    let known = known && (a.headless || (!a.play && a.say.is_none()));
    known.then(|| Task::Game(Box::new(a)))
}

/// The folder of the program when the game is there.
fn default_base() -> PathBuf {
    let program = std::env::current_exe().unwrap_or_default();
    let folder = program.parent().unwrap_or(Path::new("."));
    if folder.join("id1").is_dir() {
        folder.to_owned()
    } else {
        PathBuf::from(".")
    }
}

fn run(a: Args) -> Result<(), Failure> {
    let base = a.base.unwrap_or_else(default_base);
    let time = Duration::from_secs(a.seconds);
    if let (Some(map), Some(out)) = (a.map, &a.picture) {
        return picture::take(picture::Shot {
            out: out.clone(),
            map,
            base,
            size: a.size,
            fov: a.fov,
            from: a.pos,
            angles: a.angles,
            time: a.time,
            models: a.models,
            look: a.look,
        });
    }
    let server = a.server.unwrap_or_default();
    if a.headless {
        return headless::visit(headless::Visit {
            server,
            play: a.play,
            time,
            base,
            name: a.name,
            say: a.say,
        });
    }
    println!("connecting to {server}");
    let options = Options {
        server,
        base: base.clone(),
        name: a.name,
        spectator: a.watch,
        ..Default::default()
    };
    let session = Session::connect(options, &AtomicBool::new(false))?;
    if let Some(out) = a.picture {
        return picture::of_game(session, base, &out, a.size, a.fov, a.look, time);
    }
    window::play(
        session,
        window::Settings {
            base,
            sensitivity: a.sensitivity,
            fov: a.fov,
            look: a.look,
            vsync: a.vsync,
            fullscreen: a.fullscreen,
        },
    )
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
        Some(Task::Game(args)) => run(*args),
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
