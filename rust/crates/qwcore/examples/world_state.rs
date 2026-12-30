//! The Rust side of parity/world.sh: loads maps, moves players in them and prints a sum for each record. parity/world.cpp
//! does the same with the C++ client's code; keep them alike, line by line.
//! Usage: world_state SEED RUNS MAP...    or, to see the numbers of one record: world_state SEED RUNS -RECORD MAP...

#[path = "common/random.rs"]
mod random;

use qwcore::world::bsp::World;
use qwcore::world::collision::{Collision, Physent, Shape};
use qwcore::world::pmove::{Command, Movevars, PmType, State, player_move, spectator_move};
use qwcore::world::{Vec3, checksums, client_checksum, is_valid};
use random::Random;

/// One record: the sum of its numbers, or the numbers themselves when it is the one asked for.
struct Log {
    record: u32,
    show: Option<u32>,
    sum: u64,
    names: String,
}

impl Log {
    fn n(&mut self, value: u32) {
        if self.show == Some(self.record) {
            println!("{value:08x}");
        }
        for byte in value.to_le_bytes() {
            self.sum = (self.sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }

    fn f(&mut self, value: f32) {
        // which NaN an operation gives is not defined
        self.n(if value.is_nan() {
            0x7fc0_0000
        } else {
            value.to_bits()
        });
    }

    fn v(&mut self, values: &[f32]) {
        values.iter().for_each(|&v| self.f(v));
    }

    fn bytes(&mut self, values: &[u8]) {
        self.n(values.len() as u32);
        values.iter().for_each(|&v| self.n(v.into()));
    }

    fn end(&mut self, kind: &str) {
        if self.show.is_none() {
            println!("{} {} {kind} {:016x}", self.record, self.names, self.sum);
        }
        self.record += 1;
        self.sum = 0xcbf2_9ce4_8422_2325;
    }
}

fn log_world(log: &mut Log, world: Option<&World>) {
    log.n(world.is_some().into());
    let Some(w) = world else { return };
    log.n(w.vertices.len() as u32);
    for v in &w.vertices {
        log.v(&v.at);
        log.v(&v.texel);
        log.v(&v.luxel);
    }
    log.n(w.indices.len() as u32);
    w.indices.iter().for_each(|&i| log.n(i));
    log.n(w.faces.len() as u32);
    for f in &w.faces {
        log.n(f.indices.start);
        log.n(f.indices.end - f.indices.start);
        log.n(f.texture.map_or(u32::MAX, |t| t as u32));
        log.n(f.lightmap[0].into());
        log.n(f.lightmap[1].into());
        log.n(f.light.map_or(u32::MAX, |t| t as u32));
        log.n(u32::from_le_bytes(f.styles));
        log.n(f.flags);
    }
    log.n(w.textures.len() as u32);
    for t in &w.textures {
        log.bytes(&t.name);
        log.n(t.width);
        log.n(t.height);
        log.bytes(&t.pixels);
    }
    log.bytes(&w.lighting);
    log.bytes(&w.colors);
    log.n(w.models.len() as u32);
    for m in &w.models {
        log.n(m.start as u32);
        log.n(m.len() as u32);
    }
    log.n(w.spawn.is_some().into());
    if let Some(spawn) = w.spawn {
        log.v(&spawn.origin);
        log.f(spawn.yaw);
    }
    log.bytes(&w.sky);
}

/// A place in the world, and what else is there: doors moved a bit, and players.
fn scene(map: &Collision, r: &mut Random) -> (Vec3, Vec<Physent>) {
    let [mins, maxs] = map.bounds(0).unwrap_or_default();
    let mut at = [0.0; 3];
    for _ in 0..60 {
        for k in 0..3 {
            at[k] = r.between(mins[k], maxs[k]);
        }
        if map.fits(&[Physent::WORLD], at) {
            break;
        }
    }
    let mut ents = vec![Physent::WORLD];
    for model in 1..map.models() {
        let mut origin = [0.0; 3];
        if r.below(3) == 0 {
            for k in &mut origin {
                *k = r.between(-64.0, 64.0);
            }
        }
        let shape = Shape::Model(model);
        ents.push(Physent { shape, origin });
    }
    for _ in 0..r.below(4) {
        let mut origin = at;
        for k in &mut origin {
            *k += r.between(-120.0, 120.0);
        }
        let shape = Shape::Player;
        ents.push(Physent { shape, origin });
    }
    (at, ents)
}

fn traces(log: &mut Log, map: &Collision, r: &mut Random) {
    let (at, ents) = scene(map, r);
    for _ in 0..40 {
        let (mut from, mut to) = (at, at);
        for k in 0..3 {
            from[k] += r.between(-100.0, 100.0);
            to[k] += r.between(-900.0, 900.0);
        }
        for t in [map.trace(&ents, from, to), map.trace_line(&ents, from, to)] {
            log.n(t.allsolid.into());
            log.n(t.startsolid.into());
            log.f(t.fraction);
            log.v(&t.endpos);
            log.v(&t.normal);
            log.n(t.ent.map_or(u32::MAX, |e| e as u32));
        }
        log.n(map.world_contents(to) as u32);
        log.n(map.point_contents(&ents, to) as u32);
        log.n(u32::from_le_bytes(map.ambient(to)));
        log.n(map.fits(&ents, from).into());
    }
}

fn movevars(r: &mut Random) -> Movevars {
    let mut m = Movevars {
        gravity: 800.0,
        stopspeed: 100.0,
        maxspeed: 320.0,
        spectatormaxspeed: 500.0,
        accelerate: 10.0,
        airaccelerate: 0.7,
        wateraccelerate: 10.0,
        friction: 4.0,
        waterfriction: 4.0,
        entgravity: 1.0,
        bunnyspeedcap: 0.0,
        ktjump: 1.0,
        slidefix: false,
        airstep: false,
        pground: false,
        rampjump: false,
    };
    m.slidefix = r.below(3) == 0;
    m.airstep = r.below(3) == 0;
    m.pground = r.below(3) == 0;
    m.rampjump = r.below(3) == 0;
    if r.below(3) == 0 {
        m.bunnyspeedcap = r.between(0.5, 2.0);
    }
    if r.below(3) == 0 {
        m.ktjump = r.between(0.0, 1.5);
    }
    if r.below(4) == 0 {
        m.gravity = r.between(100.0, 1000.0);
        m.maxspeed = r.between(200.0, 500.0);
        m.accelerate = r.between(5.0, 15.0);
        m.friction = r.between(1.0, 8.0);
    }
    m
}

fn run(log: &mut Log, map: &Collision, r: &mut Random, steps: u32) {
    let (at, ents) = scene(map, r);
    let vars = movevars(r);
    let mut s = State {
        origin: at,
        kind: [PmType::Normal, PmType::Dead, PmType::Fly, PmType::None]
            [[0, 0, 0, 0, 0, 0, 0, 1, 2, 3][r.below(10) as usize]],
        ..Default::default()
    };
    for k in &mut s.velocity {
        *k = r.between(-400.0, 400.0);
    }
    let mut c = Command {
        msec: [2.0, 4.0, 7.0, 13.0, 13.0, 77.0][r.below(6) as usize],
        ..Default::default()
    };
    let (mut fly, mut fly_velocity) = (at, [0.0; 3]);
    let mut turn = 0.0;
    for step in 0..steps {
        if step % 16 == 0 {
            // other keys, and the mouse another way
            c.forward = [0.0, 400.0, 400.0, -400.0, 800.0][r.below(5) as usize];
            c.side = [0.0, 400.0, -400.0, 127.0][r.below(4) as usize];
            c.up = [0.0, 0.0, 0.0, 200.0, -200.0][r.below(5) as usize];
            turn = r.between(-6.0, 6.0);
            c.angles[0] = r.between(-80.0, 80.0);
            c.angles[2] = [0.0, 0.0, 3.0][r.below(3) as usize];
        }
        if step % 8 == 4 {
            // the server's answer: a whole eighth, at times a bit into a wall or the floor
            for k in &mut s.origin {
                *k = (*k * 8.0).floor() / 8.0;
            }
            if r.below(3) == 0 {
                let k = r.below(3) as usize;
                s.origin[k] += r.between(-8.0, 8.0);
            }
        }
        c.angles[1] += turn;
        c.buttons = r.below(4) as u8;
        player_move(map, &ents, &vars, &c, &mut s);
        log.v(&s.origin);
        log.v(&s.velocity);
        log.n(s.onground.into());
        log.n(s.ground.map_or(u32::MAX, |e| e as u32));
        log.n(s.jump_held.into());
        log.f(s.waterjumptime);
        log.n(s.waterlevel.into());
        log.n(s.watertype as u32);
        spectator_move(&vars, &c, &mut fly, &mut fly_velocity);
        log.v(&fly);
        log.v(&fly_velocity);
    }
}

fn load(log: &mut Log, file: &[u8]) -> Option<Collision> {
    log.n(is_valid(file).into());
    let sums = checksums(file).ok();
    log.n(sums.is_some().into());
    let sums = sums.unwrap_or_default();
    log.n(sums.all);
    log.n(sums.geometry);
    log.n(client_checksum("maps/dm3.bsp", sums.geometry));
    log_world(log, World::load(file).ok().as_ref());
    let map = Collision::load(file).ok();
    log.n(map.is_some().into());
    if let Some(map) = &map {
        log.n(map.models() as u32);
        for model in 0..map.models() {
            log.v(map.bounds(model).unwrap_or_default().as_flattened());
        }
    }
    map
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let seed: u64 = args.next().ok_or("no SEED")?.parse()?;
    let runs: u32 = args.next().ok_or("no RUNS")?.parse()?;
    let show = args.next_if(|a| a.starts_with('-'));
    let show = show.map(|a| a[1..].parse()).transpose()?;
    let mut log = Log {
        record: 0,
        show,
        sum: 0xcbf2_9ce4_8422_2325,
        names: String::new(),
    };
    for (i, path) in args.enumerate() {
        let file = std::fs::read(&path)?;
        log.names = path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .replace(' ', "_");
        let r = &mut Random(seed.wrapping_mul(1_000_003).wrapping_add(i as u64));
        let map = load(&mut log, &file);
        log.end(if map.is_some() { "load" } else { "refused" });
        if let Some(map) = &map {
            for _ in 0..runs {
                traces(&mut log, map, r);
                log.end("traces");
                run(&mut log, map, r, 256);
                log.end("run");
            }
        }
        for _ in 0..if file.len() < 200_000 { 60 } else { 2 } {
            // the same map, damaged
            let mut file = file.clone();
            for _ in 0..1 + r.below(4) {
                let header = r.below(4) == 0;
                let at = r.below(if header { 124 } else { file.len() as u32 }) as usize;
                file[at] = r.below(256) as u8;
            }
            let map = load(&mut log, &file);
            if let Some(map) = &map {
                traces(&mut log, map, r);
                run(&mut log, map, r, 32);
            }
            log.end(if map.is_some() { "damaged" } else { "refused" });
        }
    }
    Ok(())
}
