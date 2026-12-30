use super::*;
use crate::world::collision::tests::box_map;

const JUMP: u8 = 2;

fn map() -> Collision {
    Collision::load(&box_map(&[29, 0, 0, 0])).unwrap()
}

fn step(map: &Collision, vars: &Movevars, s: &mut State, forward: f32, buttons: u8) {
    let command = Command {
        forward,
        buttons,
        msec: 13.0,
        ..Default::default()
    };
    player_move(map, &[Physent::WORLD], vars, &command, s);
}

fn standing() -> State {
    State {
        origin: [0.0, 0.0, 24.0],
        ..Default::default()
    }
}

#[test]
fn a_free_run_goes_as_far_as_its_speed_says() {
    let (map, vars) = (map(), Movevars::default());
    for way in [400.0, -400.0] {
        let mut s = State {
            origin: [-300.07, -7.03, 24.0],
            ..Default::default()
        };
        for _ in 0..60 {
            let x = s.origin[0];
            step(&map, &vars, &mut s, way, 0);
            assert!((s.origin[0] - x - s.velocity[0] * 0.013).abs() < 0.002);
            assert!((s.origin[1] + 7.03).abs() < 0.001);
        }
        assert!(s.velocity[0].abs() > 300.0);
    }
}

/// Tap, press again in the air and hold: it jumps again as it lands, and only then.
#[test]
fn a_held_button_jumps_once_more() {
    let (map, vars) = (map(), Movevars::default());
    let mut s = standing();
    let (mut jumps, mut landed) = (0, 0);
    for i in 0..160 {
        let was_down = s.onground;
        let held = i < 3 || (i > 20 && i < 159);
        step(&map, &vars, &mut s, 0.0, if held { JUMP } else { 0 });
        jumps += u32::from(s.velocity[2] > 250.0);
        landed += u32::from(s.onground && !was_down && i > 3);
    }
    assert_eq!((jumps, landed, s.onground), (2, 2, true));
}

#[test]
fn a_jump_while_still_falling_is_a_whole_jump() {
    let mut s = State {
        origin: [0.0, 0.0, 24.5],
        velocity: [0.0, 0.0, -250.0],
        ..Default::default()
    };
    step(&map(), &Movevars::default(), &mut s, 0.0, JUMP);
    assert!((s.velocity[2] - (270.0 - 800.0 * 0.013)).abs() < 0.1);
}

#[test]
fn a_jump_against_a_step_climbs_it_with_airstep() {
    let vars = Movevars {
        airstep: true,
        pground: true,
        ..Default::default()
    };
    let map = map();
    let mut s = State {
        onground: true,
        ..standing()
    };
    for i in 0..300 {
        let buttons = if i % 40 < 20 { JUMP } else { 0 };
        step(&map, &vars, &mut s, 400.0, buttons);
    }
    assert!(s.origin[0] > 495.0 && s.origin[2] >= 39.9);
}

#[test]
fn only_the_server_moves_some() {
    let mut s = State {
        kind: PmType::None,
        origin: [0.0, 0.0, 100.0],
        velocity: [50.0; 3],
        ..Default::default()
    };
    step(&map(), &Movevars::default(), &mut s, 400.0, JUMP);
    assert_eq!((s.origin, s.velocity), ([0.0, 0.0, 100.0], [50.0; 3]));
}

/// A spectator speeds up to the server's limit, flies where they look and stops when the keys are let go.
#[test]
fn a_spectator_flies() {
    let vars = Movevars::default();
    let (mut at, mut v) = ([0.0; 3], [0.0; 3]);
    let mut fly = Command {
        angles: [0.0, 90.0, 0.0],
        forward: 800.0,
        msec: 10.0,
        ..Default::default()
    };
    (0..100).for_each(|_| spectator_move(&vars, &fly, &mut at, &mut v));
    assert!(v[1] > 400.0 && v[1] <= vars.spectatormaxspeed + 1.0);
    assert!(at[0].abs() < 1.0 && at[1] > 300.0);
    fly.forward = 0.0;
    (0..200).for_each(|_| spectator_move(&vars, &fly, &mut at, &mut v));
    assert_eq!(v[1], 0.0);
}
