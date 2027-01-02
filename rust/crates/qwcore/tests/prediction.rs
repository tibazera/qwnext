//! The prediction and smoothing cases of `tests/test_main.cpp`. The long games are compared by `tools/compat/check_motion.py`.

#![allow(clippy::unwrap_used)] // the map of boxes is made here

mod boxes;

use boxes::box_map;
use qwcore::client::commands::Commands;
use qwcore::client::motion::{Lerp, Motion, OwnView, View};
use qwcore::client::prediction::{
    PendingMoves, SafeStrafe, Solids, movevars, pmove_cmd, pmove_state, predict_own,
    write_delta_usercmd,
};
use qwcore::proto::Writer;
use qwcore::proto::checksum::sequence_crc;
use qwcore::proto::entities::{Entity, Player};
use qwcore::proto::protocol::{Extensions, Usercmd};
use qwcore::proto::svc::{Parser, ServerData};
use qwcore::world::collision::{Collision, Physent};
use qwcore::world::pmove::{PmType, PmoveState, player_move};

fn parser(models: &[&str]) -> Parser {
    Parser {
        models: models.iter().map(|m| m.as_bytes().to_vec()).collect(),
        server: Some(ServerData {
            extensions: Extensions::default(),
            servercount: 1,
            gamedir: b"qw".to_vec(),
            player: 0,
            spectator: false,
            level: Vec::new(),
            movevars: [800.0, 100.0, 320.0, 500.0, 10.0, 0.7, 10.0, 4.0, 4.0, 1.0],
        }),
        ..Parser::default()
    }
}

fn bytes_of(from: &Usercmd, to: &Usercmd, msec: u8) -> Vec<u8> {
    let mut w = Writer::default();
    write_delta_usercmd(&mut w, from, to, msec);
    w.bytes
}

#[test]
fn commands_are_written_as_deltas() {
    let none = Usercmd::default();
    assert_eq!(bytes_of(&none, &none, 13), [0, 13]);
    let mut to = Usercmd {
        angles: [0.0, 90.0, 0.0],
        forward: 400,
        buttons: 2,
        ..none
    };
    assert_eq!(
        bytes_of(&none, &to, 13),
        [128 | 4 | 32, 0x00, 0x40, 0x90, 0x01, 2, 13]
    );
    to.angles[0] = -10.0; // wraps to 16 bits
    let b = bytes_of(&none, &to, 1);
    assert_eq!(b[0], 1 | 128 | 4 | 32);
    assert!(f32::from(i16::from_le_bytes([b[1], b[2]])) * 360.0 / 65536.0 < -9.9);
}

#[test]
fn taps_and_impulses_go_out_once() {
    let typed = |buttons, impulse| Usercmd {
        buttons,
        impulse,
        ..Usercmd::default()
    };
    let mut c = Commands::new(13);
    let mut sequence = 0;
    let mut send = |c: &mut Commands| {
        sequence += 1;
        let mut w = Writer::default();
        c.write_move(&mut w, sequence, true, 0, 250, 0.0);
        assert_eq!((w.bytes[0], w.bytes[2]), (3, 100));
        assert_eq!(w.bytes[1], sequence_crc(&w.bytes[2..], sequence));
        let cmd = c.sent(sequence).0;
        (cmd.buttons, cmd.impulse)
    };
    c.set(typed(2, 7)); // pressed and let go between two sends, and two impulses
    c.set(typed(0, 2));
    assert_eq!(send(&mut c), (2, 7));
    c.set(typed(0, 0));
    assert_eq!(send(&mut c), (0, 2));
    c.set(typed(2, 0));
    assert_eq!(send(&mut c), (2, 0));
    c.set(typed(2, 0)); // only held: let go before the send, it is not sent once more
    c.set(typed(0, 0));
    assert_eq!(send(&mut c), (0, 0));
    let p = c.pending(2, 4, -3.0, 0);
    assert_eq!((p.cmds.len(), p.sequence, p.ms), (3, 4, 0.0));
    assert_eq!(p.cmds[1].cmd.buttons, 2);
    assert!(c.pending(-500, 4, 0.0, 0).cmds.len() <= 63);
}

#[test]
fn a_turn_by_the_server_turns_what_was_sent() {
    let mut c = Commands::new(13);
    for q in 1..=3 {
        c.set(Usercmd {
            angles: [0.0, 10.0 * q as f32, 0.0],
            forward: 400,
            ..Usercmd::default()
        });
        c.write_move(&mut Writer::default(), q, true, 0, 0, 0.0);
    }
    let mut set = c.clone();
    // the answered one looked at 10 and now looks at 100: 90 more, and how far we turned since goes along
    assert!((c.turned(100.0, 1, 1, 3) - 120.0).abs() < 0.01);
    let u = c.sent(3).0;
    assert!(u.forward.abs() <= 1 && u.side == -400);
    assert_eq!(c.sent(1).0.forward, 400);
    assert_eq!(set.turned(100.0, 2, 1, 3), 100.0);
    assert_eq!(set.sent(2).0.angles[1], 100.0);
}

#[test]
fn safe_strafe_counts_as_the_server_does() {
    let mut dice = 7u32;
    let mut roll = || {
        dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
        (dice >> 8) as i32
    };
    for least in 0..5 {
        let mut ours = SafeStrafe::default();
        let (mut pending, mut stops, mut last, mut key) = (0, 0, 0, 0);
        for _ in 0..4000 {
            if roll() % 3 == 0 {
                key = roll() % 3 - 1;
            }
            let mut v = key;
            if least > 0 {
                // ezquakesv, SV_ApplySafestrafe
                if pending > 0 {
                    v = 0;
                    pending -= 1;
                    stops += 1;
                } else if v != 0 && last != 0 && v != last {
                    v = 0;
                    pending = least - 1;
                    stops = 1;
                } else if v != 0 && last == 0 {
                    if stops < least {
                        v = 0;
                        stops += 1;
                        pending = least - stops;
                    } else {
                        stops = 0;
                    }
                } else if v == 0 {
                    stops += 1;
                }
                last = v;
            }
            assert_eq!(ours.next(key as i16 * 400, least), v as i16 * 400);
        }
    }
}

#[test]
fn the_state_of_a_player_follows_the_flags_the_server_speaks() {
    let mut p = parser(&[""]);
    let with = |flags| Player {
        flags,
        ..Player::default()
    };
    let all = 1 << 22 | 1 << 11;
    let s = pmove_state(&p, &with(all));
    assert!(!s.onground && !s.jump_held && s.kind == PmType::Normal);
    p.set_serverinfo(b"\\*z_ext\\511\\pm_ktjump\\0.5\\pm_pground\\1");
    let s = pmove_state(&p, &with(all));
    assert!(s.onground && s.jump_held);
    assert_eq!(pmove_state(&p, &with(4 << 11)).kind, PmType::Fly);
    assert_eq!(pmove_state(&p, &with(2 << 11)).kind, PmType::None);
    assert_eq!(pmove_state(&p, &with(1 << 9)).kind, PmType::Dead);
    let mv = movevars(&p);
    assert!(mv.ktjump == 0.5 && mv.pground && !mv.slidefix);
    p.set_serverinfo(b"\\pm_pground\\1"); // needs the flag that says who is on the ground
    assert!(!movevars(&p).pground && movevars(&p).ktjump == 1.0);
}

#[test]
fn hostile_numbers_from_the_server_are_harmless() {
    let world = Collision::load(&box_map(b"\x1d\0\0\0")).unwrap();
    let mut p = parser(&["", "*99999999999999999999", "*", "*-3", "*x"]);
    p.valid_sequence = -1;
    p.frames[63].entities = (-2..9)
        .map(|model| Entity {
            number: 1,
            model,
            origin: [f32::NAN, f32::INFINITY, f32::MAX],
            ..Entity::default()
        })
        .collect();
    p.players[0].origin = [f32::NAN; 3];
    p.players[1].sequence = i32::MAX;
    p.players[1].velocity = [f32::INFINITY; 3];
    p.now = f64::MAX;
    let solids = Solids::of(&p);
    assert!(solids.ents.len() >= 2 && solids.ents.len() == solids.numbers.len());
    let mut c = Commands::new(255);
    c.write_move(&mut Writer::default(), i32::MIN, true, i32::MAX, 0, 0.0);
    let moves = c.pending(i32::MIN, i32::MIN + 3, f32::INFINITY, 0);
    predict_own(&p, &world, &solids, &moves, &mut [0.0; 64]);
    let (mut m, mut own) = (Motion::default(), OwnView::default());
    for now in [0.0, 0.01, f64::NAN, 0.02] {
        let v = View {
            playing: true,
            world: Some(&world),
            ..View::default()
        };
        m.frame(&p, now, &v);
        own.frame(&p, &world, &moves, &m);
        p.valid_sequence = p.valid_sequence.wrapping_sub(64);
    }
}

/// Another player on a straight line, each packet 13 ms after the last: how far from the newest one it is drawn.
fn ahead(v: &View<'_>, speed: f32) -> f32 {
    let mut p = parser(&[""]);
    p.pings[0] = 50;
    let mut m = Motion::default();
    for i in 1..=200 {
        p.now = f64::from(i) * 0.013;
        p.players[0].sequence = i;
        p.players[3].sequence = i;
        p.players[3].velocity[0] = speed;
        p.players[3].origin[0] = (f64::from(speed) * p.now) as f32;
        m.frame(&p, p.now, v);
    }
    m.player(3, &p.players[3]).origin[0] - p.players[3].origin[0]
}

#[test]
fn other_players_are_drawn_ahead_as_asked() {
    let playing = || View {
        playing: true,
        ..View::default()
    };
    let full = ahead(&playing(), 320.0);
    assert!(full > 3.0);
    let half = View {
        half: true,
        ..playing()
    };
    assert!((ahead(&half, 320.0) - full / 2.0).abs() < 0.2);
    let scale = View {
        scale: true,
        ..playing()
    };
    assert!((ahead(&scale, 80.0) - ahead(&playing(), 80.0) / 4.0).abs() < 0.2);
    let none = View {
        guess: false,
        ..playing()
    };
    assert!(ahead(&none, 320.0) < -3.0);
}

#[test]
fn a_wrong_guess_goes_away_as_asked() {
    for (lerp, at_once, later) in [
        (Lerp::AtOnce, 20.0, 20.0),
        (Lerp::Evenly, 0.0, 20.0),
        (Lerp::FastThenSlowly, 0.0, 13.0),
    ] {
        let v = View {
            playing: true,
            lerp,
            ..View::default()
        };
        let mut p = parser(&[""]);
        let mut m = Motion::default();
        for i in 1..=50 {
            p.now = f64::from(i) * 0.013;
            p.players[0].sequence = i;
            p.players[3].sequence = i;
            p.players[3].origin[0] = if i == 50 { 20.0 } else { 0.0 };
            m.frame(&p, p.now, &v);
        }
        assert!((m.player(3, &p.players[3]).origin[0] - at_once).abs() < 0.1);
        m.frame(&p, p.now + 0.041, &v);
        assert!((m.player(3, &p.players[3]).origin[0] - later).abs() < 1.0);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Run,
    Lift,
    Shove,
    Teleport,
}

/// Our own player as the window drives it: a frame a millisecond, a command every 13, the server's answer 26 later.
#[test]
fn our_own_eye_moves_smoothly() {
    let world = Collision::load(&box_map(b"\x1d\0\0\0")).unwrap();
    for what in [What::Run, What::Lift, What::Shove, What::Teleport] {
        let on_lift = what == What::Lift;
        let mut p = parser(&["", "maps/box.bsp", "*1"]);
        let mv = movevars(&p);
        let mut sv = PmoveState {
            origin: [if on_lift { 0.0 } else { -400.0 }, 0.0, 24.1],
            ..PmoveState::default()
        };
        let held = Usercmd {
            forward: if on_lift { 0 } else { 400 },
            ..Usercmd::default()
        };
        let (mut m, mut own) = (Motion::default(), OwnView::default());
        let mut c = Commands::new(13);
        c.set(held);
        let mut wire = std::collections::VecDeque::new();
        let (mut next, mut last, mut ack, mut packets, mut jumps) = (0, 0, 0, 0, 0);
        let (mut seen, mut lift) = ([0.0f32; 3], 0.0f32);
        for ms in 0..3000 {
            if ms >= next {
                next += 13;
                last += 1;
                c.write_move(&mut Writer::default(), last, true, 0, 0, 0.0);
                if on_lift {
                    let to = 0.15 * (ms - 200).max(0) as f32; // SV_Push carries who stands on it
                    sv.origin[2] += to - lift;
                    lift = to;
                }
                if last == 79 && what == What::Shove {
                    sv.velocity[2] += 350.0;
                    sv.velocity[0] -= 500.0;
                }
                if last == 79 && what == What::Teleport {
                    sv.origin[0] -= 500.0;
                }
                let door = Physent {
                    model: if on_lift { 1 } else { -1 },
                    origin: [0.0, 0.0, lift],
                    ..Physent::default()
                };
                let ents = [Physent::default(), door];
                player_move(&world, &ents, &mv, &pmove_cmd(&held, 13.0), &mut sv);
                wire.push_back((ms + 26, last, sv, lift));
            }
            while let Some((_, answered, state, lift)) = wire.pop_front_if(|w| w.0 <= ms) {
                ack = answered;
                packets += 1;
                p.now = f64::from(ms) * 0.001;
                p.valid_sequence = packets;
                p.players[0].sequence = packets;
                p.players[0].origin = state.origin.map(|x| (x * 8.0).trunc() / 8.0);
                p.players[0].velocity = state.velocity.map(f32::trunc);
                p.frames[packets as usize & 63].entities = vec![Entity {
                    number: 40,
                    model: if on_lift { 2 } else { 0 },
                    origin: [0.0, 0.0, lift],
                    ..Entity::default()
                }];
            }
            if packets == 0 {
                continue;
            }
            let v = View {
                playing: true,
                world: Some(&world),
                ..View::default()
            };
            m.frame(&p, f64::from(ms) * 0.001, &v);
            let moves = c.pending(ack, last, (13 + ms - next) as f32, 0);
            own.frame(&p, &world, &moves, &m);
            let (dx, dz) = (own.origin[0] - seen[0], own.origin[2] - seen[2]);
            seen = own.origin;
            if ms < 600 {
                continue;
            }
            match what {
                // the step is climbed, not jumped
                What::Run if seen[0] < 480.0 => {
                    assert!(dx > 0.2 && dx < 0.44 && dz > -0.05 && dz < 0.4, "{ms}");
                }
                What::Run => {}
                What::Lift => assert!(dz > 0.05 && dz < 0.25 && dx.abs() < 0.02, "{ms}"),
                What::Shove => assert!(dx.abs() < 1.5 && dz.abs() < 1.5, "{ms}"),
                What::Teleport => {
                    jumps += i32::from(dx.abs() > 100.0);
                    assert!(dx.abs() < 0.5 || dx.abs() > 400.0, "{ms}");
                }
            }
        }
        if what == What::Run {
            assert!(seen[0] > 495.0 && (seen[2] - 40.0).abs() < 0.2);
        }
        assert_eq!(jumps, i32::from(what == What::Teleport));
        p.paused = true; // the server stopped: so does the eye
        m.frame(&p, 3.05, &View::default());
        let moves = PendingMoves {
            held,
            sequence: 9999,
            ms: 90.0,
            ..PendingMoves::default()
        };
        own.frame(&p, &world, &moves, &m);
        assert_eq!(own.origin, seen);
    }
}
