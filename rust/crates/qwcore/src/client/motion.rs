//! What the screen shows between packets, matching `src/client/motion.cpp`. A server or a demo says where things are 20 to
//! 77 times a second; the screen changes hundreds or thousands of times. [`Motion`] gives every player and entity a place on
//! every frame, and [`OwnView`] does it for our own player, ahead of the server instead of behind it.

use crate::client::prediction::{
    PendingMoves, Solids, WaterJumps, movevars, newest_player_sequence, own_slot, player_current,
    player_solid, pmove_cmd, pmove_state, predict_own, slot_of,
};
use crate::proto::entities::Player;
use crate::proto::protocol::{
    FTE_ACCURATE_TIMINGS, MAX_CLIENTS, STAT_TIME, UPDATE_BACKUP, Usercmd,
};
use crate::proto::svc::Parser;
use crate::world::collision::{Collision, PLAYER_BOX, Physent, Vec3, dot};
use crate::world::pmove::{Movevars, PmoveState, player_move};

const FADE: f64 = 0.04; // seconds for a correction to shrink to a third
const MAX_AHEAD: f64 = 0.1; // a silent source: things stop after this long
const SNAP: f32 = 64.0; // farther and faster than any move: a teleport
const SNAP_SPEED: f64 = 3000.0;

/// The short way round, in degrees.
pub fn angle_diff(to: f32, from: f32) -> f32 {
    let by = f64::from(to - from);
    (by - 360.0 * (by / 360.0).round_ties_even()) as f32
}

fn fade_after(t: f64) -> f32 {
    (-t / FADE).exp() as f32
}

fn length(v: &Vec3) -> f32 {
    dot(v, v).sqrt()
}

fn sub(a: &Vec3, b: &Vec3) -> Vec3 {
    std::array::from_fn(|k| a[k] - b[k])
}

/// Where something is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
}

/// How a correction of another player goes away (`cl_predict_lerp`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lerp {
    AtOnce,
    Evenly,
    #[default]
    FastThenSlowly,
}

pub struct View<'a> {
    /// Playing: other players are drawn a little ahead of the newest packet, where the server's lag compensation takes
    /// them to be when it judges our shots, and projectiles at that packet's time plus the time since.
    /// Else (demos, spectating): everything one packet late, so nothing is guessed.
    pub playing: bool,
    /// Playing: the players ahead run into walls, fall and land on the way.
    pub world: Option<&'a Collision>,
    /// `cl_nolerp`: just what the newest packet says.
    pub raw: bool,
    /// `cl_predict_players 0` turns it off: playing too, the other players are one packet late.
    pub guess: bool,
    /// `cl_predict_half`: only half of the way ahead.
    pub half: bool,
    /// `cl_predict_scale`: less of it for who is slower than a run.
    pub scale: bool,
    pub lerp: Lerp,
    /// `_cl_predict_lerp_time`, in seconds.
    pub lerp_time: f64,
    /// What a CSQC module moves itself: the packets do not have it, and players stand on it.
    pub lifts: &'a [Physent],
}

impl Default for View<'_> {
    fn default() -> Self {
        Self {
            playing: false,
            world: None,
            raw: false,
            guess: true,
            half: false,
            scale: false,
            lerp: Lerp::default(),
            lerp_time: 0.04,
            lifts: &[],
        }
    }
}

impl View<'_> {
    fn guessing(&self) -> bool {
        self.playing && self.guess
    }

    fn player_fade(&self, t: f64) -> f32 {
        if !self.guessing() {
            return fade_after(t);
        }
        if self.lerp_time <= 0.0 {
            return 0.0;
        }
        let left = match self.lerp {
            Lerp::AtOnce => 0.0,
            Lerp::Evenly => (1.0 - t / self.lerp_time).max(0.0),
            Lerp::FastThenSlowly => (-t / self.lerp_time).exp(),
        };
        left as f32
    }
}

#[derive(Clone, Copy, Debug)]
struct Track {
    packet: u64, // the packet that last had it, 0 = none
    seen: u32,   // samples in a row
    model: i32,
    stamp: f64, // when the sample was taken, on the source's clock
    t: f64,     // and on ours
    late: f64,  // how long before now it is drawn (seconds, negative = ahead)
    org: Vec3,  // the sample
    ang: Vec3,
    vel: Vec3, // how it changes per second
    turn: Vec3,
    steady: bool, // it moves as it did one packet ago: worth guessing ahead
    leg: f32, // seconds; if not 0, a player ahead passes path[0] one leg after t and path[1] after two
    path: [Vec3; 2],
    err_org: Vec3, // shown minus computed when the newest packet came
    err_ang: Vec3,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            packet: 0,
            seen: 0,
            model: 0,
            stamp: 0.0,
            t: 0.0,
            late: 0.0,
            org: [0.0; 3],
            ang: [0.0; 3],
            vel: [0.0; 3],
            turn: [0.0; 3],
            steady: true,
            leg: 0.0,
            path: [[0.0; 3]; 2],
            err_org: [0.0; 3],
            err_ang: [0.0; 3],
        }
    }
}

impl Track {
    fn at(&self, now: f64, step: f64, fade: f32) -> Pose {
        let most = if self.steady { MAX_AHEAD } else { 0.0 };
        let ahead = (now - self.late - self.t).min(most) as f32;
        let turned = ahead.min((step * 0.5) as f32); // a flick is not guessed far
        let leg = (self.leg > 0.0 && ahead > 0.0).then(|| (ahead / self.leg).min(2.0));
        let [first, second] = &self.path;
        Pose {
            origin: std::array::from_fn(|k| {
                let o = match leg {
                    None => self.org[k] + self.vel[k] * ahead,
                    Some(leg) if leg < 1.0 => self.org[k] + (first[k] - self.org[k]) * leg,
                    Some(leg) => first[k] + (second[k] - first[k]) * (leg - 1.0),
                };
                o + self.err_org[k] * fade
            }),
            angles: std::array::from_fn(|k| {
                self.ang[k] + self.turn[k] * turned + self.err_ang[k] * fade
            }),
            velocity: self.vel,
        }
    }
}

/// One thing of a packet.
struct Sample<'a> {
    index: usize,
    model: i32,
    stamp: f64,
    shift: f64, // our clock minus the one of the stamp
    late: f64,
    origin: &'a Vec3,
    angles: &'a Vec3,
    velocity: Option<&'a Vec3>, // what the source says; none = from the last two samples
    ahead: Option<&'a Player>,  // a player to move ahead (CL_PredictUsercmd)
}

/// What stays the same for all the samples of a packet.
struct Taking<'a> {
    parser: &'a Parser,
    view: &'a View<'a>,
    moves: Movevars,
    solids: Option<Vec<Physent>>, // once a player needs them
    player_fade: f32,
    other_fade: f32,
}

#[derive(Clone, Debug)]
pub struct Motion {
    tracks: Vec<Track>, // players by slot, then entities by number
    packets: u64,
    sequence: i32,
    servercount: Option<i32>,
    own: Option<(usize, Pose)>,
    raw: bool,
    now: f64,          // this frame
    taken: f64,        // the frame that took the newest packet
    arrival: f64,      // Parser::now of that packet
    packet: f64,       // the same, without the network's jitter
    offset: f64,       // our clock minus the server's (stat 17)
    step: f64,         // seconds between packets
    fades: (f32, f32), // how much of the corrections is left: of players, of the rest
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            packets: 0,
            sequence: 0,
            servercount: None,
            own: None,
            raw: false,
            now: 0.0,
            taken: 0.0,
            arrival: -1.0,
            packet: 0.0,
            offset: 0.0,
            step: 0.013,
            fades: (0.0, 0.0),
        }
    }
}

impl Motion {
    pub fn now(&self) -> f64 {
        self.now
    }

    /// Once per frame, before the scene. `now`: the source's clock (the base of `Parser::now`), moving on every frame.
    pub fn frame(&mut self, p: &Parser, now: f64, v: &View<'_>) {
        let servercount = p.server.as_ref().map(|s| s.servercount);
        if servercount != self.servercount || now < self.now || now - self.now > 1.0 {
            // another map, a demo jump, a long stop
            *self = Self {
                servercount,
                ..Self::default()
            };
        }
        self.now = now;
        self.raw = v.raw;
        self.own = None;
        let players = newest_player_sequence(p);
        let newest = players.max(p.valid_sequence);
        if newest != self.sequence {
            self.take(p, v, newest, players); // a packet with only text or sounds says nothing here
        }
        let since = self.now - self.taken;
        self.fades = (v.player_fade(since), fade_after(since));
    }

    /// Our own player: where [`OwnView`] puts it, this frame.
    pub fn place(&mut self, slot: usize, at: Pose) {
        self.own = Some((slot, at));
    }

    /// Where a player is now; one the newest packet did not bring is where its raw state says.
    pub fn player(&self, slot: usize, raw: &Player) -> Pose {
        match self.own {
            Some((own, at)) if own == slot => at,
            _ => self.shown(slot, &raw.origin, &raw.angles),
        }
    }

    /// Where an entity is now.
    pub fn entity(&self, number: usize, origin: &Vec3, angles: &Vec3) -> Pose {
        self.shown(MAX_CLIENTS + number, origin, angles)
    }

    fn shown(&self, index: usize, origin: &Vec3, angles: &Vec3) -> Pose {
        let track = self
            .tracks
            .get(index)
            .filter(|t| self.packets != 0 && t.packet == self.packets);
        match track {
            Some(t) if !self.raw => {
                let (players, others) = self.fades;
                let fade = if index < MAX_CLIENTS { players } else { others };
                t.at(self.now, self.step, fade)
            }
            _ => Pose {
                origin: *origin,
                angles: *angles,
                velocity: track.map_or([0.0; 3], |t| t.vel),
            },
        }
    }

    fn take(&mut self, p: &Parser, v: &View<'_>, newest: i32, players: i32) {
        let since = self.now - self.taken;
        // When the packet was due: one every step, pulled a little towards each arrival. Taken as they arrive, the network's
        // jitter would look like things speeding up and slowing down. An MVD has the exact times.
        let first = self.packets == 0;
        let gap = if p.mvd {
            1.0
        } else {
            f64::from(newest.saturating_sub(self.sequence).max(1))
        };
        let due = self.packet + self.step * gap;
        self.packet = if first || p.mvd || (p.now - due).abs() > 0.1 {
            p.now
        } else {
            due + (p.now - due) * 0.1
        };
        if !first && p.now - self.arrival < 0.25 {
            let pull = if p.mvd { 0.3 } else { 0.05 };
            self.step += ((p.now - self.arrival) / gap - self.step) * pull;
        }
        self.step = self.step.clamp(0.002, 0.1);
        // Entities only move when the server runs its physics, which is not once per packet; it says when that was.
        let (mut stamp, mut shift) = (self.packet, 0.0); // the source's clock; ours minus it
        if !p.mvd && p.extensions().fte & FTE_ACCURATE_TIMINGS != 0 && p.stats[STAT_TIME] > 0 {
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

        let mut taking = Taking {
            parser: p,
            view: v,
            moves: movevars(p),
            solids: None,
            player_fade: v.player_fade(since),
            other_fade: fade_after(since),
        };
        // ezquakesv's lag compensation puts the others 1/77 s after the newest packet we had when we shot, 20 ms with a ping
        // from 20 ms up (SV_ExecuteClientMessage; about where ezQuake draws them). That packet is half an interval old on average.
        let own = own_slot(p);
        let trip = if p.pings[own] < 20 { 1.0 / 77.0 } else { 0.02 };
        let ahead = trip - self.step / 2.0;
        for (j, s) in p.players.iter().enumerate() {
            if s.sequence == 0 || s.sequence != players {
                continue;
            }
            let guess = v.guessing() && j != own;
            let sample = Sample {
                index: j,
                model: 0,
                // msec: how long before this packet the server ran that player's last command
                stamp: self.packet - f64::from(s.msec) * 0.001,
                shift: 0.0,
                late: if guess { -ahead } else { self.step },
                origin: &s.origin,
                angles: &s.angles,
                velocity: guess.then_some(&s.velocity),
                ahead: (guess && v.world.is_some()).then_some(s),
            };
            self.sample(&sample, &mut taking);
        }
        let mut entity = |number: usize, model: i32, origin: &Vec3, angles: &Vec3| {
            // A door or a lift stops at once: guessed ahead it would bounce.
            let name = usize::try_from(model).ok().and_then(|m| p.models.get(m));
            let brush = model > 0 && name.is_some_and(|n| n.first() == Some(&b'*'));
            let late = if v.playing && !brush { 0.0 } else { self.step };
            let sample = Sample {
                index: MAX_CLIENTS + number,
                model,
                stamp,
                shift,
                late,
                origin,
                angles,
                velocity: None,
                ahead: None,
            };
            self.sample(&sample, &mut taking);
        };
        if p.valid_sequence != 0 {
            for e in &p.frames[slot_of(p.valid_sequence)].entities {
                if e.number > 0 {
                    entity(e.number, e.model, &e.origin, &e.angles);
                }
            }
        }
        if p.replacement.valid {
            for e in &p.replacement.entities {
                if e.number > MAX_CLIENTS {
                    entity(e.number, i32::from(e.model), &e.origin, &e.angles);
                }
            }
        }
    }

    fn sample(&mut self, s: &Sample<'_>, taking: &mut Taking<'_>) {
        if s.index >= self.tracks.len() {
            self.tracks.resize(s.index + 1, Track::default());
        }
        let (now, step, packets) = (self.now, self.step, self.packets);
        let k = &mut self.tracks[s.index];
        let dt = s.stamp - k.stamp;
        let d = sub(s.origin, &k.org);
        let far = length(&d);
        let fresh = k.packet == 0
            || k.packet != packets - 1
            || k.model != s.model
            || (far > SNAP && f64::from(far) > SNAP_SPEED * dt.max(step));
        let was = if fresh {
            *k = Track::default(); // new, or somewhere else at once: nothing to blend from
            Pose::default()
        } else {
            let fade = if s.index < MAX_CLIENTS {
                taking.player_fade
            } else {
                taking.other_fade
            };
            k.at(now, step, fade)
        };
        if fresh || dt > 0.0005 {
            let vel = match s.velocity {
                Some(v) => *v,
                None if fresh => [0.0; 3],
                None => d.map(|d| (f64::from(d) / dt) as f32),
            };
            let change = sub(&vel, &k.vel);
            k.vel = vel;
            if !fresh {
                k.turn = std::array::from_fn(|j| {
                    (f64::from(angle_diff(s.angles[j], k.ang[j])) / dt) as f32
                });
            }
            k.steady =
                s.velocity.is_some() || k.seen < 2 || length(&change) < 20.0 + 0.2 * length(&k.vel);
            k.stamp = s.stamp;
            k.seen += 1;
        }
        k.t = k.stamp + s.shift;
        if taking.parser.paused {
            k.vel = [0.0; 3];
            k.turn = [0.0; 3];
        }
        k.org = *s.origin;
        k.ang = *s.angles;
        k.packet = packets;
        k.model = s.model;
        k.late = s.late;
        k.leg = 0.0;
        // Only the lead gets shorter: with less of the time since the packet too, they would tremble at every packet.
        if let Some(vel) = s.velocity
            && s.late < 0.0
        {
            if taking.view.half {
                k.late *= 0.5;
            }
            if taking.view.scale && taking.moves.maxspeed > 0.0 {
                let speed = vel[0].abs() + vel[1].abs() + vel[2].abs();
                k.late *= f64::from((speed / taking.moves.maxspeed).min(1.0));
            }
        }
        if let (Some(player), Some(world)) = (s.ahead, taking.view.world)
            && !taking.parser.paused
        {
            // Far enough for the next packet to be lost.
            let solids = taking.solids.get_or_insert_with(|| {
                let mut ents = Solids::of(taking.parser).ents;
                ents.extend_from_slice(taking.view.lifts);
                ents
            });
            let leg = (self.packet - k.t - k.late + 2.0 * step) / 2.0;
            k.leg = leg.clamp(0.01, 0.05) as f32;
            let [forward, side, up] = player.movement;
            let cmd = Usercmd {
                angles: *s.angles,
                forward,
                side,
                up,
                ..Usercmd::default()
            };
            let cmd = pmove_cmd(&cmd, k.leg * 1000.0);
            let mut m = pmove_state(taking.parser, player);
            for stop in &mut k.path {
                player_move(world, solids, &taking.moves, &cmd, &mut m);
                *stop = m.origin;
            }
        }
        if !fresh {
            let is = k.at(now, step, 0.0);
            k.err_org = sub(&was.origin, &is.origin);
            k.err_ang = std::array::from_fn(|j| angle_diff(was.angles[j], is.angles[j]));
        }
    }
}

/// The other players, where they are drawn: they stop a player too (`CL_SetSolidPlayers`).
pub fn add_players(to: &mut Solids, p: &Parser, m: &Motion) {
    for (j, s) in p.players.iter().enumerate() {
        if j != own_slot(p) && player_solid(p, s) && s.model != 0 && player_current(p, j) {
            to.ents.push(Physent {
                model: PLAYER_BOX,
                origin: m.player(j, s).origin,
                ..Physent::default()
            });
            to.numbers.push(0);
        }
    }
}

/// Stairs: the eye climbs after the feet, faster the farther behind it is (ezQuake: `CL_CalcCrouch`, 100 to 160 a second,
/// which jumps a unit on every 16-unit step).
#[derive(Clone, Copy, Debug, Default)]
pub struct Stairs {
    pub(super) z: f32, // how high the eye has climbed
    crouch: f32,       // how far below the feet's place that leaves it
}

impl Stairs {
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

#[derive(Clone, Debug)]
struct Base {
    state: PmoveState, // after every command sent
    solids: Solids,
    sent: i32,
    answered: i32,
}

impl Base {
    /// The base, then the command being typed for as long as it has been typed.
    fn play(&self, p: &Parser, world: &Collision, moves: &PendingMoves) -> PmoveState {
        let mut s = self.state;
        let unplayed = moves.msec as f32 * moves.sequence.saturating_sub(self.sent) as f32;
        let ms = (moves.ms + unplayed).min(100.0);
        if ms > 0.0 {
            let cmd = pmove_cmd(&moves.held, ms);
            player_move(world, &self.solids.ents, &movevars(p), &cmd, &mut s);
        }
        s
    }

    /// Where a lift is drawn, minus where the packet of this base has it; and its height.
    fn lift(&self, number: usize, m: &Motion) -> (Vec3, Option<f32>) {
        let found = self
            .solids
            .numbers
            .iter()
            .skip(1)
            .position(|n| *n == number);
        match found {
            Some(i) if number > 0 => {
                let raw = self.solids.ents[i + 1].origin;
                let at = m.entity(number, &raw, &[0.0; 3]).origin;
                (sub(&at, &raw), Some(at[2]))
            }
            _ => ([0.0; 3], None),
        }
    }
}

/// Our own player (`CL_PredictMove`): the commands the server has not answered are replayed from its newest state, then the
/// command still being typed is played for the time since the last send, so the eye moves on every frame with no delay.
/// A correction by the server fades instead of jumping, a lift carries the eye, and stairs are climbed, not jumped.
#[derive(Clone, Debug)]
pub struct OwnView {
    /// `cl_nopred` turns it off: just where the server has us.
    pub predict: bool,
    /// `cl_predict_smoothview`: how slowly a correction fades; 0: at once.
    pub smooth: f32,
    /// The eye is 22 above it.
    pub origin: Vec3,
    pub velocity: Vec3,
    pub onground: bool,
    pub waterlevel: u8,
    base: Option<Base>,
    waterjump: WaterJumps,
    last: f64,
    err_at: f64,
    err: Vec3,
    ground: usize, // the brush entity stood on, 0 = the world, a player or the air
    ground_z: f32, // its height in the last frame
    stairs: Stairs,
}

impl Default for OwnView {
    fn default() -> Self {
        Self {
            predict: true,
            smooth: 1.0,
            origin: [0.0; 3],
            velocity: [0.0; 3],
            onground: false,
            waterlevel: 0,
            base: None,
            waterjump: [0.0; UPDATE_BACKUP],
            last: 0.0,
            err_at: 0.0,
            err: [0.0; 3],
            ground: 0,
            ground_z: 0.0,
            stairs: Stairs::default(),
        }
    }
}

impl OwnView {
    /// Forgets the game, not the settings.
    pub fn reset(&mut self) {
        *self = Self {
            predict: self.predict,
            smooth: self.smooth,
            ..Self::default()
        };
    }

    /// What the stairs take off the height of `origin`.
    pub fn crouch(&self) -> f32 {
        self.stairs.crouch
    }

    fn fade(&self, now: f64) -> f32 {
        if self.smooth < 0.1 {
            return 0.0;
        }
        fade_after((now - self.err_at) / f64::from(self.smooth.min(2.0)))
    }

    /// After [`Motion::frame`] of the same frame. Holds still while the server is paused.
    pub fn frame(&mut self, p: &Parser, world: &Collision, moves: &PendingMoves, m: &Motion) {
        if p.paused && self.base.is_some() {
            return;
        }
        let me = &p.players[own_slot(p)];
        if !self.predict {
            self.base = None;
            let mut s = pmove_state(p, me);
            self.origin = s.origin;
            self.velocity = s.velocity;
            let cmd = pmove_cmd(&Usercmd::default(), 1.0);
            player_move(world, &Solids::of(p).ents, &movevars(p), &cmd, &mut s); // for the ground and the water
            self.onground = s.onground;
            self.waterlevel = s.waterlevel;
            self.stairs = Stairs {
                z: self.origin[2],
                crouch: 0.0,
            };
            return;
        }
        let now = m.now();
        let old = self.base.take();
        let dt = if old.is_some() {
            (now - self.last).clamp(0.0, 0.1) as f32
        } else {
            0.0
        };
        self.last = now;
        let answered = me.sequence;

        let news = old
            .as_ref()
            .is_none_or(|b| b.sent != moves.sequence || b.answered != answered);
        let next = news.then(|| {
            let mut solids = Solids::of(p);
            add_players(&mut solids, p, m);
            Base {
                state: predict_own(p, world, &solids, moves, &mut self.waterjump),
                solids,
                sent: moves.sequence,
                answered,
            }
        });
        let Some(b) = next.as_ref().or(old.as_ref()) else {
            return; // there is always one: without an old base there is news
        };
        let s = b.play(p, world, moves);
        let ground = match s.ground {
            Some(i) if s.onground => b.solids.numbers[i],
            _ => 0,
        };
        let (ride, height) = b.lift(ground, m);
        let z = height.unwrap_or(0.0);
        let at: Vec3 = std::array::from_fn(|k| s.origin[k] + ride[k]);
        self.velocity = s.velocity;

        let mut jumped = old.is_none();
        if let Some(old) = &old
            && (news || ground != self.ground)
        {
            // The news moved us: keep what was shown and let the difference fade.
            let o = if news { old.play(p, world, moves) } else { s };
            let (ride, _) = old.lift(self.ground, m);
            let fade = self.fade(now);
            let gap: Vec3 = std::array::from_fn(|k| o.origin[k] + ride[k] - at[k]);
            self.err = std::array::from_fn(|k| self.err[k] * fade + gap[k]);
            self.stairs.z -= gap[2]; // a correction is no stair
            self.err_at = now;
            if length(&self.err) > SNAP {
                self.err = [0.0; 3]; // teleport, respawn
                jumped = true;
            }
        }
        if ground != 0 && ground == self.ground {
            self.stairs.z += z - self.ground_z; // neither is a lift
        }
        self.ground = ground;
        self.ground_z = z;
        if jumped {
            self.stairs = Stairs {
                z: at[2],
                crouch: 0.0,
            };
        }
        self.onground = s.onground;
        self.base = next.or(old);
        self.waterlevel = self.base.as_ref().map_or(0, |b| b.state.waterlevel);
        let fade = self.fade(now);
        self.origin = std::array::from_fn(|k| at[k] + self.err[k] * fade);
        self.origin[2] += self.stairs.step(at[2], s.onground, dt);
    }
}
