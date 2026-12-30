//! A game on a server, frame by frame: what was pressed goes out, what the server says is drawn. The window is not here, so that
//! `--picture` can join a server too.

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use qwcore::client::camera::Camera;
use qwcore::client::live::Session;
use qwcore::client::motion::{Motion, OwnView, Pose};
use qwcore::client::particles::Particles;
use qwcore::client::predict::movevars;
use qwcore::client::scene::{Entity, Who, build, is_current, is_spectator};
use qwcore::fs::Vfs;
use qwcore::proto::consts::Usercmd;
use qwcore::proto::svc::Parser;
use qwcore::proto::text::readable;
use qwcore::world::pmove::{Command, spectator_move};
use qwrender::{Frame, Overlay, Renderer};
use qwsound::{Ears, Sound};

use crate::Failure;
use crate::assets::{Loaded, Stage, load};
use crate::hud::{Hud, View};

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
    pub scores: bool,
    /// The line being written.
    pub chat: Option<String>,
}

pub struct Game {
    session: Session,
    base: PathBuf,
    fov: f32,
    gamma: f32,
    hud: Hud,
    stage: Option<Stage>,
    coming: Option<JoinHandle<Result<Loaded, String>>>,
    /// The map that `stage` or `coming` is of, by the count of the server.
    map: Option<i32>,
    motion: Motion,
    own: OwnView,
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
    overlay: Overlay,
    pub sound: Sound,
}

/// The next player after `from` that can be watched.
fn next_player(p: &Parser, from: Option<usize>) -> Option<usize> {
    let count = p.players.len();
    let first = from.map_or(0, |f| f + 1);
    (0..count).map(|i| (first + i) % count).find(|&i| {
        !p.players[i].userinfo.is_empty() && !is_spectator(p, i) && p.players[i].userid != 0
    })
}

impl Game {
    pub fn new(
        session: Session,
        base: PathBuf,
        fov: f32,
        gamma: f32,
        r: &mut Renderer,
    ) -> Result<Game, Failure> {
        Ok(Game {
            session,
            hud: Hud::new(&Vfs::new(&base, b""), r)?,
            base,
            fov,
            gamma,
            stage: None,
            coming: None,
            map: None,
            motion: Motion::default(),
            own: OwnView::default(),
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
            overlay: Overlay::default(),
            sound: Sound::new(0.7),
        })
    }

    /// A line for the server; `/` before it is a command such as `/ready`, else it is said.
    pub fn say(&mut self, line: &str) {
        match line.strip_prefix('/') {
            Some(command) => self.session.command(command),
            // it would end the text
            None => self
                .session
                .command(&format!("say \"{}\"", line.replace('"', "'"))),
        }
    }

    pub fn leave(self) {
        self.session.leave();
    }

    /// The map is here and drawn.
    pub fn is_shown(&self) -> bool {
        self.stage.is_some()
    }

    pub fn frame(&mut self, input: &Input, r: &mut Renderer) -> Result<(), Failure> {
        self.talk(input)?;
        self.load(r)?;
        let now = self.session.now();
        let past = (now - self.last).clamp(0.0, 0.1);
        self.last = now;
        if self.stage.is_none() || !self.session.is_active() {
            let p = self.session.parser();
            let map = p.models.get(1).map(|m| readable(m)).unwrap_or_default();
            let message = if map.is_empty() {
                "connecting".to_owned()
            } else {
                format!("loading {map}")
            };
            let view = View {
                now,
                message: Some(&message),
                ..Default::default()
            };
            self.hud.draw(&mut self.overlay, p, &view, r.size());
            r.draw(&Frame {
                camera: None,
                draws: &[],
                lights: &[],
                particles: &[],
                overlay: &self.overlay,
                gamma: 1.0,
                contrast: 1.0,
            })?;
            return Ok(());
        }
        self.choose(input, now);
        self.show(input, now, past as f32, r)
    }

    /// Our move, and the packets that came.
    fn talk(&mut self, input: &Input) -> Result<(), Failure> {
        let p = self.session.parser();
        if p.set_angle_count != self.turns {
            self.turns = p.set_angle_count;
            self.angles = p.set_angles;
        }
        self.angles[0] = (self.angles[0] + input.turn[0]).clamp(-70.0, 80.0);
        self.angles[1] = (self.angles[1] + input.turn[1]).rem_euclid(360.0);
        let playing = !p.spectator;
        self.session.hold(Usercmd {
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
            quiet += u32::from(!self.session.step(Duration::ZERO)?);
            if quiet == 2 {
                break;
            }
        }
        let now = self.session.now();
        for print in self.session.take_prints() {
            println!("{}", print.text);
            self.hud.print(&print.text, now);
            if print.level == 3 {
                self.sound.play_local("misc/talk.wav");
            }
        }
        for line in self.session.take_log() {
            println!("[{:8.3}] {:<7} {}", line.time, line.topic, line.text);
        }
        Ok(())
    }

    /// A new map is read in a thread of its own, so that the session goes on.
    fn load(&mut self, r: &mut Renderer) -> Result<(), Failure> {
        let p = self.session.parser();
        if self.session.is_active() && self.map != Some(p.servercount) && self.coming.is_none() {
            self.map = Some(p.servercount);
            self.stage = None;
            let map = p.models.get(1).cloned().ok_or("the server named no map")?;
            let mut names = p.models.get(2..).unwrap_or_default().to_vec();
            let vwep = p.vwep.clone();
            names.push(b"progs/s_explod.spr".to_vec());
            let (base, game) = (self.base.clone(), p.gamedir.clone());
            let sounds = self.sound.new_map(p);
            let work = move || {
                let vfs = Vfs::new(base, &game);
                sounds.read(&vfs);
                load(vfs, &map, &names, &vwep, true)
            };
            self.coming = Some(std::thread::spawn(work));
        }
        if let Some(coming) = self.coming.take_if(|c| c.is_finished()) {
            let loaded = coming.join().map_err(|_| "the map could not be read")??;
            let stage = Stage::new(loaded, r)?;
            (self.eye, self.angles) = if self.session.parser().spectator {
                stage.spawn()
            } else {
                (self.eye, self.angles)
            };
            // it may have changed again while this one was read
            if self.map == Some(self.session.parser().servercount) {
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
        let p = self.session.parser();
        if !p.spectator {
            self.track = None;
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
            self.session.command(&line);
        }
        self.session.stand(place);
    }

    fn show(
        &mut self,
        input: &Input,
        now: f64,
        past: f32,
        r: &mut Renderer,
    ) -> Result<(), Failure> {
        let Some(stage) = &mut self.stage else {
            return Ok(());
        };
        let p = self.session.parser();
        let playing = !p.spectator;
        self.motion.frame(p, now, playing, Some(&stage.hulls));
        let me = p.playernum;
        let mut track = self.track.filter(|_| !self.flying);
        if playing && is_current(p, me) {
            let since = self.session.since_move().as_secs_f32() * 1000.0;
            let pending = self.session.pending();
            self.own
                .frame(p, &stage.hulls, &pending, since, &self.motion);
            let at = Pose {
                origin: self.own.origin,
                angles: self.angles,
            };
            self.motion.place(me, at);
            track = Some(me);
        }
        let mut scene = build(p, &self.motion, track, Some(&stage.hulls), &stage.vwep);
        let mut angles = self.angles;
        if p.intermission {
            (self.eye, angles) = (p.intermission_origin, p.intermission_angles);
        } else if let Some(whose) = scene.tracked {
            (self.eye, angles) = (scene.eye, scene.angles);
            if !playing {
                self.angles = angles; // the camera that flies goes on from there
            }
            let weapon = usize::try_from(p.stats[2]).ok();
            let weapon = weapon.and_then(|w| p.models.get(w));
            if let Some(model) = weapon.filter(|_| p.stats[0] > 0) {
                scene.entities.push(Entity {
                    who: Who::Hand,
                    model: model.clone(),
                    frame: p.player_states[whose].weaponframe,
                    origin: self.eye,
                    angles: [-angles[0], angles[1], angles[2]],
                    ..Default::default()
                });
            }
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
        let ears = Ears {
            origin: self.eye,
            angles,
            own: scene.tracked,
        };
        self.sound.frame(p, Some(&stage.hulls), &ears, now);
        stage.light(&p.lightstyles, now, r);
        self.particles.frame(p, now);
        let draws = stage.resolve(&mut scene, now, Some(p), &mut self.particles, r)?;
        let view = View {
            now,
            scores: input.scores,
            chat: input.chat.as_deref(),
            watched: scene.tracked.filter(|_| !playing),
            inside: stage.hulls.world_contents(self.eye),
            message: None,
        };
        self.hud.draw(&mut self.overlay, p, &view, r.size());
        let live = self.particles.live().iter();
        let particles: Vec<_> = live.map(|p| (p.at, p.color)).collect();
        r.draw(&Frame {
            camera: Some(Camera {
                origin: self.eye,
                angles,
                fov: self.fov,
                time: now,
            }),
            draws: &draws,
            lights: &scene.lights,
            particles: &particles,
            overlay: &self.overlay,
            gamma: self.gamma,
            contrast: 1.0,
        })?;
        Ok(())
    }
}
