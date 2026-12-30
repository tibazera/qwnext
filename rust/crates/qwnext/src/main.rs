//! The program: the menu and the games on servers in a window; or, without one, the list of servers, a visit that tests the
//! movement, and pictures for comparing with the C++ client.

mod assets;
mod client;
mod demos;
mod effects;
mod game;
mod headless;
mod hud;
mod keys;
mod menu;
mod options;
mod picture;
mod sky;
mod ui;
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use qwcore::client::look::Look;
use qwcore::client::scene::Entity;

/// Why the program ends; only for being read.
type Failure = Box<dyn std::error::Error>;

const USAGE: &str = "\
usage: qwnext [HOST[:PORT] [--watch]] [--basedir FOLDER] [--config FILE] [--set NAME VALUE] [--fullscreen] [--window]
              [--do COMMANDS]
       qwnext --version
       qwnext --browse [MASTER:PORT ...]
       qwnext HOST[:PORT] --headless [--play] [--seconds N] [--say TEXT] [--basedir FOLDER] [--name NAME]
       qwnext [HOST[:PORT]] --picture FILE.ppm [--watch] [--seconds N] [--size WxH] [--do COMMANDS] [--config FILE]
       qwnext --map NAME --picture FILE.ppm [--pos X Y Z] [--angles P Y R] [--model NAME X Y Z YAW FRAME] [--time S]
              [--te EFFECT AGE] [--size WxH] [--fov DEGREES] [--basedir FOLDER] [--set NAME VALUE ...]

  HOST        joins the server and plays; --watch only watches. Without it the menu opens
  --basedir   the folder with id1 and qw; the one of the program when left out
  --config    the settings, with the binds and aliases; qwnext/configs/qwnext.cfg of that folder when left out
  --set       a setting for this time, over that of the file; --name, --fov, --gamma and --sensitivity are short for it
  --browse    lists the QuakeWorld servers that answer
  --headless  without a window: shows what the server says; --play joins as a player, runs and jumps by itself, and checks
              that the movement here ends where the server's does
  --picture   without a window: writes what it would show
  --te        an effect before the camera, by its number in the protocol; 100 a rocket, 101 a grenade, 102 lightning
  --do        runs commands at the start, as in the console";

#[derive(Debug)]
struct Args {
    server: Option<String>,
    map: Option<String>,
    picture: Option<PathBuf>,
    base: Option<PathBuf>,
    config: Option<PathBuf>,
    /// Settings over those of the file.
    over: Vec<(String, String)>,
    commands: String,
    say: Option<String>,
    seconds: u64,
    watch: bool,
    headless: bool,
    play: bool,
    size: [u32; 2],
    pos: Option<[f32; 3]>,
    angles: [f32; 3],
    time: f64,
    models: Vec<Entity>,
    /// The number of an effect and its age.
    effect: Option<[f32; 2]>,
}

impl Default for Args {
    fn default() -> Self {
        Args {
            server: None,
            map: None,
            picture: None,
            base: None,
            config: None,
            over: Vec::new(),
            commands: String::new(),
            say: None,
            seconds: 20,
            watch: false,
            headless: false,
            play: false,
            size: [640, 480],
            pos: None,
            angles: [0.0; 3],
            time: 0.0,
            models: Vec::new(),
            effect: None,
        }
    }
}

enum Task {
    Version,
    Browse(Vec<String>),
    Game(Box<Args>),
}

impl Args {
    fn set(&mut self, name: &str, value: String) {
        self.over.push((name.to_owned(), value));
    }

    /// The last value given for a setting.
    fn over(&self, name: &str) -> Option<&str> {
        let found = self.over.iter().rev().find(|(n, _)| n == name)?;
        Some(&found.1)
    }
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
    match args.peek().map(String::as_str) {
        Some("--version") => return (args.len() == 1).then_some(Task::Version),
        Some("--browse") => return Some(Task::Browse(args.skip(1).collect())),
        _ => {}
    }
    let mut a = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--map" => a.map = Some(args.next()?),
            "--picture" => a.picture = Some(args.next()?.into()),
            "--basedir" => a.base = Some(args.next()?.into()),
            "--config" => a.config = Some(args.next()?.into()),
            "--do" => a.commands = args.next()?,
            "--set" => {
                let name = args.next()?.to_ascii_lowercase();
                a.set(&name, args.next()?);
            }
            "--name" => a.set("name", args.next()?),
            "--fov" | "--gamma" | "--sensitivity" => {
                a.set(&arg[2..], number(&mut args)?.to_string());
            }
            "--fullscreen" | "--vsync" => a.set(&arg[2..], "1".to_owned()),
            "--window" => a.set("fullscreen", "0".to_owned()),
            "--say" => a.say = Some(args.next()?),
            "--seconds" => a.seconds = args.next()?.parse().ok()?,
            "--watch" => a.watch = true,
            "--headless" => a.headless = true,
            "--play" => a.play = true,
            "--time" => a.time = number(&mut args)?.into(),
            "--te" => a.effect = Some(numbers(&mut args)?),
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
        (Some(_), None, None) | (None, Some(_), Some(_)) => true,
        (None, None, None) | (_, None, Some(_)) => !a.headless,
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
    let fov = a.over("fov").and_then(|n| n.parse().ok());
    let name = a.over("name").unwrap_or("qwnext-rust").to_owned();
    let base = a.base.unwrap_or_else(default_base);
    let time = Duration::from_secs(a.seconds);
    if let (Some(map), Some(out)) = (a.map, &a.picture) {
        let mut look = Look::default();
        for (name, value) in &a.over {
            look.set(name, value);
        }
        return picture::take(picture::Shot {
            out: out.clone(),
            map,
            base,
            size: a.size,
            fov: fov.unwrap_or(90.0),
            from: a.pos,
            angles: a.angles,
            time: a.time,
            models: a.models,
            effect: a.effect,
            look,
        });
    }
    if let (true, Some(server)) = (a.headless, &a.server) {
        return headless::visit(headless::Visit {
            server: server.clone(),
            play: a.play,
            time,
            base,
            name,
            say: a.say,
        });
    }
    let usual = base.join("qwnext/configs/qwnext.cfg");
    let setup = client::Setup {
        base,
        config: a.config.unwrap_or(usual),
        over: a.over,
    };
    let server = a.server.map(|s| (s, a.watch));
    match a.picture {
        Some(out) => picture::of_client(setup, server, &out, a.size, &a.commands, time),
        None => window::run(setup, server, a.commands),
    }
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
