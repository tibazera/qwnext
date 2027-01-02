//! The collision and movement cases of `tests/test_main.cpp`, on its map of boxes.

#![allow(clippy::unwrap_used)] // the map of boxes is made here

use qwcore::world::collision::{Collision, CollisionError, PLAYER_BOX, Physent};
use qwcore::world::pmove::{Movevars, PmType, PmoveCmd, PmoveState, player_move, spectator_move};

/// Floor at z 0, a 16-unit step at x 128, a wall at x 512. Model 1 is a lift: 160 wide, its top at its origin.
fn box_map(magic: &[u8; 4]) -> Vec<u8> {
    let (wide, node_rest, leaf_rest) = match magic {
        b"BSP2" => (true, 32, 40),
        b"2PSB" => (true, 20, 28),
        _ => (false, 16, 24),
    };
    let mut planes: Vec<u8> = Vec::new();
    let mut branch = |axis: usize, dist: f32, front: i32, back: i32, rest: usize| {
        let number = (planes.len() / 20) as i32;
        for k in 0..3 {
            planes.extend(f32::from(u8::from(k == axis)).to_le_bytes());
        }
        planes.extend(dist.to_le_bytes());
        planes.extend((axis as i32).to_le_bytes());
        let mut b = number.to_le_bytes().to_vec();
        for child in [front, back] {
            if wide {
                b.extend(child.to_le_bytes());
            } else {
                b.extend((child as i16).to_le_bytes());
            }
        }
        b.resize(b.len() + rest, 0);
        b
    };
    let mut nodes = Vec::new();
    for (axis, dist, front, back) in [
        (0, 512.0, -1, 1),
        (0, 128.0, 2, 3),
        (2, 16.0, -2, -1),
        (2, 0.0, -2, -1),
    ] {
        nodes.extend(branch(axis, dist, front, back, node_rest));
    }
    let mut clips = Vec::new();
    for (axis, dist, front, back) in [
        (0, 496.0, -2, 1),
        (0, 112.0, 2, 3),
        (2, 40.0, -1, -2),
        (2, 24.0, -1, -2),
    ] {
        clips.extend(branch(axis, dist, front, back, 0));
    }
    let (lo, hi) = ([-80.0f32, -80.0, -8.0], [80.0f32, 80.0, 0.0]);
    for k in 0..3 {
        let at = k as i32 * 2;
        let (down, up) = ([16.0, 16.0, 32.0][k], [16.0, 16.0, 24.0][k]);
        nodes.extend(branch(k, hi[k], -2, 5 + at, node_rest));
        nodes.extend(branch(
            k,
            lo[k],
            if k < 2 { 6 + at } else { -1 },
            -2,
            node_rest,
        ));
        clips.extend(branch(k, hi[k] + up, -1, 5 + at, 0));
        clips.extend(branch(
            k,
            lo[k] - down,
            if k < 2 { 6 + at } else { -2 },
            -1,
            0,
        ));
    }
    let mut leaves = (-2i32).to_le_bytes().to_vec(); // leaf 0 (child -1) solid, leaf 1 (child -2) empty
    leaves.resize(leaves.len() + leaf_rest, 0);
    leaves.extend((-1i32).to_le_bytes());
    leaves.resize(leaves.len() + leaf_rest - 4, 0);
    leaves.extend([10, 20, 30, 40]);
    let mut models = Vec::new();
    for (head, mins, maxs) in [(0i32, [0.0; 3], [0.0; 3]), (4, lo, hi)] {
        for v in mins.into_iter().chain(maxs).chain([0.0; 3]) {
            models.extend(v.to_le_bytes());
        }
        for v in [head, head, -1, -1, 0, 0, 0] {
            models.extend(v.to_le_bytes());
        }
    }
    let mut lumps = vec![Vec::new(); 15];
    (lumps[1], lumps[5], lumps[9], lumps[10], lumps[14]) = (planes, nodes, clips, leaves, models);
    let mut out = magic.to_vec();
    let mut at = 124;
    for l in &lumps {
        out.extend((at as i32).to_le_bytes());
        out.extend((l.len() as i32).to_le_bytes());
        at += l.len();
    }
    out.extend(lumps.concat());
    out
}

const BSP29: &[u8; 4] = b"\x1d\0\0\0";
const WORLD: Physent = Physent {
    model: 0,
    origin: [0.0; 3],
};

fn near(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() < by
}

fn lump_start(b: &[u8], lump: usize) -> usize {
    u32::from_le_bytes(*b[4 + lump * 8..].first_chunk().unwrap()) as usize
}

#[test]
fn traces_stop_at_the_boxes_in_every_format() {
    for magic in [BSP29, b"BSP2", b"2PSB"] {
        let c = Collision::load(&box_map(magic)).unwrap();
        assert_eq!(c.models(), 2);
        let (top, bottom) = ([0.0, 0.0, 200.0], [0.0, 0.0, -200.0]);
        assert_eq!(c.ambient(&top), [10, 20, 30, 40]);
        assert_eq!(c.ambient(&bottom), [0; 4]);
        assert!(near(
            c.trace_line(&[WORLD], &top, &bottom).endpos[2],
            0.0,
            0.1
        ));
        assert!(near(c.trace(&[WORLD], &top, &bottom).endpos[2], 24.0, 0.1));
        let lift = [
            WORLD,
            Physent {
                model: 1,
                origin: [0.0, 0.0, 64.0],
            },
        ];
        let t = c.trace_line(&lift, &top, &bottom);
        assert!(near(t.endpos[2], 64.0, 0.1) && t.ent == Some(1));
        assert!(near(c.trace(&lift, &top, &bottom).endpos[2], 88.0, 0.1));
        // Two boxes 32 wide touch 32 apart; a line goes through.
        let player = [
            WORLD,
            Physent {
                model: PLAYER_BOX,
                origin: [100.0, 0.0, 24.5],
            },
        ];
        let (left, right) = ([0.0, 0.0, 24.5], [105.0, 0.0, 24.5]);
        let t = c.trace(&player, &left, &right);
        assert!(near(t.endpos[0], 68.0, 0.1) && t.ent == Some(1));
        assert_eq!(c.trace_line(&player, &left, &right).fraction, 1.0);
        // A model the map does not have stops nothing.
        let nothing = [
            Physent {
                model: 9,
                origin: [0.0; 3],
            },
            Physent {
                model: -7,
                origin: [0.0; 3],
            },
        ];
        assert_eq!(c.trace(&nothing, &top, &bottom).fraction, 1.0);
    }
}

#[test]
fn a_damaged_map_is_an_error() {
    assert_eq!(Collision::load(&[]).unwrap_err(), CollisionError::Format);
    let mut empty = vec![0; 124];
    empty[0] = 29;
    assert_eq!(Collision::load(&empty).unwrap_err(), CollisionError::Lump);
    empty[0] = 30;
    assert_eq!(Collision::load(&empty).unwrap_err(), CollisionError::Format);
    let good = box_map(BSP29);
    for len in 0..good.len() {
        assert!(Collision::load(&good[..len]).is_err(), "cut at {len}");
    }
    // A clipnode that leads to itself: refused, not walked for ever.
    let mut endless = good.clone();
    let clips = lump_start(&endless, 9);
    endless[clips + 4..clips + 6].fill(0);
    assert_eq!(
        Collision::load(&endless).unwrap_err(),
        CollisionError::Endless
    );
    // A plane whose axis is no axis: not used as an index.
    let mut odd = good;
    let planes = lump_start(&odd, 1);
    for i in 0..4 {
        odd[planes + i * 20 + 16..][..4].copy_from_slice(&(-100_000_000i32).to_le_bytes());
    }
    let t = Collision::load(&odd).unwrap().trace_line(
        &[WORLD],
        &[0.0, 0.0, 200.0],
        &[0.0, 0.0, -200.0],
    );
    assert!(near(t.endpos[2], 0.0, 0.1));
}

struct Runner {
    world: Collision,
    mv: Movevars,
    s: PmoveState,
}

impl Runner {
    fn at(origin: [f32; 3]) -> Self {
        Self {
            world: Collision::load(&box_map(BSP29)).unwrap(),
            mv: Movevars::default(),
            s: PmoveState {
                origin,
                ..PmoveState::default()
            },
        }
    }
    fn go(&mut self, forward: f32, buttons: u8) {
        let cmd = PmoveCmd {
            forward,
            buttons,
            msec: 13.0,
            ..PmoveCmd::default()
        };
        player_move(&self.world, &[WORLD], &self.mv, &cmd, &mut self.s);
    }
}

#[test]
fn a_free_run_goes_as_far_as_its_speed_says() {
    for way in [400.0, -400.0] {
        let mut r = Runner::at([-300.07, -7.03, 24.0]);
        for _ in 0..60 {
            let x = r.s.origin[0];
            r.go(way, 0);
            assert!(near(r.s.origin[0] - x, r.s.velocity[0] * 0.013, 0.002));
            assert!(near(r.s.origin[1], -7.03, 0.001));
        }
        assert!(r.s.velocity[0].abs() > 300.0);
    }
}

#[test]
fn a_held_jump_waits_for_the_ground_once() {
    let mut r = Runner::at([0.0, 0.0, 24.0]);
    let (mut jumps, mut landed) = (0, 0);
    for i in 0..160 {
        // Tap, press again in the air and hold: it jumps again as it lands, and only then.
        let was_down = r.s.onground;
        r.go(
            0.0,
            if i < 3 || (21..159).contains(&i) {
                2
            } else {
                0
            },
        );
        jumps += i32::from(r.s.velocity[2] > 250.0);
        landed += i32::from(r.s.onground && !was_down && i > 3);
    }
    assert!(jumps == 2 && landed == 2 && r.s.onground);
}

#[test]
fn a_jump_while_still_falling_is_a_whole_jump() {
    let mut r = Runner::at([0.0, 0.0, 24.5]);
    r.s.velocity[2] = -250.0;
    r.go(0.0, 2);
    assert!(near(r.s.velocity[2], 270.0 - 800.0 * 0.013, 0.1));
}

#[test]
fn airstep_climbs_the_step_and_the_wall_stops() {
    let mut r = Runner::at([0.0, 0.0, 24.0]);
    r.mv.airstep = true;
    r.mv.pground = true;
    r.s.onground = true;
    for i in 0..300 {
        r.go(400.0, if i % 40 < 20 { 2 } else { 0 });
    }
    assert!(r.s.origin[0] > 495.0 && r.s.origin[2] >= 39.9);
}

#[test]
fn a_command_without_a_sane_length_moves_nothing() {
    let mut r = Runner::at([0.0, 0.0, 100.0]);
    let before = r.s;
    for msec in [f32::NAN, f32::INFINITY, 1.0e30] {
        let cmd = PmoveCmd {
            msec,
            ..PmoveCmd::default()
        };
        player_move(&r.world, &[WORLD], &r.mv, &cmd, &mut r.s);
        assert_eq!(r.s, before);
    }
    r.s.kind = PmType::None; // only the server moves it
    r.go(400.0, 0);
    assert_eq!(r.s.origin, before.origin);
}

#[test]
fn a_spectator_speeds_up_and_stops() {
    let mv = Movevars::default();
    let (mut at, mut v) = ([0.0; 3], [0.0; 3]);
    let mut fly = PmoveCmd {
        angles: [0.0, 90.0, 0.0],
        forward: 800.0,
        msec: 10.0,
        ..PmoveCmd::default()
    };
    for _ in 0..100 {
        spectator_move(&mv, &fly, &mut at, &mut v);
    }
    assert!(v[1] > 400.0 && v[1] <= mv.spectatormaxspeed + 1.0);
    assert!(at[0].abs() < 1.0 && at[1] > 300.0);
    fly.forward = 0.0;
    for _ in 0..200 {
        spectator_move(&mv, &fly, &mut at, &mut v);
    }
    assert_eq!(v[1], 0.0);
}
