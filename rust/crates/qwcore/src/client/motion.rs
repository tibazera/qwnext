//! What the screen shows between packets. A server says where things are 20 to 77 times a second and the screen changes
//! hundreds: [`Motion`] gives every player and entity a place on every frame, and [`OwnView`] our own player, ahead of the
//! server instead of behind it. See `docs/modulos/client.md`, "Movimento".

use super::config::Config;
use super::predict::{Pending, Predictor, Solids, command, movevars, slot, solids, state};
use super::scene::{is_current, newest_players};
use crate::proto::consts::*;
use crate::proto::svc::{PF_DEAD, PF_SOLID, Parser, PlayerState};
use crate::world::Vec3;
use crate::world::collision::{Collision, Physent, Shape};
use crate::world::pmove::{State, player_move};

/// Seconds for a correction to shrink to a third.
const FADE: f64 = 0.04;
/// When nothing comes, things stop after this long.
const MAX_AHEAD: f64 = 0.1;
/// Farther and faster than any move: a teleporter.
const SNAP: f32 = 64.0;
const SNAP_SPEED: f64 = 3000.0;

fn fade(age: f64) -> f32 {
    (-age / FADE).exp() as f32
}

/// How far ahead of the news the other players are drawn while playing, and how the error of that is taken back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ahead {
    /// `cl_predict_players`; off: they are a packet late too.
    pub players: bool,
    /// `cl_predict_half`: only half of the way.
    pub half: bool,
    /// `cl_predict_scale`: less of it for who is slower than a run.
    pub scale: bool,
    /// `cl_predict_lerp`: 0 at once, 1 evenly, 2 fast and then slowly.
    pub lerp: i32,
    /// `_cl_predict_lerp_time`, in seconds.
    pub lerp_time: f64,
    /// `cl_nolerp`: everything just where the newest packet has it.
    pub raw: bool,
}

impl Default for Ahead {
    fn default() -> Self {
        Ahead {
            players: true,
            half: false,
            scale: false,
            lerp: 2,
            lerp_time: FADE,
            raw: false,
        }
    }
}

impl Ahead {
    pub fn of(c: &Config) -> Ahead {
        Ahead {
            players: c.is_on("cl_predict_players"),
            half: c.is_on("cl_predict_half"),
            scale: c.is_on("cl_predict_scale"),
            lerp: c.int("cl_predict_lerp"),
            lerp_time: f64::from(c.number("_cl_predict_lerp_time")) / 1000.0,
            raw: c.is_on("cl_nolerp"),
        }
    }

    fn fade(&self, age: f64) -> f32 {
        match self.lerp {
            _ if self.lerp_time <= 0.0 => 0.0,
            0 => 0.0,
            1 => (1.0 - age / self.lerp_time).max(0.0) as f32,
            _ => (-age / self.lerp_time).exp() as f32,
        }
    }
}

/// The short way round.
fn turn(to: f32, from: f32) -> f32 {
    let d = (to - from) % 360.0;
    d - 360.0 * (d / 360.0).round()
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn length(v: Vec3) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub origin: Vec3,
    pub angles: Vec3,
}

#[derive(Clone, Copy, Debug, Default)]
struct Track {
    /// The packet that last had it, by our count; 0 = none.
    packet: u32,
    /// Samples in a row.
    seen: u32,
    model: i32,
    /// When the sample was taken, on the clock of the server and on ours.
    stamp: f64,
    time: f64,
    /// How long before now it is drawn; below 0 = ahead.
    late: f64,
    at: Pose,
    velocity: Vec3,
    spin: Vec3,
    /// It moves as it did a packet ago: worth guessing ahead.
    steady: bool,
    /// Of a player ahead: seconds to the first point of the path, and from there to the second.
    path: Option<(f32, [Vec3; 2])>,
    /// Shown minus computed when the newest packet came.
    error: Pose,
}

/// Where a sample comes from.
struct Sample<'a> {
    model: i32,
    stamp: f64,
    shift: f64,
    late: f64,
    at: Pose,
    /// A player to move ahead by his own keys, and the map he moves in.
    guess: Option<(&'a PlayerState, Option<&'a Collision>)>,
}

#[derive(Clone, Debug)]
pub struct Motion {
    /// The players by slot, then the entities by number.
    tracks: Vec<Track>,
    packets: u32,
    sequence: i32,
    servercount: i32,
    own: Option<(usize, Pose)>,
    now: f64,
    /// The frame that took the newest packet.
    taken: f64,
    /// [`Parser::now`] of that packet, and the same without the jitter of the network.
    arrival: f64,
    packet: f64,
    /// Our clock minus the server's.
    offset: f64,
    /// Seconds between packets.
    step: f64,
    /// The other players are guessed ahead.
    guesses: bool,
    pub ahead: Ahead,
    /// What a module of the server moves itself: no packet has it, and players stand on it.
    pub lifts: Vec<Physent>,
}

impl Default for Motion {
    fn default() -> Self {
        Motion {
            tracks: Vec::new(),
            packets: 0,
            sequence: 0,
            servercount: 0,
            own: None,
            now: 0.0,
            taken: 0.0,
            arrival: -1.0,
            packet: 0.0,
            offset: 0.0,
            step: 0.013,
            guesses: false,
            ahead: Ahead::default(),
            lifts: Vec::new(),
        }
    }
}

impl Motion {
    pub fn now(&self) -> f64 {
        self.now
    }

    /// Once per frame. `now` is on the clock of [`Parser::now`] and moves on every frame. With `playing`, the other players
    /// are drawn a little ahead of the newest packet, where the server takes them to be when it judges our shots; else
    /// everything is a packet late, and nothing is guessed.
    pub fn frame(&mut self, p: &Parser, now: f64, playing: bool, map: Option<&Collision>) {
        if p.servercount != self.servercount || now < self.now || now - self.now > 1.0 {
            *self = Motion {
                servercount: p.servercount,
                ahead: self.ahead,
                lifts: std::mem::take(&mut self.lifts),
                ..Default::default()
            };
        }
        self.now = now;
        self.own = None;
        self.guesses = playing && self.ahead.players;
        let players = newest_players(p);
        let newest = players.max(p.valid_sequence);
        // a packet with only text or sounds says nothing here
        if newest != self.sequence {
            self.take(p, newest, players, playing, map);
        }
    }

    fn take(
        &mut self,
        p: &Parser,
        newest: i32,
        players: i32,
        playing: bool,
        map: Option<&Collision>,
    ) {
        let old_fades = [self.fade_of(0), self.fade_of(MAX_CLIENTS)];
        // When the packet was due: one every step, pulled a little towards each arrival. Taken as they come, the jitter of the
        // network would look like things speeding up and slowing down.
        // The records of an MVD have the clock of the server on them, and our numbers.
        let gap = if p.mvd {
            1.0
        } else {
            f64::from((newest - self.sequence).max(1))
        };
        let due = self.packet + self.step * gap;
        self.packet = if self.packets == 0 || p.mvd || (p.now - due).abs() > 0.1 {
            p.now
        } else {
            due + (p.now - due) * 0.1
        };
        if self.packets != 0 && p.now - self.arrival < 0.25 {
            let pull = if p.mvd { 0.3 } else { 0.05 };
            self.step += ((p.now - self.arrival) / gap - self.step) * pull;
        }
        self.step = self.step.clamp(0.002, 0.1);
        // Entities only move when the server runs its physics, which is not once per packet; it says when that was.
        let (mut stamp, mut shift) = (self.packet, 0.0);
        if !p.mvd && p.ext.fte & FTE_ACCURATE_TIMINGS != 0 && p.stats[STAT_TIME] > 0 {
            stamp = f64::from(p.stats[STAT_TIME]) * 0.001;
            let off = self.packet - stamp;
            self.offset = if (off - self.offset).abs() > 0.25 {
                off
            } else {
                self.offset + (off - self.offset) * 0.1
            };
            shift = self.offset;
        }
        self.packets += 1;
        self.sequence = newest;
        self.arrival = p.now;
        self.taken = self.now;

        // MVDSV puts the others 1/77 s after the newest packet we had when we shot, 20 ms with a ping from 20 ms up. That
        // packet is half an interval old on average.
        let near = p.players[p.playernum].ping < 20;
        let maxspeed = movevars(p).maxspeed;
        let ahead = if near { 1.0 / 77.0 } else { 0.02 } - self.step / 2.0;
        let mut blocks = None;
        for (j, s) in p.player_states.iter().enumerate() {
            if s.sequence == 0 || s.sequence != players {
                continue;
            }
            let guess = self.guesses && j != p.playernum;
            // Only the lead gets shorter: with less of the time since the packet too, they would tremble at every packet.
            let mut lead = ahead;
            if lead > 0.0 && self.ahead.half {
                lead *= 0.5;
            }
            if lead > 0.0 && self.ahead.scale && maxspeed > 0.0 {
                let speed: f32 = s.velocity.iter().map(|v| v.abs()).sum();
                lead *= f64::from((speed / maxspeed).min(1.0));
            }
            let sample = Sample {
                model: 0,
                // how long before this packet the server ran the last command of that player
                stamp: self.packet - f64::from(s.msec) * 0.001,
                shift: 0.0,
                late: if guess { -lead } else { self.step },
                at: Pose {
                    origin: s.origin,
                    angles: s.viewangles,
                },
                guess: guess.then_some((s, map)),
            };
            self.sample(p, j, sample, old_fades[0], &mut blocks);
        }
        let plain = p.frames[slot(p.valid_sequence)].entities.iter();
        let plain = plain
            .filter(|_| p.valid_sequence != 0)
            .map(|e| (e.number, e.modelindex, e.origin, e.angles));
        let replaced = p
            .rd_entities
            .iter()
            .filter(|e| p.rd_valid && e.number > MAX_CLIENTS);
        let replaced = replaced.map(|e| (e.number, e.modelindex, e.origin, e.angles));
        for (number, model, origin, angles) in plain.chain(replaced) {
            let name = usize::try_from(model).ok().and_then(|m| p.models.get(m));
            // a door or a lift stops at once: guessed ahead it would bounce
            let brush = name.is_some_and(|n| n.first() == Some(&b'*'));
            let sample = Sample {
                model,
                stamp,
                shift,
                late: if playing && !brush { 0.0 } else { self.step },
                at: Pose { origin, angles },
                guess: None,
            };
            let index = MAX_CLIENTS + number;
            self.sample(p, index, sample, old_fades[1], &mut blocks);
        }
    }

    fn sample(
        &mut self,
        p: &Parser,
        index: usize,
        s: Sample<'_>,
        old_fade: f32,
        blocks: &mut Option<Solids>,
    ) {
        if index >= self.tracks.len() {
            self.tracks.resize(index + 1, Track::default());
        }
        let mut t = self.tracks[index];
        let dt = s.stamp - t.stamp;
        let moved = sub(s.at.origin, t.at.origin);
        let far = length(moved);
        let jumped = far > SNAP && f64::from(far) > SNAP_SPEED * dt.max(self.step);
        // new, or somewhere else at once: nothing to go on from
        let fresh = t.packet == 0 || t.packet != self.packets - 1 || t.model != s.model || jumped;
        let was = self.at(&t, old_fade);
        if fresh {
            t = Track::default();
        }
        if fresh || dt > 0.0005 {
            let velocity = match s.guess {
                Some((player, _)) => player.velocity,
                None if fresh => [0.0; 3],
                None => moved.map(|v| (f64::from(v) / dt) as f32),
            };
            let change = length(sub(velocity, t.velocity));
            t.velocity = velocity;
            if !fresh {
                t.spin = [0, 1, 2]
                    .map(|k| (f64::from(turn(s.at.angles[k], t.at.angles[k])) / dt) as f32);
            }
            t.steady = s.guess.is_some() || t.seen < 2 || change < 20.0 + 0.2 * length(velocity);
            t.stamp = s.stamp;
            t.seen += 1;
        }
        t.time = t.stamp + s.shift;
        if p.paused {
            (t.velocity, t.spin) = ([0.0; 3], [0.0; 3]);
        }
        t.at = s.at;
        t.packet = self.packets;
        t.model = s.model;
        t.late = s.late;
        t.path = None;
        if let Some((player, Some(map))) = s.guess
            && !p.paused
        {
            // far enough for the next packet to be lost
            let blocks = blocks.get_or_insert_with(|| {
                let mut blocks = solids(p);
                blocks.ents.extend(&self.lifts);
                blocks
            });
            let leg = ((self.packet - t.time - t.late + 2.0 * self.step) / 2.0).clamp(0.01, 0.05);
            let leg = leg as f32;
            let [forward, side, up] = player.movement;
            let keys = Usercmd {
                angles: s.at.angles,
                forward,
                side,
                up,
                ..Default::default()
            };
            let mut there = state(p, player);
            let vars = movevars(p);
            let stops = [(); 2].map(|()| {
                let keys = command(&keys, leg * 1000.0);
                player_move(map, &blocks.ents, &vars, &keys, &mut there);
                there.origin
            });
            t.path = Some((leg, stops));
        }
        t.error = Pose::default();
        if !fresh {
            let is = self.at(&t, 0.0);
            t.error = Pose {
                origin: sub(was.origin, is.origin),
                angles: [0, 1, 2].map(|k| turn(was.angles[k], is.angles[k])),
            };
        }
        self.tracks[index] = t;
    }

    fn at(&self, t: &Track, fade: f32) -> Pose {
        let most = if t.steady { MAX_AHEAD } else { 0.0 };
        let ahead = (self.now - t.late - t.time).min(most) as f32;
        let turned = ahead.min((self.step * 0.5) as f32); // a flick is not guessed far
        let origin = match t.path {
            Some((leg, stops)) if ahead > 0.0 => {
                let done = (ahead / leg).min(2.0);
                let (from, to, share) = if done < 1.0 {
                    (t.at.origin, stops[0], done)
                } else {
                    (stops[0], stops[1], done - 1.0)
                };
                [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * share)
            }
            _ => [0, 1, 2].map(|k| t.at.origin[k] + t.velocity[k] * ahead),
        };
        Pose {
            origin: [0, 1, 2].map(|k| origin[k] + t.error.origin[k] * fade),
            angles: [0, 1, 2]
                .map(|k| t.at.angles[k] + t.spin[k] * turned + t.error.angles[k] * fade),
        }
    }

    /// What is left of the corrections of this track.
    fn fade_of(&self, index: usize) -> f32 {
        let age = self.now - self.taken;
        if self.guesses && index < MAX_CLIENTS {
            self.ahead.fade(age)
        } else {
            fade(age)
        }
    }

    /// One that the newest packet did not bring is where its state says.
    fn shown(&self, index: usize, state: Pose) -> Pose {
        match self.tracks.get(index) {
            Some(t) if self.packets != 0 && t.packet == self.packets && !self.ahead.raw => {
                self.at(t, self.fade_of(index))
            }
            _ => state,
        }
    }

    pub fn player(&self, slot: usize, s: &PlayerState) -> Pose {
        match self.own {
            Some((own, at)) if own == slot => at,
            _ => self.shown(
                slot,
                Pose {
                    origin: s.origin,
                    angles: s.viewangles,
                },
            ),
        }
    }

    pub fn entity(&self, number: usize, origin: Vec3, angles: Vec3) -> Pose {
        self.shown(MAX_CLIENTS + number, Pose { origin, angles })
    }

    /// Our own player: where [`OwnView`] puts it, for this frame.
    pub fn place(&mut self, slot: usize, at: Pose) {
        self.own = Some((slot, at));
    }

    /// The other players stop a player too, where they are drawn (`CL_SetSolidPlayers`).
    pub(super) fn add_players(&self, p: &Parser, to: &mut Solids) {
        for (j, s) in p.player_states.iter().enumerate() {
            let solid = if p.zext() & Z_EXT_PF_SOLID != 0 {
                s.flags & PF_SOLID != 0
            } else {
                s.flags & PF_DEAD == 0
            };
            if j == p.playernum || !solid || s.modelindex == 0 || !is_current(p, j) {
                continue;
            }
            to.ents.push(Physent {
                shape: Shape::Player,
                origin: self.player(j, s).origin,
            });
            to.numbers.push(0);
        }
    }
}

/// Stairs: the eye climbs after the feet, faster the farther behind it is.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Stairs {
    /// How high the eye has climbed.
    pub z: f32,
    /// How far below its place that leaves it.
    crouch: f32,
}

impl Stairs {
    pub fn at(z: f32) -> Stairs {
        Stairs { z, crouch: 0.0 }
    }

    pub fn step(&mut self, feet: f32, onground: bool, dt: f32) -> f32 {
        if onground && feet > self.z {
            self.z = (self.z + dt * (20.0 * (feet - self.z)).max(100.0)).min(feet);
            self.z = self.z.max(feet - 20.0);
            self.crouch = self.z - feet;
        } else {
            self.z = feet;
            self.crouch = (self.crouch + dt * 150.0).min(0.0);
        }
        self.crouch
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnSettings {
    /// `cl_nopred 0`; off: just where the server has us.
    pub predict: bool,
    /// `cl_predict_smoothview`: how slowly a correction fades, up to 2; 0: at once.
    pub smooth: f32,
}

impl Default for OwnSettings {
    fn default() -> Self {
        OwnSettings {
            predict: true,
            smooth: 1.0,
        }
    }
}

impl OwnSettings {
    pub fn of(c: &Config) -> OwnSettings {
        OwnSettings {
            predict: !c.is_on("cl_nopred"),
            smooth: c.number("cl_predict_smoothview"),
        }
    }

    fn fade(&self, age: f64) -> f32 {
        if self.smooth < 0.1 {
            0.0
        } else {
            fade(age / f64::from(self.smooth.min(2.0)))
        }
    }
}

/// After every command sent, and what of the news it was worked out from.
struct Base {
    state: State,
    solids: Solids,
    sent: i32,
    answered: i32,
}

/// Our own player (`CL_PredictMove`): the commands that the server has not answered are played again from its newest state, then
/// the one still held for the time since the last left, so the eye moves on every frame without delay. A correction of the
/// server fades instead of jumping, a lift carries the eye, and stairs are climbed.
#[derive(Default)]
pub struct OwnView {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub onground: bool,
    /// 3 = the eyes are under it, 2 = the waist.
    pub waterlevel: u8,
    pub settings: OwnSettings,
    base: Option<Base>,
    predictor: Predictor,
    last: f64,
    error: Vec3,
    error_at: f64,
    /// The entity stood on, and its height in the last frame.
    ground: Option<(usize, f32)>,
    stairs: Stairs,
}

impl OwnView {
    /// What the stairs take off the height of `origin`.
    pub fn crouch(&self) -> f32 {
        self.stairs.crouch
    }

    /// After [`Motion::frame`]. `since` is how long ago the last command left. Holds still while the server is paused.
    pub fn frame(
        &mut self,
        p: &Parser,
        map: &Collision,
        pending: &Pending,
        since: f32,
        m: &Motion,
    ) {
        if p.paused && self.base.is_some() {
            return;
        }
        if !self.settings.predict {
            let mut s = state(p, &p.player_states[p.playernum]);
            (self.origin, self.velocity) = (s.origin, s.velocity);
            // for the ground and the water
            let still = command(&Usercmd::default(), 1.0);
            player_move(map, &solids(p).ents, &movevars(p), &still, &mut s);
            (self.onground, self.waterlevel) = (s.onground, s.waterlevel);
            self.base = None;
            self.stairs = Stairs::at(self.origin[2]);
            return;
        }
        let now = m.now();
        let had = self.base.is_some();
        let dt = if had {
            (now - self.last).clamp(0.0, 0.1)
        } else {
            0.0
        } as f32;
        self.last = now;
        let answered = p.player_states[p.playernum].sequence;
        let vars = movevars(p);
        let play = |b: &Base| {
            let mut s = b.state;
            let late = f32::from(pending.msec) * (pending.sequence - b.sent) as f32;
            let time = (since + late).min(100.0);
            if time > 0.0 {
                let held = command(&pending.held, time);
                player_move(map, &b.solids.ents, &vars, &held, &mut s);
            }
            s
        };
        /// Where the lift is drawn minus where the packet of this base has it, and its height.
        fn lift(b: &Base, number: Option<usize>, m: &Motion) -> (Vec3, f32) {
            let at = number.and_then(|n| b.solids.numbers.iter().skip(1).position(|&x| x == n));
            let (Some(at), Some(number)) = (at, number) else {
                return ([0.0; 3], 0.0);
            };
            let raw = b.solids.ents[at + 1].origin;
            let shown = m.entity(number, raw, [0.0; 3]).origin;
            (sub(shown, raw), shown[2])
        }
        let fresh = self
            .base
            .as_ref()
            .is_none_or(|b| b.sent != pending.sequence || b.answered != answered);
        let mut old = None;
        if fresh {
            let mut solids = solids(p);
            m.add_players(p, &mut solids);
            let state = self.predictor.own(p, map, &solids, pending);
            old = self.base.replace(Base {
                state,
                solids,
                sent: pending.sequence,
                answered,
            });
        }
        let Some(base) = &self.base else { return };
        let s = play(base);
        let ground = s.ground.filter(|&g| s.onground && g > 0);
        let ground = ground.map(|g| base.solids.numbers[g]).filter(|&n| n > 0);
        let (ride, height) = lift(base, ground, m);
        let at = [0, 1, 2].map(|k| s.origin[k] + ride[k]);
        self.velocity = s.velocity;

        let mut jumped = !had;
        let was_on = self.ground.map(|(n, _)| n);
        if had && (fresh || ground != was_on) {
            // the news moved us: keep what was shown and let the difference fade
            let before = old.as_ref().unwrap_or(base);
            let there = play(before);
            let (ride, _) = lift(before, was_on, m);
            let left = self.settings.fade(now - self.error_at);
            for k in 0..3 {
                let gap = there.origin[k] + ride[k] - at[k];
                self.error[k] = self.error[k] * left + gap;
                if k == 2 {
                    self.stairs.z -= gap; // a correction is no stair
                }
            }
            self.error_at = now;
            if length(self.error) > SNAP {
                self.error = [0.0; 3];
                jumped = true;
            }
        }
        if let Some((n, before)) = self.ground
            && ground == Some(n)
        {
            self.stairs.z += height - before; // neither is a lift
        }
        self.ground = ground.map(|n| (n, height));
        if jumped {
            self.stairs = Stairs::at(at[2]);
        }
        self.onground = s.onground;
        self.waterlevel = s.waterlevel;
        let left = self.settings.fade(now - self.error_at);
        self.origin = [0, 1, 2].map(|k| at[k] + self.error[k] * left);
        self.origin[2] += self.stairs.step(at[2], s.onground, dt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::svc::EntityState;
    use crate::world::collision::tests::box_map;

    fn packet(p: &mut Parser, sequence: i32, now: f64, x: f32) {
        p.now = now;
        p.valid_sequence = sequence;
        p.frames[slot(sequence)].entities = vec![EntityState {
            number: 40,
            modelindex: 1,
            origin: [x, 0.0, 0.0],
            ..Default::default()
        }];
    }

    #[test]
    fn a_thing_moves_evenly_between_packets() {
        let mut p = Parser::new();
        let mut m = Motion::default();
        // 100 units a second, a packet every 20 ms, five frames for each
        let mut last = 0.0;
        for i in 1..200 {
            let start = f64::from(i) * 0.02;
            packet(&mut p, i, start, i as f32 * 2.0);
            for k in 0..5 {
                let now = start + f64::from(k) * 0.004;
                m.frame(&p, now, false, None);
                let x = m.entity(40, [i as f32 * 2.0, 0.0, 0.0], [0.0; 3]).origin[0];
                if i > 150 {
                    assert!((x - last - 0.4).abs() < 0.05, "{i} {k}: {last} {x}");
                }
                last = x;
            }
        }
        // a teleporter is not slid through
        packet(&mut p, 200, 4.0, 5000.0);
        m.frame(&p, 4.0, false, None);
        assert_eq!(m.entity(40, [0.0; 3], [0.0; 3]).origin[0], 5000.0);
        // one that the packet does not have is where it is said to be
        assert_eq!(m.entity(41, [7.0; 3], [0.0; 3]).origin, [7.0; 3]);
    }

    #[test]
    fn a_recording_of_the_server_moves_evenly_too() {
        let mut p = Parser::new();
        p.mvd = true;
        let mut m = Motion::default();
        let mut last = 0.0;
        for i in 1..60 {
            let start = f64::from(i) * 0.05;
            packet(&mut p, i, start, i as f32 * 5.0);
            for k in 0..5 {
                m.frame(&p, start + f64::from(k) * 0.01, false, None);
                let x = m.entity(40, [i as f32 * 5.0, 0.0, 0.0], [0.0; 3]).origin[0];
                if i > 30 {
                    assert!((x - last - 1.0).abs() < 0.05, "{i} {k}: {last} {x}");
                }
                last = x;
            }
        }
    }

    #[test]
    fn our_player_moves_between_commands_and_a_correction_fades() {
        let map = Collision::load(&box_map(&[29, 0, 0, 0])).unwrap();
        let mut p = Parser::new();
        p.player_states[0].origin = [0.0, 0.0, 24.0];
        p.player_states[0].sequence = 1;
        let run = Usercmd {
            forward: 400,
            ..Default::default()
        };
        let pending = Pending {
            commands: vec![run; 11],
            held: run,
            msec: 13,
            sequence: 70,
        };
        let (mut m, mut own) = (Motion::default(), OwnView::default());
        m.frame(&p, 1.0, true, Some(&map));
        own.frame(&p, &map, &pending, 0.0, &m);
        let first = own.origin[0];
        m.frame(&p, 1.005, true, Some(&map));
        own.frame(&p, &map, &pending, 5.0, &m);
        let second = own.origin[0];
        assert!(second > first + 0.5);
        // the server had us 8 units to the side
        p.player_states[0].origin[1] = 8.0;
        p.player_states[0].sequence = 2;
        own.frame(&p, &map, &pending, 5.0, &m);
        assert!(own.origin[1].abs() < 0.01);
        m.frame(&p, 1.5, true, Some(&map));
        own.frame(&p, &map, &pending, 5.0, &m);
        assert!((own.origin[1] - 8.0).abs() < 0.1);
    }
}
