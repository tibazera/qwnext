//! The program between the window and the game: commands, console, chat, menu, and joining a server.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use qwcore::client::art::read_frags;
use qwcore::client::config::Config;
use qwcore::client::defaults::{SETTINGS, VARIABLES};
use qwcore::client::live::{Options, Session};
use qwcore::client::look::Look;
use qwcore::client::shell::{Act, Shell};
use qwcore::client::sound::Settings as SoundSettings;
use qwcore::demo::DemoPlayer;
use qwcore::fs::{Vfs, is_safe};
use qwcore::net::release::{self, RELEASES, Release};
use qwcore::world::texture::Palette;
use qwrender::Renderer;
use qwsound::Sound;

use crate::Failure;
use crate::assets::palette;
use crate::demos;
use crate::extras::{self, Answer};
use crate::game::{Game, Input, Source, Tools};
use crate::hud::{Hud, runs};
use crate::menu::{Menu, Page, Place};
use crate::ui::{ACCENT, FAINT, Face, Mouse, PANEL, SOFT, TEXT, Ui, WHITE, faded, style};

/// Longest side of a step of a key that turns, in seconds: a slow frame is no jump.
const LONGEST_FRAME: f32 = 0.1;

pub struct Setup {
    pub base: PathBuf,
    /// The settings; a file that is not there starts with the usual ones.
    pub config: PathBuf,
    /// Settings of the command line, over those of the file.
    pub over: Vec<(String, String)>,
}

/// A server that is asked to let us in, or a recording that is read, in a thread of its own.
struct Joining {
    server: String,
    watch: bool,
    cancel: Arc<AtomicBool>,
    work: JoinHandle<Result<Source, String>>,
}

/// What a key does goes to one of them.
#[derive(Clone, Copy, PartialEq)]
enum Keys {
    Game,
    Console,
    /// A line to say, over the game.
    Chat,
    Menu,
}

/// A key as the window saw it.
pub struct Press<'a> {
    /// Quake's name of it.
    pub name: Option<&'a str>,
    /// The key of the console, whatever the layout writes on it.
    pub console: bool,
    /// The letters that it types.
    pub text: Option<&'a str>,
    pub down: bool,
    pub repeat: bool,
}

pub struct Client {
    pub shell: Shell,
    setup: Setup,
    vfs: Vfs,
    palette: Palette,
    ui: Ui,
    hud: Hud,
    pub sound: Sound,
    menu: Menu,
    look: Look,
    /// The settings that `look` was made of, by the count of the shell.
    looked: u64,
    game: Option<Game>,
    joining: Option<Joining>,
    /// The question for a newer version, and whether the player asked it.
    news: Option<(JoinHandle<Result<Release, release::Error>>, bool)>,
    /// The last server, for `reconnect`, and whether only to watch it.
    last: Option<(String, bool)>,
    /// Why the last game ended.
    error: String,
    writes: Option<Keys>,
    pointer: Mouse,
    /// Since the last frame, in steps of the mouse.
    moved: [f32; 2],
    muted: bool,
    clock: Instant,
    previous: Instant,
    /// The last of the two ways that a strafe key asked for.
    right_last: bool,
    sides: [bool; 2],
    pub quits: bool,
    pub screenshot: bool,
}

/// The settings of the file, with those of the command line over them.
pub fn read_settings(setup: &Setup) -> Config {
    let mut config = Config::parse(&std::fs::read(&setup.config).unwrap_or_default());
    for (name, value) in &setup.over {
        config.set(name, value);
    }
    config
}

/// The letters that the game can show, one for each byte.
fn typed(text: &str) -> String {
    text.chars()
        .filter(|c| (' '..='\u{ff}').contains(c) && *c != '\x7f')
        .collect()
}

impl Client {
    pub fn new(setup: Setup, r: &mut Renderer) -> Result<Client, Failure> {
        let vfs = Vfs::new(&setup.base, b"");
        let config = read_settings(&setup);
        let palette = palette(&vfs)?;
        let ui = Ui::new(Vfs::new(&setup.base, b""), r)?;
        let mut sound = Sound::new(config.number("volume"));
        sound.load(&vfs, &["misc/menu1.wav", "misc/menu2.wav", "misc/talk.wav"]);
        let mut shell = Shell::new(config);
        shell
            .console
            .print(&format!("QWNext {} (Rust)", qwcore::VERSION));
        if !setup.config.is_file() {
            let line = format!("{}: not there, usual settings", setup.config.display());
            shell.console.print(&line);
        }
        let now = Instant::now();
        Ok(Client {
            shell,
            menu: Menu::new(&setup.base),
            look: Look::default(),
            looked: u64::MAX,
            setup,
            vfs,
            palette,
            ui,
            hud: Hud::default(),
            sound,
            game: None,
            joining: None,
            news: None,
            last: None,
            error: String::new(),
            writes: None,
            pointer: Mouse::default(),
            moved: [0.0; 2],
            muted: false,
            clock: now,
            previous: now,
            right_last: false,
            sides: [false; 2],
            quits: false,
            screenshot: false,
        })
    }

    fn keys(&self) -> Keys {
        match self.writes {
            Some(writes) => writes,
            None if self.menu.is_open() => Keys::Menu,
            None => Keys::Game,
        }
    }

    /// The mouse turns the view; else it is a pointer.
    pub fn turns(&self) -> bool {
        let flies = |g: &Game| !g.is_demo() || g.is_flying();
        self.game.as_ref().is_some_and(flies) && self.keys() == Keys::Game
    }

    pub fn is_shown(&self) -> bool {
        self.game.as_ref().is_some_and(Game::is_shown)
    }

    /// Where what the program writes goes.
    pub fn folder(&self) -> &Path {
        self.setup.config.parent().unwrap_or(&self.setup.base)
    }

    pub fn is_dressed(&self, r: &Renderer) -> bool {
        self.game.as_ref().is_none_or(|g| g.is_dressed(r))
    }

    pub fn joins(&self) -> bool {
        self.joining.is_some()
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    /// Nobody tells when keys are let go while another program has them.
    pub fn focus(&mut self, focused: bool) {
        self.shell.play.release_all();
        self.sides = [false; 2];
        self.pointer.down = false;
        let quiet = !focused && !self.shell.config.is_on("sys_inactivesound");
        self.sound.set_muted(self.muted || quiet);
    }

    pub fn point(&mut self, at: [f32; 2]) {
        self.pointer.at = at;
    }

    pub fn moved(&mut self, by: [f32; 2]) {
        if self.turns() {
            self.moved = [self.moved[0] + by[0], self.moved[1] + by[1]];
        }
    }

    pub fn wheel(&mut self, up: f32) {
        match self.keys() {
            Keys::Console => self.shell.console.scroll_by(up.signum() as i32 * 3),
            Keys::Menu => self.pointer.wheel += up,
            _ => {
                let key = if up > 0.0 { "mwheelup" } else { "mwheeldown" };
                self.bound(key, true);
                self.bound(key, false);
            }
        }
    }

    fn bound(&mut self, key: &str, down: bool) {
        self.shell.key(key, down);
    }

    pub fn press(&mut self, key: &Press<'_>) {
        if key.console && self.keys() != Keys::Chat && !self.menu.takes_key() {
            if key.down && !key.repeat {
                self.toggle_console();
            }
            return;
        }
        let name = key.name.unwrap_or_default();
        if !key.down {
            // it may have gone down in the game, before the console or the menu came
            return self.bound(name, false);
        }
        match self.keys() {
            Keys::Console | Keys::Chat => self.write(name, key.text),
            Keys::Menu if name.starts_with("mouse") && !self.menu.takes_key() => {
                self.pointer.pressed |= name == "mouse1";
                self.pointer.right_pressed |= name == "mouse2";
            }
            Keys::Menu => {
                let text = key.text.map(typed).unwrap_or_default();
                let taken = self.menu.key(name, &text, &mut self.shell);
                if !taken && !key.repeat {
                    match name {
                        "escape" if self.game.is_some() => self.menu.close(),
                        "f11" => self.shell.add("toggle fullscreen"),
                        _ => {}
                    }
                }
            }
            Keys::Game if key.repeat || self.demo_key(name) => {}
            Keys::Game => {
                match name {
                    "f11" if self.shell.config.bind(name).is_none() => {
                        self.shell.add("toggle fullscreen");
                    }
                    // always a way out, whatever the binds are
                    "escape" if self.shell.config.bind(name).is_none() => self.menu.toggle(),
                    _ => self.bound(name, true),
                }
            }
        }
    }

    /// Whether the left button is down now, for bars that are dragged.
    pub fn hold_button(&mut self, down: bool) {
        self.pointer.down = down;
    }

    fn toggle_console(&mut self) {
        self.shell.play.release_all();
        self.writes = match self.writes {
            Some(_) => None,
            None => Some(Keys::Console),
        };
    }

    fn write(&mut self, name: &str, text: Option<&str>) {
        let chat = self.keys() == Keys::Chat;
        let console = &mut self.shell.console;
        match name {
            "escape" => {
                self.writes = None;
                if chat {
                    console.write("");
                }
            }
            "enter" | "kp_enter" => {
                let line = console.submit();
                if chat {
                    self.writes = None;
                    let (say, said) = line.split_once(' ').unwrap_or(("say", ""));
                    if !said.trim().is_empty() {
                        let said = said.replace('"', "'");
                        self.shell.add(&format!("{say} \"{said}\""));
                    }
                } else {
                    let line = line.trim_start_matches(['/', '\\']).to_owned();
                    self.shell.add(&line);
                }
            }
            "backspace" => console.erase(false),
            "del" => console.erase(true),
            "leftarrow" => console.step(-1),
            "rightarrow" => console.step(1),
            "uparrow" if !chat => console.recall(true),
            "downarrow" if !chat => console.recall(false),
            "pgup" => console.scroll_by(10),
            "pgdn" => console.scroll_by(-10),
            "end" => console.scroll = 0,
            "tab" => {
                let names = self.shell.names();
                let names = names.iter().map(String::as_str);
                self.shell.console.complete(names);
            }
            _ => console.insert(&typed(text.unwrap_or_default())),
        }
        if chat
            && !["say ", "say_team "]
                .iter()
                .any(|s| self.shell.console.input.starts_with(s))
        {
            // the word before the text is not for being erased
            self.writes = None;
            self.shell.console.write("");
        }
    }

    pub fn join(&mut self, server: &str, watch: bool) {
        self.leave();
        self.error.clear();
        let config = &self.shell.config;
        let info = config.info.iter().map(|(k, v)| (k.clone(), v.clone()));
        let options = Options {
            server: server.to_owned(),
            base: self.setup.base.clone(),
            name: config.text("name").to_owned(),
            team: config.text("team").to_owned(),
            colors: config.colors("color").unwrap_or_default(),
            spectator: watch,
            password: config.text("password").to_owned(),
            info: info.collect(),
            rate: config.int("rate").clamp(2500, 100_000) as u32,
            ..Default::default()
        };
        self.last = Some((server.to_owned(), watch));
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        self.shell.console.print(&format!("connecting to {server}"));
        self.shell.facts.insert("serverip", server.to_owned());
        self.joining = Some(Joining {
            server: server.to_owned(),
            watch,
            cancel,
            work: std::thread::spawn(move || {
                let session = Session::connect(options, &stop).map_err(|e| e.to_string())?;
                Ok(Source::Live(Box::new(session)))
            }),
        });
    }

    /// Of the game that runs, or of the one that was to come.
    pub fn leave(&mut self) {
        if let Some(joining) = self.joining.take() {
            joining.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(game) = self.game.take() {
            game.leave();
        }
        self.hud = Hud::default();
        self.sound.stop();
        self.shell.server_aliases.clear();
        self.shell.state = Default::default();
        self.shell.play.release_all();
    }

    fn failed(&mut self, why: String) {
        self.leave();
        self.shell.console.print(&why);
        self.error = why;
        self.writes = None;
        self.menu.open(Page::Servers);
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Forward(line) => match &mut self.game {
                Some(game) => game.command(&line),
                None => self.shell.console.print("not connected"),
            },
            Act::Info(key, value) => {
                if let Some(game) = &mut self.game {
                    game.command(&format!("setinfo \"{key}\" \"{value}\""));
                }
            }
            Act::Join { server, watch } => {
                // `join` and `observe` alone change sides on the server where we are
                let watch = watch.unwrap_or(self.shell.config.is_on("spectator"));
                match (server.as_str(), &self.last) {
                    ("", Some((last, _))) => self.join(&last.clone(), watch),
                    ("", None) => self.shell.console.print("no server yet"),
                    _ => self.join(&server, watch),
                }
            }
            Act::Reconnect => match self.last.clone() {
                Some((server, watch)) => self.join(&server, watch),
                None => self.shell.console.print("no server yet"),
            },
            Act::Disconnect => {
                self.leave();
                self.menu.open(Page::Home);
            }
            Act::Quit => self.quits = true,
            Act::Menu(page) => {
                self.writes = None;
                self.shell.play.release_all();
                match Page::of(page) {
                    Some(page) => self.menu.open(page),
                    None => self.menu.toggle(),
                }
            }
            Act::ToggleConsole => {
                if self.shell.console.input.starts_with("say") && self.game.is_some() {
                    self.shell.play.release_all();
                    self.menu.close();
                    self.writes = Some(Keys::Chat);
                } else {
                    self.toggle_console();
                }
            }
            Act::Sound(file, volume) => {
                // one that was not read yet comes for the next time too
                self.sound.load(&self.vfs, &[&file]);
                if !self.sound.play_at_volume(&file, volume) {
                    self.shell.console.print(&format!("{file}: no such sound"));
                }
            }
            Act::StopSounds => self.sound.stop(),
            Act::Mute => {
                self.muted = !self.muted;
                self.sound.set_muted(self.muted);
            }
            Act::Screenshot => self.screenshot = true,
            Act::Track(words) => {
                if let Some(game) = &mut self.game {
                    game.watch(words.get(1).map_or("", String::as_str));
                }
            }
            Act::CenterView => {
                if let Some(game) = &mut self.game {
                    game.center_view();
                }
            }
            Act::Users => self.list_users(),
            Act::SaveConfig(name) => self.save(&name),
            Act::LoadConfig(name) => match self.read_config(&name) {
                Some(file) => {
                    self.shell.config = Config::parse(&file);
                    self.shell.changed = !name.is_empty();
                    self.shell.changes += 1;
                    self.shell.console.print("settings read");
                }
                None => self
                    .shell
                    .console
                    .print(&format!("{name}: no such settings")),
            },
            Act::Demo(words) => {
                if let Err(why) = self.demo(&words) {
                    self.shell.console.print(&format!("{}: {why}", words[0]));
                }
            }
            Act::Art(words) => {
                let map = self.game.as_ref().map(Game::map_name).unwrap_or_default();
                let answer = extras::art(&self.vfs, &self.look.art, &words, &map);
                self.answer(&answer);
            }
            Act::Import { file, apply } => self.import(&file, apply),
            Act::Update => self.ask_news(true),
            Act::Map(name) => {
                let line = format!("map {name}: local games are not in this version yet");
                self.shell.console.print(&line);
            }
        }
    }

    fn answer(&mut self, answer: &Answer) {
        for line in &answer.says {
            self.shell.console.print(line);
        }
        for line in &answer.runs {
            self.shell.add(line);
        }
    }

    fn import(&mut self, file: &str, apply: bool) {
        let from = Path::new(file);
        let copy = self.setup.config.with_extension("cfg.before-import");
        let done = extras::import(from, apply, &self.shell.config).and_then(|answer| {
            if apply {
                write_whole(&copy, &self.shell.config.serialize()).map_err(|e| {
                    format!("could not keep a copy of your settings, so nothing was imported: {e}")
                })?;
            }
            Ok(answer)
        });
        match done {
            Ok(answer) => {
                self.answer(&answer);
                if apply {
                    let line = format!("the settings from before are in {}", copy.display());
                    self.shell.console.print(&line);
                    self.menu.note = "Imported. The console tells what was left out".to_owned();
                }
            }
            Err(why) => {
                self.shell.console.print(&format!("importcfg: {why}"));
                self.menu.note = why;
            }
        }
    }

    /// Whether there is a newer version. Not asked by the player, it says only that there is one.
    pub fn ask_news(&mut self, asked: bool) {
        if self.news.is_none() && (asked || self.shell.config.is_on("cl_update")) {
            self.news = Some((release::ask(RELEASES.to_owned()), asked));
        }
    }

    fn hear_news(&mut self) {
        let Some((work, asked)) = self.news.take_if(|(work, _)| work.is_finished()) else {
            return;
        };
        let Ok(answer) = work.join() else { return };
        let line = match answer {
            Ok(r) if r.is_newer(qwcore::VERSION) => {
                self.menu.newer = r.version.clone();
                format!("there is a newer version: {}  {}", r.version, r.notes)
            }
            Ok(_) if asked => format!("{} is the newest version", qwcore::VERSION),
            Err(why) if asked => why.to_string(),
            _ => return,
        };
        self.shell.console.print(&line);
    }

    fn play_demo(&mut self, file: PathBuf) {
        self.leave();
        self.error.clear();
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        self.joining = Some(Joining {
            server: name.into_owned(),
            watch: true,
            cancel: Arc::default(),
            work: std::thread::spawn(move || {
                let demo = DemoPlayer::open_file(&file).map_err(|e| e.to_string())?;
                Ok(Source::Demo(Box::new(demo)))
            }),
        });
    }

    /// `playdemo`, `record`, `stop`, `pause`, `demo_...`.
    fn demo(&mut self, words: &[String]) -> Result<(), String> {
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        let text = words[1..].join(" ");
        let name = word(0).to_ascii_lowercase();
        let base = self.setup.base.clone();
        match name.as_str() {
            "playdemo" => {
                let file = demos::resolve(&base, &text);
                self.play_demo(file.ok_or(format!("{text} is not there"))?);
                return Ok(());
            }
            "record" | "easyrecord" => {
                let game = self.game.as_mut().ok_or("not connected")?;
                let map = game.map_name();
                let session = game.session().ok_or("not while a recording plays")?;
                let name = if text.is_empty() { &map } else { &text };
                let file = demos::new_file(&base, name).ok_or("not a fit name")?;
                let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
                folder
                    .and_then(|()| session.record(&file))
                    .map_err(|e| e.to_string())?;
                let line = format!("recording {}", file.display());
                self.shell.console.print(&line);
                self.hud.say(&line, session.now());
                return Ok(());
            }
            "stop" => {
                let session = self.game.as_mut().and_then(Game::session);
                let session = session.filter(|s| s.is_recording());
                let session = session.ok_or("nothing is being recorded")?;
                session.stop_record().map_err(|e| e.to_string())?;
                self.hud.say("the recording ended", session.now());
                self.shell.console.print("the recording ended");
                return Ok(());
            }
            _ => {}
        }
        let demo = self.game.as_mut().and_then(Game::demo);
        let demo = demo.ok_or("no recording is playing")?;
        let number = text.trim_start_matches('+').parse::<f64>();
        match (name.as_str(), number) {
            ("pause", _) => demo.pause(!demo.is_paused()),
            ("demo_setspeed", Ok(percent)) => demo.set_speed(percent / 100.0),
            ("demo_jump", Ok(seconds)) => {
                let from = if text.starts_with(['+', '-']) {
                    demo.time()
                } else {
                    0.0
                };
                demo.seek(from + seconds).map_err(|e| e.to_string())?;
            }
            _ => return Err("a number is missing".to_owned()),
        }
        Ok(())
    }

    /// The keys of one who watches a recording. False: it is not one of them.
    fn demo_key(&mut self, name: &str) -> bool {
        let Some(game) = self.game.as_mut().filter(|g| g.is_demo()) else {
            return false;
        };
        let speed = game.demo().map_or(1.0, |d| d.speed());
        let line = match name {
            "space" => "pause".to_owned(),
            "leftarrow" => "demo_jump -10".to_owned(),
            "rightarrow" => "demo_jump +10".to_owned(),
            "uparrow" => format!("demo_setspeed {}", speed * 200.0),
            "downarrow" => format!("demo_setspeed {}", speed * 50.0),
            "mouse1" if !game.is_flying() => {
                self.pointer.pressed = true;
                return true;
            }
            "mouse1" => "track next".to_owned(),
            "mouse2" if game.is_flying() => "track next".to_owned(),
            "mouse2" => "track off".to_owned(),
            _ => return false,
        };
        self.shell.add(&line);
        true
    }

    fn list_users(&mut self) {
        let Some(game) = &self.game else {
            return self.shell.console.print("not connected");
        };
        let p = game.parser();
        for (key, value) in &p.serverinfo {
            use qwcore::proto::text::readable;
            let line = format!("{}: {}", readable(key), readable(value));
            self.shell.console.print(&line);
        }
    }

    /// A file of the settings: without a name, the one that they came from.
    fn config_file(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() {
            return Some(self.setup.config.clone());
        }
        let name = name.strip_suffix(".cfg").unwrap_or(name);
        let plain = !name.contains(['/', '\\', ':', '.']) && is_safe(name.as_bytes());
        let folder = self.setup.config.parent()?;
        plain.then(|| folder.join(format!("{name}.cfg")))
    }

    fn read_config(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.config_file(name)?).ok()
    }

    fn save(&mut self, name: &str) {
        let Some(file) = self.config_file(name) else {
            return self.shell.console.print("cfg_save: invalid name");
        };
        match write_whole(&file, &self.shell.config.serialize()) {
            Ok(()) => {
                self.shell.changed = false;
                self.shell
                    .console
                    .print(&format!("saved in {}", file.display()));
            }
            Err(e) => self
                .shell
                .console
                .print(&format!("{}: {e}", file.display())),
        }
    }

    /// What the keys and the mouse ask for in this frame.
    fn input(&mut self, past: f32) -> Input {
        let moved = std::mem::take(&mut self.moved);
        let c = &self.shell.config;
        let play = &self.shell.play;
        let sides = [
            play.holds("moveleft") || play.holds("strafe") && play.holds("left"),
            play.holds("moveright") || play.holds("strafe") && play.holds("right"),
        ];
        if sides[0] && !self.sides[0] {
            self.right_last = false;
        }
        if sides[1] && !self.sides[1] {
            self.right_last = true;
        }
        self.sides = sides;
        if !self.turns() {
            _ = self.shell.play.take();
            return Input::default();
        }
        let fast = c.is_on("cl_run") != play.holds("speed");
        let speed = |name| c.int(name).clamp(0, 4000) / if fast { 1 } else { 2 };
        let one = |name| i32::from(play.holds(name));
        let side = match (sides, c.int("cl_socd")) {
            ([true, true], 1) if self.right_last => 1,
            ([true, true], 1 | 2) => -1,
            ([true, true], 3) => 1,
            ([left, right], _) => i32::from(right) - i32::from(left),
        };
        let forward =
            one("forward") * speed("cl_forwardspeed") - one("back") * speed("cl_backspeed");
        let rises = play.holds("moveup")
            || play.swims()
            || self.shell.state.spectator && play.holds("jump");
        let up = i32::from(rises) - one("movedown");
        let walk = [
            forward,
            side * speed("cl_sidespeed"),
            up * speed("cl_upspeed"),
        ];
        let strength = c.number("sensitivity");
        let invert = if c.is_on("invertmouse") { -1.0 } else { 1.0 };
        let keyed = |less, more, name| {
            let most = c.number(name).clamp(0.0, 900.0);
            play.axis(more, less) as f32 * most * past
        };
        let mut turn = [
            moved[1] * strength * c.number("m_pitch") * invert
                + keyed("lookup", "lookdown", "cl_pitchspeed"),
            -moved[0] * strength * c.number("m_yaw"),
        ];
        if !play.holds("strafe") {
            turn[1] += keyed("right", "left", "cl_yawspeed");
        }
        let smart = c.is_on("cl_smartspawn") && self.shell.state.stats[0] <= 0;
        let (mut buttons, impulse) = self.shell.play.take();
        if smart && buttons & 1 != 0 && !self.shell.state.spectator {
            buttons = 2; // dead: comes back without a shot
        }
        Input {
            walk: walk.map(|n| n.clamp(-4000, 4000) as i16),
            buttons,
            impulse,
            turn,
        }
    }

    /// One frame of everything, drawn.
    pub fn frame(&mut self, r: &mut Renderer) -> Result<(), Failure> {
        let past = self.previous.elapsed().as_secs_f32().min(LONGEST_FRAME);
        self.previous = Instant::now();
        let vfs = &self.vfs;
        let folder = self.setup.config.parent().map(Path::to_owned);
        self.shell
            .run(&|name| read_script(vfs, folder.as_deref(), name));
        for act in self.shell.take_acts() {
            self.act(act);
        }
        self.hear_news();
        self.settle_look();
        self.settle_sound();
        self.arrive();

        let input = self.input(past);
        let mut ended = None;
        if let Some(game) = &mut self.game {
            let mut tools = Tools {
                shell: &mut self.shell,
                hud: &mut self.hud,
                sound: &mut self.sound,
            };
            ended = game.advance(&input, past.into(), &mut tools, r).err();
        }
        if let Some(why) = ended {
            self.failed(why.to_string());
        }

        let pointer = Mouse {
            pressed: false,
            right_pressed: false,
            wheel: 0.0,
            ..self.pointer
        };
        let mouse = std::mem::replace(&mut self.pointer, pointer);
        let language = self.shell.config.text("language").to_owned();
        self.ui.begin(r.size(), mouse, &language);
        self.over(mouse);
        self.ui.end(r)?;
        match &self.game {
            Some(game) => game.draw(r, &self.ui.out),
            None => Ok(r.draw(&qwrender::Frame {
                camera: None,
                draws: &[],
                lights: &[],
                particles: &[],
                overlay: &self.ui.out,
                gamma: 1.0,
                contrast: 1.0,
            })?),
        }
    }

    fn settle_look(&mut self) {
        if self.looked == self.shell.changes {
            return;
        }
        self.looked = self.shell.changes;
        let c = &self.shell.config;
        let mut look = Look::default();
        // those that the file leaves out too: the usual ones here are not all Quake's
        for (name, _) in SETTINGS.iter().chain(VARIABLES) {
            look.set(name, c.text(name));
        }
        let own = c.variables().filter(|v| v.0.starts_with("r_texturepack_"));
        for (name, value) in own.chain(c.art_lines()) {
            look.set(name, value);
        }
        let frags = std::fs::read_to_string(self.folder().join("arsenal.txt"));
        look.art.frags = read_frags(&frags.unwrap_or_default());
        if let Some(game) = &mut self.game {
            game.look = look.clone();
        }
        self.look = look;
    }

    fn settle_sound(&mut self) {
        let c = &self.shell.config;
        if self.sound.volume() != c.number("volume") {
            self.sound.set_volume(c.number("volume").clamp(0.0, 1.0));
        }
        self.sound.settings = SoundSettings {
            static_sounds: c.is_on("cl_staticsounds"),
            ambient_level: c.number("s_ambientlevel").clamp(0.0, 1.0),
            ambient_fade: c.number("s_ambientfade").max(0.0),
        };
    }

    /// The server answered.
    fn arrive(&mut self) {
        let Some(joining) = self.joining.take_if(|j| j.work.is_finished()) else {
            return;
        };
        match joining.work.join() {
            Ok(Ok(source)) => {
                self.game = Some(Game::new(
                    source,
                    self.setup.base.clone(),
                    self.look.clone(),
                ));
                self.menu.close();
                self.writes = None;
                self.shell.event("on_connect");
            }
            Ok(Err(e)) => self.failed(format!("{}: {e}", joining.server)),
            Err(_) => self.failed(format!("{}: could not be asked", joining.server)),
        }
    }

    /// What is drawn over the world.
    fn over(&mut self, mouse: Mouse) {
        let ui = &mut self.ui;
        let [w, h] = ui.size;
        if let Some(game) = &mut self.game {
            // what is under a menu does not feel the mouse
            ui.mouse = Mouse::default();
            let mut tools = Tools {
                shell: &mut self.shell,
                hud: &mut self.hud,
                sound: &mut self.sound,
            };
            if !self.menu.is_open() {
                game.overlay(ui, &mut tools, &self.palette);
            }
            if !game.is_shown() && !self.menu.is_open() {
                match game.download() {
                    Some(file) => wait(ui, "Downloading the map", &file),
                    None => wait(ui, "Loading the map", &game.map_name()),
                }
            }
            ui.mouse = Mouse {
                at: mouse.at.map(|n| n / ui.scale),
                ..mouse
            };
            let plays = game.is_shown() && !self.menu.is_open() && !game.is_flying();
            if plays && let Some(demo) = game.demo() {
                if let Some(to) = demos::bar(ui, demo) {
                    self.shell.add(&format!("demo_jump {to:.2}"));
                } else if ui.mouse.pressed && !ui.hovers([w / 2.0 - 460.0, 54.0, 920.0, 52.0]) {
                    self.shell.add("track next");
                }
            }
        } else if let Some(joining) = &self.joining {
            let what = if joining.watch {
                "Going to watch"
            } else {
                "Connecting"
            };
            wait(ui, what, &joining.server);
            if ui.button(
                [w / 2.0 - 80.0, h * 0.5 + 90.0, 160.0, 40.0],
                "Cancel",
                false,
            ) {
                self.shell.add("disconnect");
            }
        }
        if self.menu.is_open() && self.joining.is_none() {
            let place = Place {
                base: &self.setup.base,
                config: &self.setup.config,
                error: &self.error,
                game: self.game.as_ref(),
                palette: &self.palette,
                now: self.clock.elapsed().as_secs_f64(),
            };
            self.menu.draw(ui, &mut self.shell, &place);
        }
        match self.writes {
            Some(Keys::Console) => console(ui, &self.shell),
            Some(Keys::Chat) => chat(ui, &self.shell),
            _ => {}
        }
    }
}

/// Written beside and then put in its place, so that a failure in the middle does not lose the old one.
fn write_whole(file: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let beside = file.with_extension("cfg.new");
    std::fs::write(&beside, data)?;
    std::fs::rename(&beside, file)
}

/// For `exec`: beside the settings, in the folders of ezQuake, or among the files of the game.
fn read_script(vfs: &Vfs, folder: Option<&Path>, name: &str) -> Option<Vec<u8>> {
    let name = if name.contains('.') {
        name.to_owned()
    } else {
        format!("{name}.cfg")
    };
    if !is_safe(name.as_bytes()) {
        return None;
    }
    let beside = folder.and_then(|f| std::fs::read(f.join(&name)).ok());
    beside
        .or_else(|| vfs.read(format!("configs/{name}")))
        .or_else(|| vfs.read(&name))
}

fn wait(ui: &mut Ui, what: &str, of: &str) {
    let [w, h] = ui.size;
    let shot = format!("textures/levelshots/{of}.jpg");
    if !of.is_empty() {
        ui.cover(&shot, [0.0, 0.0, w, h], 0x505050ff);
    }
    let y = h * 0.5;
    let label = style(Face::Label, 20.0, SOFT).gap(3.0);
    let what = ui.t(what).to_uppercase();
    ui.text_center(label, [w / 2.0, y - 34.0], &what);
    ui.text_center(
        style(Face::Title, 52.0, WHITE),
        [w / 2.0, y + 14.0],
        &of.to_uppercase(),
    );
    ui.fill([w / 2.0 - 60.0, y + 56.0, 120.0, 3.0], ACCENT);
}

fn cursor(ui: &mut Ui, shell: &Shell, [x, y]: [f32; 2], from: usize) {
    let s = style(Face::Mono, 15.0, TEXT);
    let input = &shell.console.input;
    let before = input.get(from..shell.console.cursor()).unwrap_or_default();
    ui.text(s, [x, y], input.get(from..).unwrap_or_default());
    let pen = x + ui.width(s, before);
    ui.fill([pen, y - 9.0, 2.0, 18.0], ACCENT);
}

fn console(ui: &mut Ui, shell: &Shell) {
    let c = &shell.config;
    let [w, h] = ui.size;
    let high = h * c.number("scr_consize").clamp(0.2, 1.0);
    let dark = c.number("scr_conalpha").clamp(0.3, 1.0);
    ui.fill([0.0, 0.0, w, high], faded(0x08080aff, dark.max(0.75)));
    ui.fill([0.0, high, w, 2.0], ACCENT);
    let s = style(Face::Mono, 15.0, TEXT);
    let mut y = high - 24.0;
    ui.fill([0.0, high - 44.0, w, 44.0], faded(PANEL, 0.9));
    ui.text(s.color(ACCENT), [14.0, y], "]");
    cursor(ui, shell, [30.0, y], 0);
    y -= 34.0;
    let scroll = shell.console.scroll;
    if scroll > 0 {
        let text = format!("^ {scroll}");
        ui.text_right(s.color(FAINT), [w - 14.0, y], &text);
    }
    for line in shell.console.lines().rev().skip(scroll) {
        if y < 8.0 {
            break;
        }
        let mut x = 14.0;
        for (color, text) in runs(line, TEXT) {
            x = ui.text(s.color(color), [x, y], &text);
        }
        y -= 20.0;
    }
    let version = format!("QWNext {} Rust", qwcore::VERSION);
    ui.text_right(s.color(FAINT), [w - 14.0, high - 24.0], &version);
}

fn chat(ui: &mut Ui, shell: &Shell) {
    let team = shell.console.input.starts_with("say_team");
    let (name, from) = if team { ("Team", 9) } else { ("Say", 4) };
    let y = ui.size[1] - 190.0;
    let at = [20.0, y, 760.0, 40.0];
    ui.panel(at, 8.0, 0x0c0c10e8, ACCENT);
    let label = ui.t(name).to_uppercase();
    let s = style(Face::Label, 16.0, ACCENT).gap(1.5);
    let x = ui.text(s, [34.0, y + 20.0], &label);
    cursor(ui, shell, [x + 14.0, y + 20.0], from);
}
