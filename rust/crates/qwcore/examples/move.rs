//! Random walks through maps, one line for each step with the exact bits: compared with `tools/compat/move.cpp`.

use std::io::Write;

use qwcore::world::collision::{Collision, PLAYER_BOX, Physent, Trace};
use qwcore::world::pmove::{Movevars, PmType, PmoveCmd, PmoveState, player_move, spectator_move};

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 >> 8
    }
    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.next() as f32 / 16777216.0)
    }
    fn way(&mut self, speed: f32) -> f32 {
        ((self.next() % 3) as i32 - 1) as f32 * speed
    }
}

fn bits(v: &[f32]) -> String {
    v.iter().map(|v| format!(" {:08x}", v.to_bits())).collect()
}

fn index(ent: Option<usize>) -> i32 {
    ent.map_or(-1, |e| e as i32)
}

fn line(what: &str, t: &Trace) -> String {
    format!(
        "{what} {}{} {}{}{}{}",
        u8::from(t.allsolid),
        u8::from(t.startsolid),
        index(t.ent),
        bits(&[t.fraction]),
        bits(&t.endpos),
        bits(&t.normal)
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for (a, path) in std::env::args().enumerate().skip(1) {
        let Ok(c) = Collision::load(&std::fs::read(path)?) else {
            writeln!(out, "map {a} -1")?;
            continue;
        };
        writeln!(out, "map {a} {}", c.models())?;
        let mut rng = Rng(a as u32);
        let (mut lo, mut hi) = c.bounds(0).ok_or("no world")?;
        for k in 0..3 {
            if hi[k].partial_cmp(&lo[k]) != Some(std::cmp::Ordering::Greater) {
                (lo[k], hi[k]) = (-256.0, 256.0);
            }
        }
        for run in 0..40 {
            let mut ents = vec![Physent::default()];
            for m in 1..c.models().min(60) {
                let up = (rng.next() % 3) as f32 * 32.0;
                ents.push(Physent {
                    model: m as i32,
                    origin: [0.0, 0.0, up],
                    ..Physent::default()
                });
            }
            let f = rng.next();
            let mut mv = Movevars {
                slidefix: f & 1 != 0,
                airstep: f & 2 != 0,
                pground: f & 4 != 0,
                rampjump: f & 8 != 0,
                ..Movevars::default()
            };
            if f & 16 != 0 {
                mv.ktjump = 0.5;
            }
            if f & 32 != 0 {
                mv.bunnyspeedcap = 1.2;
            }
            if f & 64 != 0 {
                mv.entgravity = 0.5;
            }
            let mut s = PmoveState {
                kind: match run % 8 {
                    5 => PmType::Fly,
                    6 => PmType::Dead,
                    7 if run > 30 => PmType::None,
                    _ => PmType::Normal,
                },
                ..PmoveState::default()
            };
            for _ in 0..400 {
                for k in 0..3 {
                    s.origin[k] = rng.between(lo[k], hi[k]);
                }
                if !c.hull1_solid(0, &s.origin) {
                    break;
                }
            }
            ents.push(Physent {
                model: PLAYER_BOX,
                origin: [s.origin[0] + 50.0, s.origin[1], s.origin[2]],
                ..Physent::default()
            });
            let mut cmd = PmoveCmd::default();
            let (mut fly, mut speed) = (s.origin, [0.0; 3]);
            for i in 0..300 {
                if i % 20 == 0 {
                    cmd.angles[0] = rng.between(-70.0, 80.0);
                    cmd.angles[1] = rng.between(-180.0, 180.0);
                    cmd.angles[2] = rng.between(-4.0, 4.0);
                    cmd.forward = rng.way(400.0);
                    cmd.side = rng.way(400.0);
                    cmd.up = rng.way(200.0);
                }
                cmd.angles[1] += 1.5;
                cmd.buttons = if rng.next().is_multiple_of(4) { 0 } else { 2 };
                cmd.msec = if i % 50 == 49 {
                    120.0
                } else {
                    (1 + rng.next() % 20) as f32
                };
                if i % 97 == 96 {
                    s.velocity[0] += rng.between(-600.0, 600.0);
                    s.velocity[1] += rng.between(-600.0, 600.0);
                    s.velocity[2] += rng.between(-500.0, 500.0);
                }
                player_move(&c, &ents, &mv, &cmd, &mut s);
                writeln!(
                    out,
                    "{run}/{i} {}{} {} {} {}{}{}{}",
                    u8::from(s.onground),
                    u8::from(s.jump_held),
                    index(s.ground),
                    s.waterlevel,
                    s.watertype,
                    bits(&s.origin),
                    bits(&s.velocity),
                    bits(&[s.waterjumptime])
                )?;
                spectator_move(&mv, &cmd, &mut fly, &mut speed);
            }
            let [[a, b, c2], [d, e, f]] = [fly, speed];
            writeln!(out, "fly {a:.1} {b:.1} {c2:.1} {d:.1} {e:.1} {f:.1}")?;
            for _ in 0..40 {
                let (mut p, mut q) = ([0.0; 3], [0.0; 3]);
                for k in 0..3 {
                    p[k] = rng.between(lo[k], hi[k]);
                    q[k] = rng.between(lo[k], hi[k]);
                }
                writeln!(out, "{}", line("box", &c.trace(&ents, &p, &q)))?;
                writeln!(out, "{}", line("line", &c.trace_line(&ents, &p, &q)))?;
                let [w, x, y, z] = c.ambient(&p);
                let (world, all) = (c.point_contents(&p), c.point_contents_of(&ents, &p));
                writeln!(out, "at {world} {all} {w} {x} {y} {z}")?;
            }
        }
    }
    Ok(())
}
