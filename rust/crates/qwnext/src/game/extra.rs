//! What the commands and the screens ask of a game: its camera, places on the screen, the steps of our own player.

use qwcore::client::minimap::Shape;
use qwcore::client::race::{BACK, FORWARD, JUMP, LEFT, RIGHT, Step};
use qwcore::client::scene::{is_current, is_spectator};
use qwcore::client::shell::Play;
use qwcore::proto::info;
use qwcore::proto::text::readable;
use qwcore::world::collision::Physent;

use super::{Game, rule};

/// The eyes over the middle of the body.
pub const EYES: f32 = 22.0;
/// Of `fpd`: no fast turns up or down, and to the sides.
pub const NO_PITCH: i32 = 14;
pub const NO_YAW: i32 = 15;
/// What is further down than this is a hole: a jump goes 45 up.
const DEEP: f32 = 160.0;

impl Game {
    /// Where the camera is, or where it looks.
    pub fn camera(&self, place: bool) -> [f32; 3] {
        if place { self.eye } else { self.angles }
    }

    /// Puts the camera that flies there. False: we play, or see what another recorded.
    pub fn fly_to(&mut self, place: bool, to: [f32; 3]) -> bool {
        let p = self.source.parser();
        if self.source.is_ours() || self.is_demo() && !p.mvd {
            return false;
        }
        self.flying = true;
        self.speed = [0.0; 3];
        if place {
            self.eye = to;
        } else {
            self.angles = to;
        }
        true
    }

    /// What the server asks us not to do.
    pub fn forbids(&self, bit: i32) -> bool {
        rule(self.source.parser(), b"fpd") & 1 << bit != 0
    }

    /// Turns the view, where the server lets scripts do it.
    pub fn turn(&mut self, by: f32) -> bool {
        let allowed = !self.forbids(NO_YAW);
        if allowed {
            self.angles[1] = (self.angles[1] + by).rem_euclid(360.0);
        }
        allowed
    }

    /// Follows the first player with this in the name. False: nobody yet.
    pub fn watch_name(&mut self, name: &str) -> bool {
        let p = self.source.parser();
        let found = (0..p.players.len()).find(|&i| {
            let there = !p.players[i].userinfo.is_empty() && !is_spectator(p, i);
            there && readable(info::get(&p.players[i].userinfo, b"name")) == name
        });
        if found.is_some() {
            self.track = found;
            self.flying = false;
        }
        found.is_some()
    }

    /// A teammate is in front of us, whose nick is worth asking for.
    pub fn sees_mate(&self) -> bool {
        let p = self.source.parser();
        if !self.source.is_ours() || rule(p, b"teamplay") == 0 {
            return false;
        }
        let me = p.playernum;
        let team = |i: usize| info::get(&p.players[i].userinfo, b"team");
        let (s, c) = self.angles[1].to_radians().sin_cos();
        (0..p.players.len()).any(|i| {
            let there = i != me && is_current(p, i) && team(i) == team(me);
            let at = p.player_states[i].origin;
            let (x, y) = (at[0] - self.eye[0], at[1] - self.eye[1]);
            let far = x.hypot(y).max(1.0);
            there && far < 1500.0 && (x * c + y * s) / far > 0.9
        })
    }

    /// We play, are alive and see the map.
    pub fn plays(&self) -> bool {
        let p = self.source.parser();
        self.source.is_ours() && self.stage.is_some() && p.stats[0] > 0
    }

    /// Of our own player now, for the runs.
    pub fn step(&self, play: &Play) -> Step {
        let key = |name: &str, bit: u8| if play.holds(name) { bit } else { 0 };
        Step {
            t: 0.0,
            at: self.own.origin,
            velocity: self.own.velocity,
            yaw: self.angles[1],
            pitch: self.angles[0],
            keys: key("forward", FORWARD)
                | key("back", BACK)
                | key("moveleft", LEFT)
                | key("moveright", RIGHT)
                | key("jump", JUMP),
        }
    }

    /// How far down the floor is; `None`: a hole.
    pub fn floor(&self, at: [f32; 3]) -> Option<f32> {
        let Some(stage) = &self.stage else {
            return Some(0.0);
        };
        let down = [at[0], at[1], at[2] - DEEP];
        let hit = stage.hulls.trace_line(&[Physent::WORLD], at, down);
        (hit.fraction < 1.0).then_some((hit.fraction * DEEP - 2.0).max(0.0))
    }

    /// Nothing is between the eyes and a place.
    pub fn is_clear(&self, at: [f32; 3]) -> bool {
        self.stage.as_ref().is_none_or(|s| {
            let hit = s.hulls.trace_line(&[Physent::WORLD], self.eye, at);
            hit.fraction >= 1.0
        })
    }

    /// The map from above.
    pub fn shape(&self) -> Option<Shape> {
        self.stage.as_ref().map(|s| s.shape())
    }

    /// Where a place of the map is on a screen of this size; the third number is how deep it is.
    pub fn project(&self, [w, h]: [f32; 2], [x, y, z]: [f32; 3]) -> Option<[f32; 3]> {
        let lens = self.shown.camera.as_ref()?.matrix(w / h);
        let [a, b, _, d] = std::array::from_fn(|i| {
            lens[i] * x + lens[4 + i] * y + lens[8 + i] * z + lens[12 + i]
        });
        (d > 1.0).then(|| [(a / d + 1.0) * w / 2.0, (b / d + 1.0) * h / 2.0, d])
    }

    /// The clock of the lines over the game.
    pub fn clock(&self) -> f64 {
        self.source.now()
    }

    /// Looks through these eyes until told otherwise: a run that is seen again.
    pub fn look_from(&mut self, eyes: Option<([f32; 3], [f32; 3])>) {
        self.replay = eyes;
    }
}
