//! A game on a server, frame by frame: what was pressed goes out, what the server says becomes a scene. The window is not here,
//! so that `--picture` can join a server too.

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use qwcore::client::camera::Camera;
use qwcore::client::live::game::Eyes;
use qwcore::client::live::{NetTimes, Print, Session};
use qwcore::client::look::Look;
use qwcore::client::motion::{Motion, OwnView, Pose};
use qwcore::client::particles::Particles;
use qwcore::client::predict::movevars;
use qwcore::client::scene::{Entity, Light, Who, build, is_current, is_spectator};
use qwcore::client::script::from_bytes;
use qwcore::client::shell::Shell;
use qwcore::client::teamplay::read_places;
use qwcore::demo::DemoPlayer;
use qwcore::fs::Vfs;
use qwcore::net::mirror::{MIRRORS, MapFetch};
use qwcore::proto::consts::Usercmd;
use qwcore::proto::info;
use qwcore::proto::svc::{Parser, Sound as Heard};
use qwcore::proto::text::readable;
use qwcore::world::collision::Physent;
use qwcore::world::pmove::{Command, spectator_move};
use qwcore::world::texture::Palette;
use qwrender::{Draw, Frame, Overlay, Renderer};
use qwsound::{Ears, Sound};

use crate::Failure;
use crate::assets::{Loaded, Stage, load};
use crate::hud::{Hud, View};
use crate::predicted::{self, Predicted};
use crate::ui::Ui;

/// Packets read for one frame: more are left for the next.
const MOST_PACKETS: usize = 64;

/// Since the last frame.
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// Forward, right and up, at the speed asked for.
    pub walk: [i16; 3],
    /// 1 attack, 2 jump.
    pub buttons: u8,
    pub impulse: u8,
    /// Degrees down and left.
    pub turn: [f32; 2],
}

/// What the program lends to the game for a frame.
pub struct Tools<'a> {
    pub shell: &'a mut Shell,
    pub hud: &'a mut Hud,
    pub sound: &'a mut Sound,
    /// Something of the program is open over the game.
    pub menu: bool,
}

/// What was made of the last frame, to be drawn.
#[derive(Default)]
struct Shown {
    /// Gamma and contrast.
    light: [f32; 2],
    camera: Option<Camera>,
    draws: Vec<Draw>,
    lights: Vec<Light>,
    particles: Vec<([f32; 3], u8)>,
    watched: Option<usize>,
    inside: i32,
    names: Vec<(usize, [f32; 3])>,
}

/// Where the game comes from.
pub enum Source {
    Live(Box<Session>),
    Demo(Box<DemoPlayer>),
}

impl Source {
    fn parser(&self) -> &Parser {
        match self {
            Source::Live(s) => s.parser(),
            Source::Demo(d) => d.parser(),
        }
    }

    fn is_active(&self) -> bool {
        match self {
            Source::Live(s) => s.is_active(),
            Source::Demo(d) => d.is_active(),
        }
    }

    fn now(&self) -> f64 {
        match self {
            Source::Live(s) => s.now(),
            Source::Demo(d) => d.now(),
        }
    }

    fn take_prints(&mut self) -> Vec<Print> {
        match self {
            Source::Live(s) => s.take_prints(),
            Source::Demo(d) => d.take_prints(),
        }
    }

    fn net(&self) -> Option<NetTimes> {
        match self {
            Source::Live(s) => Some(s.net()),
            Source::Demo(_) => None,
        }
    }

    /// We play in it, and so we walk before the server says that we did.
    fn is_ours(&self) -> bool {
        matches!(self, Source::Live(s) if !s.parser().spectator)
    }
}

pub struct Game {
    source: Source,
    base: PathBuf,
    /// Takes effect on the next frame.
    pub look: Look,
    stage: Option<Stage>,
    coming: Option<JoinHandle<Result<Loaded, String>>>,
    /// The map that `stage` or `coming` is of, by the count of the server.
    map: Option<i32>,
    motion: Motion,
    own: OwnView,
    predicted: Predicted,
    particles: Particles,
    /// Where we look.
    angles: [f32; 3],
    turns: u64,
    buttons: u8,
    /// For a spectator: whose eyes, or the camera that flies.
    track: Option<usize>,
    flying: bool,
    eye: [f32; 3],
    speed: [f32; 3],
    /// Whom the server was last asked to send, on which map, and when.
    asked: Option<(i32, Option<usize>, f64)>,
    last: f64,
    shown: Shown,
    /// How many of the sounds the parser counted were looked at.
    sounds: u64,
    /// The jumps in time of the recording that were seen.
    seeks: u32,
    /// The map of a recording, when it was not here.
    fetch: Option<MapFetch>,
    fetched: Vec<u8>,
}

/// The next player after `from` that can be watched.
fn next_player(p: &Parser, from: Option<usize>) -> Option<usize> {
    let count = p.players.len();
    let first = from.map_or(0, |f| f + 1);
    (0..count).map(|i| (first + i) % count).find(|&i| {
        !p.players[i].userinfo.is_empty() && !is_spectator(p, i) && p.players[i].userid != 0
    })
}

fn rule(p: &Parser, key: &[u8]) -> i32 {
    let value = p.serverinfo.get(key).map(|v| readable(v));
    value.and_then(|v| v.parse().ok()).unwrap_or(0)
}

impl Game {
    pub fn new(source: Source, base: PathBuf, look: Look) -> Game {
        Game {
            source,
            base,
            look,
            stage: None,
            coming: None,
            map: None,
            motion: Motion::default(),
            own: OwnView::default(),
            predicted: Predicted::default(),
            particles: Particles::default(),
            angles: [0.0; 3],
            turns: 0,
            buttons: 0,
            track: None,
            flying: false,
            eye: [0.0; 3],
            speed: [0.0; 3],
            asked: None,
            last: 0.0,
            shown: Shown::default(),
            sounds: 0,
            seeks: 0,
            fetch: None,
            fetched: Vec::new(),
        }
    }

    pub fn command(&mut self, line: &str) {
        if let Source::Live(session) = &mut self.source {
            session.command(line);
        }
    }

    pub fn demo(&mut self) -> Option<&mut DemoPlayer> {
        match &mut self.source {
            Source::Demo(demo) => Some(demo),
            Source::Live(_) => None,
        }
    }

    pub fn is_demo(&self) -> bool {
        matches!(self.source, Source::Demo(_))
    }

    /// The game of a server, and not a recording of one.
    pub fn session(&mut self) -> Option<&mut Session> {
        match &mut self.source {
            Source::Live(session) => Some(session),
            Source::Demo(_) => None,
        }
    }

    /// The camera flies by itself: the mouse turns it.
    pub fn is_flying(&self) -> bool {
        self.flying
    }

    /// The file that is coming, and how much of it is here.
    pub fn download(&self) -> Option<String> {
        const MEGA: f64 = 1024.0 * 1024.0;
        let (name, received, total) = match (&self.source, &self.fetch) {
            (Source::Live(s), _) => {
                let d = s.download()?;
                (d.name, d.received, d.total)
            }
            (_, Some(f)) => (f.name().to_owned(), f.received(), f.total()),
            _ => return None,
        };
        let done = received as f64 / MEGA;
        Some(match total {
            Some(total) => format!("{name}  {done:.1} / {:.1} MB", total as f64 / MEGA),
            None => format!("{name}  {done:.1} MB"),
        })
    }

    pub fn parser(&self) -> &Parser {
        self.source.parser()
    }

    /// `maps/NAME.bsp`, once the server said it.
    pub fn map_name(&self) -> String {
        let map = self.parser().models.get(1).map(|m| readable(m));
        let map = map.unwrap_or_default();
        let map = map.strip_prefix("maps/").unwrap_or(&map);
        map.strip_suffix(".bsp").unwrap_or(map).to_owned()
    }

    pub fn center_view(&mut self) {
        self.angles[0] = 0.0;
    }

    /// A spectator watches the player of this name, number or `userid`; nothing: the next one, `off`: nobody.
    pub fn watch(&mut self, whom: &str) {
        let p = self.source.parser();
        if self.source.is_ours() || self.is_demo() && !p.mvd {
            return;
        }
        let found = match whom {
            "" | "next" => next_player(p, self.track),
            "off" => None,
            _ => (0..p.players.len()).find(|&i| {
                let player = &p.players[i];
                let name = readable(info::get(&player.userinfo, b"name"));
                name.eq_ignore_ascii_case(whom) || player.userid.to_string() == whom
            }),
        };
        self.flying = found.is_none();
        self.track = found.or(self.track);
    }

    pub fn leave(self) {
        if let Source::Live(session) = self.source {
            session.leave();
        }
    }

    /// The map is here and drawn.
    pub fn is_shown(&self) -> bool {
        self.stage.is_some()
    }

    /// Sends, receives, and makes the scene of this frame.
    pub fn advance(
        &mut self,
        input: &Input,
        past: f64,
        tools: &mut Tools<'_>,
        r: &mut Renderer,
    ) -> Result<(), Failure> {
        self.talk(input, past, tools)?;
        self.load(tools, r)?;
        let now = self.source.now();
        let past = (now - self.last).clamp(0.0, 0.1);
        self.last = now;
        self.tell(tools.shell);
        if self.stage.is_none() || !self.source.is_active() {
            self.shown = Shown::default();
            return Ok(());
        }
        self.choose(input, now);
        self.show(input, now, past as f32, tools, r)
    }

    /// What the commands and the names in the texts (`$mapname`) want to know.
    fn tell(&self, shell: &mut Shell) {
        let p = self.source.parser();
        shell.state.stats = p.stats;
        shell.state.connected = self.source.is_active();
        shell.state.spectator = p.spectator;
        shell.state.deathmatch = rule(p, b"deathmatch");
        shell.facts.insert("mapname", self.map_name());
        if let Some(net) = self.source.net() {
            let ping = net.average.as_millis();
            shell.facts.insert("ping", ping.to_string());
        }
    }

    /// Everything over the game. The renderer gets it with [`Game::draw`].
    pub fn overlay(&self, ui: &mut Ui, tools: &mut Tools<'_>, palette: &Palette) {
        let p = self.source.parser();
        let Some(camera) = &self.shown.camera else {
            return;
        };
        let [w, h] = ui.size;
        let lens = camera.matrix(w / h);
        let on_screen = |[x, y, z]: [f32; 3]| {
            let [a, b, _, d] = std::array::from_fn(|i| {
                lens[i] * x + lens[4 + i] * y + lens[8 + i] * z + lens[12 + i]
            });
            (d > 1.0).then(|| [(a / d + 1.0) * w / 2.0, (b / d + 1.0) * h / 2.0])
        };
        let names = self.shown.names.iter();
        let names: Vec<_> = names
            .filter_map(|&(slot, at)| Some((slot, on_screen(at)?)))
            .collect();
        let me = self.shown.watched.unwrap_or(p.playernum);
        let velocity = if !self.source.is_ours() {
            p.player_states[me].velocity
        } else {
            self.own.velocity
        };
        let Shell { config, team, .. } = &*tools.shell;
        let view = View {
            now: self.source.now(),
            config,
            palette,
            scores: tools.shell.play.scores,
            watched: self.shown.watched,
            inside: self.shown.inside,
            speed: velocity[0].hypot(velocity[1]),
            net: self.source.net(),
            names: &names,
            place: &|at| team.place_name(config, at),
        };
        tools.hud.draw(ui, p, &view);
    }

    pub fn draw(&self, r: &mut Renderer, overlay: &Overlay) -> Result<(), Failure> {
        let Shown {
            light,
            draws,
            lights,
            particles,
            ..
        } = &self.shown;
        r.draw(&Frame {
            camera: self.shown.camera,
            draws,
            lights,
            particles,
            overlay,
            gamma: light[0],
            contrast: light[1],
        })?;
        Ok(())
    }

    /// Our move, and the packets that came.
    fn talk(&mut self, input: &Input, past: f64, tools: &mut Tools<'_>) -> Result<(), Failure> {
        let p = self.source.parser();
        if p.set_angle_count != self.turns {
            self.turns = p.set_angle_count;
            self.angles = p.set_angles;
        }
        self.angles[0] = (self.angles[0] + input.turn[0]).clamp(-70.0, 80.0);
        self.angles[1] = (self.angles[1] + input.turn[1]).rem_euclid(360.0);
        let playing = !p.spectator;
        match &mut self.source {
            Source::Demo(demo) => {
                demo.watch(self.shown.watched);
                demo.advance(past)?;
                if demo.seeks() != self.seeks {
                    self.seeks = demo.seeks();
                    self.motion = Motion::default();
                    self.particles = Particles::default();
                    self.sounds = demo.parser().sound_event_count;
                    self.last = demo.now();
                    tools.sound.skip(demo.parser());
                    *tools.hud = Hud::default();
                }
            }
            Source::Live(session) => {
                session.hold(Usercmd {
                    angles: self.angles,
                    forward: input.walk[0],
                    side: input.walk[1],
                    up: input.walk[2],
                    buttons: if playing { input.buttons } else { 0 },
                    impulse: if playing { input.impulse } else { 0 },
                });
                // a step sends at most one move: at few frames a second two may be due
                let mut quiet = 0;
                for _ in 0..MOST_PACKETS {
                    quiet += u32::from(!session.step(Duration::ZERO)?);
                    if quiet == 2 {
                        break;
                    }
                }
            }
        }
        let now = self.source.now();
        let Tools {
            shell, hud, sound, ..
        } = tools;
        for print in self.source.take_prints() {
            shell.console.print(print.raw.trim_end_matches('\n'));
            hud.print(&print, self.source.parser(), &shell.config, now);
            if print.level == 3 {
                sound.play_local("misc/talk.wav");
            }
        }
        let Source::Live(session) = &mut self.source else {
            return Ok(());
        };
        for (name, text) in session.take_aliases() {
            let name = from_bytes(&name).to_ascii_lowercase();
            shell.server_aliases.insert(name, from_bytes(&text));
        }
        for event in session.take_events() {
            shell.event(&from_bytes(&event));
        }
        for line in session.take_log() {
            if shell.config.is_on("developer") {
                let line = format!("[{:.3}] {} {}", line.time, line.topic, line.text);
                shell.console.print(&line);
            }
        }
        Ok(())
    }

    /// A new map is read in a thread of its own, so that the session goes on.
    fn load(&mut self, tools: &mut Tools<'_>, r: &mut Renderer) -> Result<(), Failure> {
        let p = self.source.parser();
        if let Some(done) = self.fetch.as_mut().and_then(MapFetch::poll) {
            self.fetch = None;
            done?;
        }
        if self.fetch.is_some() {
            return Ok(());
        }
        // a server that lacks the map here is asked for it by the session; a recording has nobody to ask
        if self.is_demo() && self.source.is_active() && self.map != Some(p.servercount) {
            let map = p.models.get(1).cloned().unwrap_or_default();
            if Vfs::new(&self.base, &p.gamedir).read(&map).is_none() && self.fetched != map {
                let mirrors = MIRRORS.map(str::to_owned).to_vec();
                self.fetch = Some(MapFetch::start(self.base.clone(), &map, mirrors)?);
                self.fetched = map;
                return Ok(());
            }
        }
        if self.source.is_active() && self.map != Some(p.servercount) && self.coming.is_none() {
            self.map = Some(p.servercount);
            self.stage = None;
            let map = p.models.get(1).cloned().ok_or("the server named no map")?;
            let mut names = p.models.get(2..).unwrap_or_default().to_vec();
            let vwep = p.vwep.clone();
            names.push(b"progs/s_explod.spr".to_vec());
            let (base, game) = (self.base.clone(), p.gamedir.clone());
            let sounds = tools.sound.new_map(p);
            let file = format!("locs/{}.loc", self.map_name());
            let places = Vfs::new(&self.base, &game).read(file);
            tools.shell.team.places = places.map(|f| read_places(&f)).unwrap_or_default();
            let look = self.look.clone();
            let work = move || {
                let vfs = Vfs::new(base, &game);
                sounds.read(&vfs);
                load(vfs, &map, &names, &vwep, &look)
            };
            self.coming = Some(std::thread::spawn(work));
        }
        if let Some(coming) = self.coming.take_if(|c| c.is_finished()) {
            let loaded = coming.join().map_err(|_| "the map could not be read")??;
            let stage = Stage::new(loaded, r)?;
            (self.eye, self.angles) = if !self.source.is_ours() {
                stage.spawn()
            } else {
                (self.eye, self.angles)
            };
            // it may have changed again while this one was read
            if self.map == Some(self.source.parser().servercount) {
                self.stage = Some(stage);
                self.motion = Motion::default();
                self.own = OwnView::default();
                self.particles = Particles::default();
            }
        }
        Ok(())
    }

    /// Whom a spectator watches (`Cam_Lock`): the server sends what that player has and sees.
    fn choose(&mut self, input: &Input, now: f64) {
        let pressed = input.buttons & !self.buttons;
        self.buttons = input.buttons;
        let p = self.source.parser();
        if self.source.is_ours() {
            self.track = None;
            return;
        }
        if self.is_demo() && !p.mvd {
            // recorded by one who saw only this
            self.track = Some(p.playernum);
            return;
        }
        let gone = |slot: usize| p.players[slot].userinfo.is_empty() || is_spectator(p, slot);
        if pressed & 2 != 0 {
            self.flying = !self.flying;
        }
        if self.track.is_none_or(gone) || pressed & 1 != 0 {
            self.track = next_player(p, self.track);
            self.flying &= pressed & 1 == 0;
        }
        let whom = self.track.filter(|_| !self.flying);
        // it refuses whoever is still loading the map, and then sends nothing of the player
        let silent = whom.is_some() && p.stats[0] == 0 && p.stats[15] == 0;
        let known = self.asked.is_some_and(|(map, slot, at)| {
            (map, slot) == (p.servercount, whom) && !(silent && now - at >= 1.0)
        });
        let theirs = whom.filter(|&w| is_current(p, w));
        let theirs = theirs.map(|w| p.player_states[w].origin);
        let place = theirs.or(whom.is_none().then_some(self.eye));
        let line = whom.map_or("ptrack".to_owned(), |w| format!("ptrack {w}"));
        if !known {
            self.asked = Some((p.servercount, whom, now));
            self.command(&line);
        }
        if let Source::Live(session) = &mut self.source {
            session.stand(place);
        }
    }

    fn show(
        &mut self,
        input: &Input,
        now: f64,
        past: f32,
        tools: &mut Tools<'_>,
        r: &mut Renderer,
    ) -> Result<(), Failure> {
        let Some(stage) = &mut self.stage else {
            return Ok(());
        };
        let config = &tools.shell.config;
        self.predicted
            .settle(config, &mut self.motion, &mut self.own);
        let p = self.source.parser();
        let look = self.look.allowed(p);
        r.set_look(&look);
        let playing = self.source.is_ours();
        self.motion.frame(p, now, playing, Some(&stage.hulls));
        let me = p.playernum;
        let mut track = self.track.filter(|_| !self.flying);
        if let Source::Live(session) = &self.source
            && playing
            && is_current(p, me)
        {
            let since = session.since_move().as_secs_f32() * 1000.0;
            let pending = session.pending();
            self.own
                .frame(p, &stage.hulls, &pending, since, &self.motion);
            let at = Pose {
                origin: self.own.origin,
                angles: self.angles,
            };
            self.motion.place(me, at);
            track = Some(me);
        }
        let mut view = Default::default();
        if let Source::Live(session) = &mut self.source {
            let eyes = Eyes {
                origin: if playing { self.own.origin } else { self.eye },
                velocity: self.own.velocity,
                onground: playing && self.own.onground,
                angles: self.angles,
                track,
                size: r.size().map(|n| n as f32),
                in_game: !tools.menu,
            };
            let (motion, own) = (&mut self.motion, &mut self.own);
            view = self.predicted.show(session, config, motion, own, eyes);
        }
        let p = self.source.parser();
        let hulls = Some(&stage.hulls);
        let mut scene = build(p, &self.motion, track, hulls, &stage.vwep, &look);
        predicted::add(&view, &mut scene, &look, &mut self.particles, now);
        let mut angles = self.angles;
        if p.intermission {
            (self.eye, angles) = (p.intermission_origin, p.intermission_angles);
        } else if let Some(whose) = scene.tracked {
            (self.eye, angles) = (scene.eye, scene.angles);
            if !playing {
                self.angles = angles; // the camera that flies goes on from there
            }
            if playing && view.drawn && view.turned {
                angles = view.angles;
            }
            let (weapon, frame) = match view.weapon {
                Some((weapon, frame)) => (weapon, frame),
                None => (p.stats[2], p.player_states[whose].weaponframe),
            };
            let weapon = usize::try_from(weapon).ok();
            let weapon = weapon.and_then(|w| p.models.get(w));
            if let Some(model) =
                weapon.filter(|_| p.stats[0] > 0 && (!view.drawn || view.engine_weapon))
            {
                scene.entities.push(Entity {
                    who: Who::Hand,
                    model: model.clone(),
                    frame,
                    origin: self.eye,
                    angles: [-angles[0], angles[1], angles[2]],
                    ..Default::default()
                });
            }
            predicted::hands(&view, &mut scene, self.eye, angles);
        } else if !playing && track.is_none() {
            let command = Command {
                angles,
                forward: input.walk[0].into(),
                side: input.walk[1].into(),
                up: input.walk[2].into(),
                buttons: 0,
                msec: past * 1000.0,
            };
            spectator_move(&movevars(p), &command, &mut self.eye, &mut self.speed);
        }
        // the pickups among them are how the teammates' messages know what was taken
        let seen = self.sounds;
        let new = (p.sound_event_count - self.sounds).min(p.sound_events.len() as u64);
        self.sounds = p.sound_event_count;
        let new = p.sound_events.range(p.sound_events.len() - new as usize..);
        let heard: Vec<Vec<u8>> = new
            .filter_map(|e| match e.sound {
                Heard::Listed(number) if e.entity == me as i32 + 1 => p.sounds.get(number).cloned(),
                _ => None,
            })
            .collect();
        let ears = Ears {
            origin: self.eye,
            angles,
            own: scene.tracked,
        };
        if let Source::Live(session) = &mut self.source
            && session.has_game()
        {
            self.predicted
                .sounds(session, seen, tools.sound, stage.files());
        }
        let p = self.source.parser();
        tools.sound.frame(p, Some(&stage.hulls), &ears, now);
        stage.light(&p.lightstyles, now, &look, r);
        self.particles.frame(p, now, &look);
        let draws = stage.resolve(&mut scene, now, &look, &mut self.particles, r)?;
        let watched = scene.tracked.filter(|_| !playing);
        let shell = &mut *tools.shell;
        shell.state.in_water = playing && self.own.waterlevel >= 2;
        if playing {
            let own = self.motion.player(me, &p.player_states[me]).origin;
            let events = shell.team.frame(
                &shell.config,
                p,
                &scene,
                own,
                angles,
                &stage.hulls,
                &heard,
                now,
            );
            for event in events {
                shell.event(event);
            }
        }
        let mode = shell.config.int("scr_autoid");
        let team = |i: usize| info::get(&p.players[i].userinfo, b"team");
        let named = scene.entities.iter().filter_map(|e| {
            let Who::Player(slot) = e.who else {
                return None;
            };
            let mate = rule(p, b"teamplay") != 0 && team(slot) == team(me);
            let wanted = mode > 0 && (mate || p.spectator);
            let mut at = e.origin;
            at[2] += 42.0;
            // a wall between hides the name
            let clear = stage
                .hulls
                .trace_line(&[Physent::WORLD], self.eye, at)
                .fraction
                >= 1.0;
            (wanted && clear && Some(slot) != scene.tracked).then_some((slot, at))
        });
        let live = self.particles.live().iter();
        self.shown = Shown {
            names: named.collect(),
            particles: live.map(|p| (p.at, p.color)).collect(),
            camera: Some(Camera {
                origin: self.eye,
                angles,
                fov: shell.fov(),
                time: now,
            }),
            light: [look.gamma, look.contrast],
            draws,
            lights: scene.lights,
            watched,
            inside: stage.hulls.world_contents(self.eye),
        };
        Ok(())
    }
}
