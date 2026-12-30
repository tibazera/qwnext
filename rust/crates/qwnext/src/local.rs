//! A game on this computer, with bots: the program starts itself again as the server (`--local-server`, crate `qwserver`), on
//! 127.0.0.1 only, and ends it when the player leaves. The game that the server runs, KTX, comes from `tools/build-server.sh`.

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use qwcore::client::config::Config;
use qwcore::fs::{OWN_FOLDER, Vfs};
use qwcore::net::udp::Socket;

use crate::game::Game;

/// Our copy of KTX in the Quake folder. It has a name of its own, so that a KTX that the player has stays as it is.
pub const MOD: &str = "qwnext-ktx";
/// The word of the command line that makes the program the server.
pub const SERVER: &str = "--local-server";
/// How long the server may take to open the map.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long it may take to say goodbye.
const FAREWELL: Duration = Duration::from_secs(1);
/// Lines of the server that are kept, to tell why it ended.
const KEPT_LINES: usize = 40;
/// The hardest of the bots of KTX.
pub const BEST: i32 = 20;

/// A mode of KTX, by its name there.
#[derive(Debug, PartialEq)]
pub struct Mode {
    pub name: &'static str,
    pub label: &'static str,
    /// Bots that fit beside the player.
    pub most: usize,
    teams: bool,
}

const fn mode(name: &'static str, label: &'static str, most: usize) -> Mode {
    let teams = !matches!(name.as_bytes(), b"ffa" | b"1on1");
    Mode {
        name,
        label,
        most,
        teams,
    }
}

pub const MODES: [Mode; 5] = [
    mode("ffa", "FFA", 15),
    mode("1on1", "1on1", 1),
    mode("2on2", "2on2", 3),
    mode("3on3", "3on3", 5),
    mode("4on4", "4on4", 7),
];

#[derive(Debug, PartialEq)]
pub enum Error {
    /// Not a name that a map can have.
    Name(String),
    NoMap(String),
    NoRoutes(String),
    NoMode(String),
    BadNumber(String),
    /// Neither the package nor the Quake folder has the game of the server.
    NoGame(PathBuf),
    /// A file or folder that could not be written, and why.
    Copy(PathBuf, String),
    /// The process or its port.
    Start(String),
    /// It ended by itself: the error that it wrote, or how the process ended.
    Ended(String),
    Silent,
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Name(name) => write!(f, "{name:?} is not the name of a map"),
            Error::NoMap(map) => write!(f, "there is no maps/{map}.bsp here"),
            Error::NoRoutes(map) => {
                write!(f, "{map} has no routes for bots: they cannot play there")
            }
            Error::NoMode(name) => {
                let known = MODES.map(|m| m.name).join(", ");
                write!(f, "{name:?} is not a mode: {known}")
            }
            Error::BadNumber(text) => write!(f, "{text:?} is not a number"),
            Error::NoGame(file) => write!(
                f,
                "the game of the local server is missing: {}",
                file.display()
            ),
            Error::Copy(file, why) => write!(f, "{}: {why}", file.display()),
            Error::Start(why) => write!(f, "the local server did not start: {why}"),
            Error::Ended(words) => write!(f, "the local server ended: {words}"),
            Error::Silent => f.write_str("the local server did not answer"),
            Error::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

/// The name goes into the command line of the server, so only what the files of maps use passes.
pub fn is_map_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-+.[]()!~#/".contains(c);
    (1..64).contains(&name.len())
        && name.chars().all(plain)
        && !name.starts_with(['-', '+', '/'])
        && qwcore::fs::is_safe(name.as_bytes())
}

/// What `bot_mode` asks for; the first when it is no mode.
pub fn mode_of(config: &Config) -> &'static Mode {
    let wanted = config.text("bot_mode");
    let found = MODES.iter().find(|m| m.name.eq_ignore_ascii_case(wanted));
    found.unwrap_or(&MODES[0])
}

/// As many of the bots of `bot_count` as fit in the mode.
pub fn bots_of(config: &Config) -> usize {
    let wanted = usize::try_from(config.int("bot_count")).unwrap_or(0);
    wanted.min(mode_of(config).most)
}

pub fn skill_of(config: &Config) -> i32 {
    config.int("bot_skill").clamp(0, BEST)
}

/// The game that is asked for.
#[derive(Clone, Debug)]
pub struct Plan {
    pub map: String,
    mode: &'static Mode,
    bots: usize,
    skill: i32,
    /// The number of bots was asked for with the map: without routes there is no game then.
    strict: bool,
}

impl Plan {
    /// `map NAME [MODE] [BOTS] [SKILL]`. What is given stays in the settings `bot_...`, and what is not comes from them.
    pub fn read(words: &[String], config: &mut Config) -> Result<Plan> {
        let map = words.get(1).map_or("", String::as_str);
        let map = map.strip_suffix(".bsp").unwrap_or(map).to_owned();
        if !is_map_name(&map) {
            return Err(Error::Name(map));
        }
        let mut numbers = ["bot_count", "bot_skill"].into_iter();
        let mut new = Vec::new();
        for (i, word) in words.iter().enumerate().skip(2) {
            if let Some(mode) = MODES.iter().find(|m| m.name.eq_ignore_ascii_case(word)) {
                new.push(("bot_mode", mode.name.to_owned()));
            } else if let Some(name) = numbers.next().filter(|_| word.parse::<u8>().is_ok()) {
                new.push((name, word.clone()));
            } else if i == 2 {
                return Err(Error::NoMode(word.clone()));
            } else {
                return Err(Error::BadNumber(word.clone()));
            }
        }
        for (name, value) in &new {
            config.set(name, value);
        }
        Ok(Plan {
            map,
            mode: mode_of(config),
            bots: bots_of(config),
            skill: skill_of(config),
            strict: new.iter().any(|(name, _)| *name == "bot_count"),
        })
    }

    /// The team of a player who has none: KTX starts no game of teams with one.
    pub fn team(&self) -> &'static str {
        if self.mode.teams { "red" } else { "" }
    }
}

fn progs() -> String {
    format!("qwprogs.{}", std::env::consts::DLL_EXTENSION)
}

/// Where the package has KTX: `qwnext/server` of the Quake folder, or `server` beside the program.
fn package(base: &Path) -> Option<PathBuf> {
    let program = std::env::current_exe().ok();
    let beside = program.and_then(|p| p.parent().map(|f| f.join("server")));
    let own = base.join(OWN_FOLDER).join("server");
    let all = [Some(own), beside].into_iter().flatten();
    all.map(|f| f.join(MOD)).find(|f| f.is_dir())
}

/// The maps here, and whether bots know the way in each. Reads folders: not for every frame.
pub fn maps(base: &Path) -> Vec<(String, bool)> {
    let folders = [Some(base.join(MOD)), package(base)];
    let routes = folders.into_iter().flatten().flat_map(|folder| {
        let all = fs::read_dir(folder.join("bots/maps"));
        all.into_iter().flatten().flatten().filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            Some(name.strip_suffix(".bot")?.to_owned())
        })
    });
    let routes: BTreeSet<String> = routes.collect();
    let files = Vfs::new(base, MOD.as_bytes()).files("maps");
    let mut maps: Vec<_> = files
        .into_iter()
        .filter_map(|file| {
            let file = String::from_utf8(file).ok()?;
            let name = file.strip_suffix(".bsp")?;
            // `b_...` are the boxes of ammunition
            let map = is_map_name(name) && !name.starts_with("b_");
            map.then(|| (name.to_owned(), routes.contains(name)))
        })
        .collect();
    maps.sort_by_key(|(_, bots)| !bots);
    maps
}

/// Copies what is missing or older there.
fn update(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (file, copy) = (entry.path(), to.join(entry.file_name()));
        if file.is_dir() {
            update(&file, &copy)?;
            continue;
        }
        let time = |path: &Path| fs::metadata(path).and_then(|m| m.modified());
        let there = time(&copy);
        let newer = match (&there, time(&file)) {
            (Ok(there), Ok(here)) => here > *there,
            _ => there.is_err(),
        };
        // another game of this computer may have the old one in use: it goes on being good
        if newer
            && let Err(e) = fs::copy(&file, &copy)
            && there.is_err()
        {
            return Err(e);
        }
    }
    Ok(())
}

/// Puts KTX and the map where MVDSV finds them: it only reads the folders of the game in the Quake folder, and no `.pk3`.
fn prepare(map: &str, base: &Path) -> Result<()> {
    let folder = base.join(MOD);
    if let Some(from) = package(base) {
        update(&from, &folder).map_err(|e| Error::Copy(folder.clone(), e.to_string()))?;
    }
    let game = folder.join(progs());
    if !game.is_file() {
        return Err(Error::NoGame(game));
    }
    let name = format!("maps/{map}.bsp");
    let copy = folder.join(&name);
    let vfs = Vfs::new(base, b"");
    let Some(data) = vfs.read(&name) else {
        // one that is only there, like those that the server got for itself
        let there = copy.is_file();
        return there.then_some(()).ok_or(Error::NoMap(map.to_owned()));
    };
    let own = base.join(OWN_FOLDER).join(&name).is_file();
    if !own && vfs.is_plain(&name) || fs::read(&copy).is_ok_and(|old| old == data) {
        return Ok(());
    }
    let written = copy.parent().map_or(Ok(()), fs::create_dir_all);
    let written = written.and_then(|()| fs::write(&copy, data));
    written.map_err(|e| Error::Copy(copy, e.to_string()))
}

fn has_routes(map: &str, base: &Path) -> bool {
    let file = format!("{MOD}/bots/maps/{map}.bot");
    base.join(file).is_file()
}

/// The server of this computer. It ends when this is dropped, and also when the program does, in whatever way.
pub struct Server {
    child: Child,
    input: Option<ChildStdin>,
    said: Arc<Mutex<VecDeque<String>>>,
    address: String,
    /// What the player should know of it.
    pub note: String,
    /// The bots and their skill, as the server knows them.
    told: (usize, i32),
    can_have_bots: bool,
    /// The map, by the count of the server, that was started, and since when everybody is there.
    begun: Option<i32>,
    full: Option<Instant>,
}

/// Keeps the last lines of what the server writes, until it closes that.
fn listen(from: impl Read + Send + 'static, said: Arc<Mutex<VecDeque<String>>>) {
    std::thread::spawn(move || {
        let mut from = std::io::BufReader::new(from);
        let mut line = Vec::new();
        loop {
            line.clear();
            // one without an end is cut, so that it does not fill the memory
            let read = (&mut from).take(4096).read_until(b'\n', &mut line);
            if !matches!(read, Ok(n) if n > 0) {
                return;
            }
            let text = String::from_utf8_lossy(&line).trim().to_owned();
            if !text.is_empty() {
                let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
                if said.len() == KEPT_LINES {
                    said.pop_front();
                }
                said.push_back(text);
            }
        }
    });
}

impl Server {
    /// Starts it and waits until it has the map. Takes seconds: for a thread of its own.
    pub fn start(plan: &Plan, base: &Path, cancel: &AtomicBool) -> Result<Server> {
        prepare(&plan.map, base)?;
        let can_have_bots = has_routes(&plan.map, base);
        let mut note = String::new();
        if plan.bots > 0 && !can_have_bots {
            let why = Error::NoRoutes(plan.map.clone());
            if plan.strict {
                return Err(why);
            }
            note = why.to_string();
        }
        let failed = |e: std::io::Error| Error::Start(e.to_string());
        // free now, and nobody else takes it so soon
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0));
        let port = port.and_then(|s| s.local_addr()).map_err(failed)?.port();
        let told = (if can_have_bots { plan.bots } else { 0 }, plan.skill);
        let mut words = [
            // the folder is that of the process: MVDSV would not open one with letters that the system's code page lacks
            "-basedir",
            ".",
            "-game",
            MOD,
            "-ip",
            "127.0.0.1",
            "-nopriority",
            "-noconinput",
            "-port",
        ]
        .map(str::to_owned)
        .to_vec();
        words.push(port.to_string());
        for (name, value) in [
            ("k_defmap", plan.map.clone()), // KTX goes there while the server is empty
            ("k_defmode", plan.mode.name.to_owned()),
            ("k_count", "5".to_owned()),
            ("k_fb_skill", told.1.to_string()),
            ("k_fb_autoadd_limit", seats(told.0).to_string()),
        ] {
            words.extend(["+set".to_owned(), name.to_owned(), value]);
        }
        words.extend(["+map".to_owned(), plan.map.clone()]);
        let program = std::env::current_exe().map_err(failed)?;
        let mut command = Command::new(program);
        command
            .arg(SERVER)
            .args(words)
            .current_dir(base)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(failed)?;
        let said = Arc::default();
        if let Some(out) = child.stdout.take() {
            listen(out, Arc::clone(&said));
        }
        if let Some(out) = child.stderr.take() {
            listen(out, Arc::clone(&said));
        }
        let mut server = Server {
            input: child.stdin.take(),
            child,
            said,
            address: format!("127.0.0.1:{port}"),
            note,
            told,
            can_have_bots,
            begun: None,
            full: None,
        };
        server.wait(port, &plan.map, cancel)?;
        Ok(server)
    }

    fn wait(&mut self, port: u16, map: &str, cancel: &AtomicBool) -> Result<()> {
        let to = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let mut socket = Socket::open(0).map_err(|e| Error::Start(e.to_string()))?;
        let wanted = format!("\\map\\{map}").to_ascii_lowercase();
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            if let Some(why) = self.ended() {
                return Err(why);
            }
            socket.send_out_of_band(to, b"status\n");
            let answer = socket.receive(Duration::from_millis(50));
            if let Some((from, data)) = answer
                && from == to
            {
                let text = String::from_utf8_lossy(data).to_ascii_lowercase();
                let rest = text.split_once(&wanted).map(|(_, rest)| rest);
                if rest.is_some_and(|r| r.starts_with(['\\', '\n'])) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Err(Error::Silent)
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// Why it ended, when it did by itself.
    pub fn ended(&mut self) -> Option<Error> {
        let status = self.child.try_wait().ok()??;
        // what it wrote last may still be on the way
        std::thread::sleep(Duration::from_millis(20));
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let error = said
            .iter()
            .rev()
            .find(|l| l.to_lowercase().contains("error"));
        Some(Error::Ended(
            error.cloned().unwrap_or_else(|| status.to_string()),
        ))
    }

    /// A line of the console of the server.
    fn command(&mut self, line: &str) {
        if let Some(input) = &mut self.input {
            // one that ended is found by `ended`
            _ = input.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// Once in a frame of the game: the settings of the bots that changed, and the start of the match. Says what the player
    /// is to say to the server.
    pub fn frame(&mut self, game: &Game, config: &Config) -> Option<&'static str> {
        let (bots, skill) = (bots_of(config), skill_of(config));
        if self.can_have_bots && self.told != (bots, skill) {
            // KTX brings and takes the bots by itself, up to these numbers of players
            let gone = if bots < self.told.0 { bots + 1 } else { 0 };
            self.told = (bots, skill);
            self.command(&format!("set k_fb_skill {skill}"));
            self.command(&format!("set k_fb_autoremove_at {gone}"));
            self.command(&format!("set k_fb_autoadd_limit {}", seats(bots)));
        }
        let p = game.parser();
        let map = Some(p.servercount);
        if self.begun == map || p.spectator || !game.is_shown() || !config.is_on("bot_ready") {
            return None;
        }
        let players = p.players.iter().filter(|p| {
            !p.userinfo.is_empty()
                && qwcore::proto::info::get(&p.userinfo, b"*spectator").is_empty()
        });
        if self.told.0 == 0 || players.count() <= self.told.0 {
            self.full = None;
            return None;
        }
        // a moment for the last of them to be in the game
        let since = *self.full.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_secs(1) {
            return None;
        }
        self.begun = map;
        self.command("set k_membercount 1"); // teams of any size
        Some("ready")
    }
}

/// The players that KTX fills up to; 0 = it brings no bot.
fn seats(bots: usize) -> usize {
    if bots == 0 { 0 } else { bots + 1 }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.command("quit");
        self.input = None;
        let start = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) {
            if start.elapsed() > FAREWELL {
                _ = self.child.kill();
                _ = self.child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn names_of_maps() {
        for good in ["dm4", "q1q3monsoon#td", "race/x-1", "a.b"] {
            assert!(is_map_name(good), "{good}");
        }
        let long = "x".repeat(64);
        for bad in [
            "", "../x", "a/../b", "-game", "+quit", "/etc", "a b", "a;quit", "a\"b", "c:x", "a\\b",
            "ação", "a//b", &long,
        ] {
            assert!(!is_map_name(bad), "{bad}");
        }
    }

    #[test]
    fn what_is_asked_for_stays() {
        let mut config = Config::parse(b"");
        let plan = Plan::read(&words("map dm4"), &mut config).unwrap();
        assert_eq!((plan.mode.name, plan.bots, plan.skill), ("ffa", 3, 5));
        assert!(!plan.strict);
        let plan = Plan::read(&words("map dm3.bsp 4ON4 7 12"), &mut config).unwrap();
        assert_eq!((plan.map.as_str(), plan.mode.name), ("dm3", "4on4"));
        assert_eq!((plan.bots, plan.skill, plan.strict), (7, 12, true));
        assert_eq!(plan.team(), "red");
        // the next one is like it; a duel has room for one
        let plan = Plan::read(&words("map dm6 1on1"), &mut config).unwrap();
        assert_eq!((plan.bots, plan.skill, plan.team()), (1, 12, ""));
        let plan = Plan::read(&words("map dm6 0 200"), &mut config).unwrap();
        assert_eq!((plan.bots, plan.skill), (0, BEST));
    }

    #[test]
    fn what_cannot_be_asked_for() {
        let mut config = Config::parse(b"");
        let mut why = |line| Plan::read(&words(line), &mut config).err();
        assert_eq!(why("map ../x"), Some(Error::Name("../x".into())));
        assert_eq!(why("map dm4 ctf"), Some(Error::NoMode("ctf".into())));
        assert_eq!(why("map dm4 ffa x"), Some(Error::BadNumber("x".into())));
        assert_eq!(why("map dm4 1 2 3"), Some(Error::BadNumber("3".into())));
        assert_eq!(config.text("bot_mode"), "ffa");
    }

    #[test]
    fn a_folder_is_brought_up_to_date() {
        let folder = std::env::temp_dir().join(format!("qwnext-local-{}", std::process::id()));
        let (from, to) = (folder.join("from"), folder.join("to"));
        fs::create_dir_all(from.join("bots")).unwrap();
        fs::write(from.join("bots/a"), "new").unwrap();
        fs::write(from.join("b"), "ours").unwrap();
        update(&from, &to).unwrap();
        assert_eq!(fs::read(to.join("bots/a")).unwrap(), b"new");
        // one that is newer there is of the player
        fs::write(to.join("b"), "theirs").unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(9);
        let file = fs::File::options().write(true).open(to.join("b")).unwrap();
        file.set_modified(later).unwrap();
        update(&from, &to).unwrap();
        assert_eq!(fs::read(to.join("b")).unwrap(), b"theirs");
        let missing = prepare("dm4", &folder);
        assert_eq!(missing, Err(Error::NoGame(folder.join(MOD).join(progs()))));
        fs::remove_dir_all(folder).unwrap();
    }
}
