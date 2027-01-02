//! What the screen shows between packets, over made-up games on a map: compared with `tools/compat/motion.cpp`.

use std::collections::VecDeque;
use std::io::Write;

use qwcore::client::motion::{Lerp, Motion, OwnView, View};
use qwcore::client::prediction::{
    PendingMoves, SafeStrafe, SentMove, movevars, pmove_cmd, write_delta_usercmd,
};
use qwcore::proto::Writer;
use qwcore::proto::entities::Entity;
use qwcore::proto::protocol::{Extensions, FTE_ACCURATE_TIMINGS, STAT_TIME, Usercmd};
use qwcore::proto::svc::{Parser, ServerData};
use qwcore::world::collision::{Collision, Physent};
use qwcore::world::pmove::{PmoveState, player_move};

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 >> 8
    }
    fn one_in(&mut self, n: u32) -> bool {
        self.next().is_multiple_of(n)
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u32) as i32
    }
    fn way(&mut self) -> i16 {
        (self.range(-1, 1) * 400) as i16
    }
}

struct Packet {
    due: i32,
    ack: usize,
    bodies: [PmoveState; 2],
    lift: f32,
    rocket: f32,
    msec: u8,
    theirs: Usercmd,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let map = std::env::args().nth(1).ok_or("which map?")?;
    let world = Collision::load(&std::fs::read(map)?)?;
    let mut rng = Rng(7);
    for game in 0..24 {
        let mut p = Parser {
            models: [&b""[..], b"maps/box.bsp", b"*1", b"progs/missile.mdl"]
                .map(<[u8]>::to_vec)
                .to_vec(),
            mvd: game % 6 == 5,
            server: Some(ServerData {
                extensions: Extensions {
                    fte: if game & 1 != 0 {
                        FTE_ACCURATE_TIMINGS
                    } else {
                        0
                    },
                    ..Extensions::default()
                },
                servercount: game,
                gamedir: b"qw".to_vec(),
                player: 0,
                spectator: false,
                level: Vec::new(),
                movevars: [800.0, 100.0, 320.0, 500.0, 10.0, 0.7, 10.0, 4.0, 4.0, 1.0],
            }),
            ..Parser::default()
        };
        let mut info = Vec::new();
        if game & 2 != 0 {
            info.extend(b"\\*z_ext\\511");
        }
        if game & 4 != 0 {
            info.extend(b"\\pm_airstep\\1\\pm_pground\\1\\pm_ktjump\\0.5");
        }
        p.set_serverinfo(&info);
        p.pings[0] = if game % 3 != 0 { 50 } else { 10 };
        let v = View {
            playing: !p.mvd && game % 4 != 3,
            world: (game % 5 != 0).then_some(&world),
            guess: game % 7 != 6,
            half: game & 8 != 0,
            scale: game & 16 != 0,
            lerp: [Lerp::AtOnce, Lerp::Evenly, Lerp::FastThenSlowly][game as usize % 3],
            ..View::default()
        };
        let mut m = Motion::default();
        let mut own = OwnView::default();
        own.smooth = if game % 4 == 2 { 0.0 } else { 1.0 };
        own.predict = game % 9 != 8;
        let at = |origin| PmoveState {
            origin,
            ..PmoveState::default()
        };
        let (mut sv, mut other) = (at([-60.0, 0.0, 30.0]), at([-300.0, 100.0, 24.1]));
        let mv = movevars(&p);
        let mut sent = vec![Usercmd::default()];
        let mut wire = VecDeque::new();
        let (mut held, mut theirs) = (Usercmd::default(), Usercmd::default());
        let (mut next, mut ack, mut packets, mut lift, mut ms) = (0, 0, 0, 0.0, 0);
        while ms < 2600 {
            let now = ms;
            ms += 1 + ms % 3;
            if now >= next {
                next += 13;
                sent.push(held);
                let to = (now % 1500) as f32 * 0.08;
                if sv.ground == Some(1) {
                    sv.origin[2] += to - lift;
                }
                lift = to;
                let door = Physent {
                    model: 1,
                    origin: [0.0, 0.0, lift],
                    ..Physent::default()
                };
                let ents = [Physent::default(), door];
                player_move(&world, &ents, &mv, &pmove_cmd(&held, 13.0), &mut sv);
                player_move(&world, &ents, &mv, &pmove_cmd(&theirs, 13.0), &mut other);
                if rng.one_in(60) {
                    sv.velocity[2] += 300.0;
                    sv.velocity[0] -= 400.0;
                }
                if rng.one_in(120) {
                    other.origin[0] = -other.origin[0];
                }
                if rng.one_in(20) {
                    held.forward = rng.way();
                    held.side = rng.way();
                    held.buttons = if rng.one_in(3) { 2 } else { 0 };
                    held.angles[1] = rng.range(-180, 180) as f32;
                }
                if rng.one_in(30) {
                    theirs.forward = rng.way();
                    theirs.angles[1] = rng.range(-180, 180) as f32;
                    theirs.buttons = if rng.one_in(2) { 2 } else { 0 };
                }
                if !rng.one_in(12) {
                    wire.push_back(Packet {
                        due: now + 26 + rng.range(0, 6),
                        ack: sent.len() - 1,
                        bodies: [sv, other],
                        lift,
                        rocket: now as f32 - 1000.0,
                        msec: rng.range(0, 12) as u8,
                        theirs,
                    });
                }
            }
            while let Some(k) = wire.pop_front_if(|k| k.due <= now) {
                ack = k.ack;
                p.now = f64::from(now) * 0.001;
                packets += 1;
                p.valid_sequence = packets;
                for (slot, from) in k.bodies.iter().enumerate() {
                    let to = &mut p.players[slot];
                    to.sequence = packets;
                    to.model = 3;
                    to.origin = from.origin.map(|x| (x * 8.0).trunc() / 8.0);
                    to.velocity = from.velocity.map(f32::trunc);
                    to.angles[1] = if slot == 1 { k.theirs } else { held }.angles[1];
                    to.msec = k.msec;
                    to.movement[0] = if slot == 1 { k.theirs.forward } else { 0 };
                    to.flags =
                        u32::from(from.onground) << 22 | 1 << 23 | u32::from(from.jump_held) << 11;
                }
                p.stats[STAT_TIME] = k.due - 30;
                p.frames[packets as usize & 63].entities = vec![
                    Entity {
                        number: 40,
                        model: 2,
                        origin: [0.0, 0.0, k.lift],
                        ..Entity::default()
                    },
                    Entity {
                        number: 60,
                        model: 3,
                        origin: [k.rocket, 0.0, 0.0],
                        angles: [0.0, (now % 360 - 180) as f32, 0.0],
                        ..Entity::default()
                    },
                ];
            }
            if packets == 0 {
                continue;
            }
            p.paused = now > 2000 && now < 2100;
            let moves = PendingMoves {
                cmds: sent[ack..]
                    .iter()
                    .map(|cmd| SentMove {
                        cmd: *cmd,
                        msec: 13.0,
                    })
                    .collect(),
                held,
                sequence: sent.len() as i32 - 1,
                ms: (13 + now - next) as f32,
                ..PendingMoves::default()
            };
            m.frame(&p, f64::from(now) * 0.001, &v);
            own.frame(&p, &world, &moves, &m);
            let a = m.player(1, &p.players[1]);
            let [b, c] = [0, 1].map(|i| {
                let e = &p.frames[packets as usize & 63].entities[i];
                m.entity(e.number, &e.origin, &e.angles)
            });
            let on = u8::from(own.onground);
            write!(out, "{game}/{now} {on} {}", own.waterlevel)?;
            for x in [
                own.origin,
                own.velocity,
                a.origin,
                a.angles,
                a.velocity,
                b.origin,
                c.origin,
                c.angles,
            ] {
                write!(out, " {:.4} {:.4} {:.4}", x[0], x[1], x[2])?;
            }
            writeln!(out, " {:.4}", own.crouch())?;
        }
    }
    let mut strafe = SafeStrafe::default();
    let mut before = Usercmd::default();
    for i in 0..400 {
        let mut u = before;
        if !rng.one_in(2) {
            // C++ reads the value before the index
            let value = rng.range(-720, 720) as f32 * 0.37;
            u.angles[rng.next() as usize % 3] = value;
        }
        if rng.one_in(3) {
            u.forward = rng.range(-800, 800) as i16;
        }
        if rng.one_in(3) {
            u.up = rng.range(-800, 800) as i16;
        }
        if rng.one_in(3) {
            u.buttons = rng.range(0, 7) as u8;
        }
        if rng.one_in(3) {
            u.impulse = rng.range(0, 255) as u8;
        }
        u.side = strafe.next(rng.way(), i / 100);
        let mut w = Writer::default();
        write_delta_usercmd(&mut w, &before, &u, 13);
        let bytes: String = w.bytes.iter().map(|b| format!(" {b}")).collect();
        writeln!(out, "cmd{bytes}")?;
        before = u;
    }
    Ok(())
}
