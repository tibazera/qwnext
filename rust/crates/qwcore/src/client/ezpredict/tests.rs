use std::sync::Arc;

use super::*;
use crate::client::config::Config;
use crate::client::motion::Motion;
use crate::fs::Vfs;
use crate::proto::msg::Writer;
use crate::proto::svc::Sound;
use crate::world::collision::tests::box_map;

fn raw(w: &mut Writer, bytes: &[u8]) {
    w.raw(bytes);
}

/// The rocket launcher and the shotgun.
fn setup() -> Vec<u8> {
    let mut w = Writer::new();
    raw(&mut w, &[1, 2]);
    // 7: 0.8 s; at rest, then one frame with the rocket and its sound, then one more
    raw(&mut w, &[WEAPON, 7, 7]);
    w.i16(800);
    w.i16(3);
    raw(&mut w, &[7, 5, 3]);
    raw(&mut w, &[127, (DEFAULT | ATTACK) as u8, 1, 0]);
    raw(&mut w, &[128, (SOUND | PROJECTILE) as u8]);
    for v in [1, 0, 2, 0, 1000, 0] {
        w.i16(v);
    }
    raw(&mut w, &[0, 8, 16, 2, 10]);
    raw(&mut w, &[129, 0, 0, 10]);
    // 2: 0.5 s
    raw(&mut w, &[WEAPON, 7, 2]);
    w.i16(500);
    w.i16(4);
    raw(&mut w, &[2, 0, 1, 127, (DEFAULT | ATTACK) as u8, 0, 0]);
    w.buf
}

fn predictor(map: Option<Collision>) -> EzPredictor {
    let mut config = Config::default();
    for name in ["sound", "beam"] {
        config.set(&format!("cl_predict_weapon{name}"), "1");
    }
    config.set("cl_predict_projectiles", "1");
    config.set("cl_predict_explosions", "1");
    config.set("cl_predict_buffer", "0");
    config.set("cl_nopred_weapon", "0");
    EzPredictor::new(Tools {
        files: Vfs::new(".", b"qw"),
        map,
        settings: Arc::new(config),
    })
}

fn game() -> Parser {
    let mut p = Parser::new();
    let names = |list: &[&[u8]]| list.iter().map(|n| n.to_vec()).collect();
    p.models = names(&[
        b"",
        b"maps/x.bsp",
        b"progs/missile.mdl",
        b"progs/v_rock2.mdl",
    ]);
    p.sounds = names(&[b"", b"weapons/sgun1.wav"]);
    p.serverinfo.insert(b"sv_antilag".to_vec(), b"1".to_vec());
    (p.stats[STAT_HEALTH], p.stats[STAT_ITEMS]) = (100, 32 | 1);
    p
}

/// As the C++ `testWeaponSim`.
#[test]
fn a_weapon_is_played_as_the_server_does() {
    let (mut ez, mut p) = (predictor(None), game());
    let bytes = setup();
    let mut r = Reader::new(&bytes);
    assert!(ez.setup(&mut p, &mut r) && r.eof());
    assert_eq!(ez.take_notes(), [Note::Ready]);
    let mut sim = ez.sim().clone();
    assert!(sim.is_ready(7) && sim.is_ready(2) && !sim.is_ready(3) && !sim.is_ready(99));
    assert_eq!(
        (sim.rules[7].item, sim.rules[7].steps[1].velocity[1]),
        (32, 1000.0)
    );
    sim.items = 32 | 1;
    let mut w = Weapon {
        weapon: 7,
        rockets: 5,
        shells: 5,
        ..Default::default()
    };
    let mut c = Usercmd {
        buttons: 1,
        ..Default::default()
    };
    let mut out = Vec::new();
    for _ in 0..100 {
        sim.run(&mut w, &c, 0.013, true, &mut out); // 1.3 s held: two rockets, 0.8 s apart
    }
    assert_eq!(out.len(), 2);
    assert!((out[1].1.time - out[0].1.time - 0.8).abs() < 0.014);
    c.impulse = 2; // the change waits for the launcher
    sim.run(&mut w, &c, 0.013, true, &mut out);
    (c.impulse, c.buttons) = (0, 0);
    assert_eq!(w.weapon, 7);
    for _ in 0..60 {
        sim.run(&mut w, &c, 0.013, true, &mut out);
    }
    assert_eq!((w.weapon, out.len(), w.frame), (2, 2, 0));
    c.impulse = 7;
    w.rockets = 0; // nothing to shoot with it
    sim.run(&mut w, &c, 0.013, true, &mut out);
    assert_eq!((w.weapon, w.impulse), (2, 0));
}

#[test]
fn a_damaged_message_turns_it_off() {
    let bytes = setup();
    for cut in 0..bytes.len() {
        let mut ez = predictor(None);
        assert!(!ez.setup(&mut game(), &mut Reader::new(&bytes[..cut])));
        assert!(!ez.is_ok() && matches!(ez.take_notes()[..], [Note::Off(_)]));
    }
    // whatever comes, it does not panic
    let mut dice = 1u32;
    for _ in 0..3000 {
        let (mut ez, mut p) = (predictor(None), game());
        ez.setup(&mut p, &mut Reader::new(&bytes));
        let junk = std::iter::repeat_with(|| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 24) as u8
        });
        let mut junk: Vec<u8> = junk.take(40).collect();
        junk[0] %= 5;
        ez.packet(&mut p, 1, 1.0);
        ez.update_entity(&mut p, 3, &mut Reader::new(&junk));
        ez.command(
            &mut p,
            2,
            &mut Usercmd {
                buttons: 1,
                ..Default::default()
            },
            13,
            1.0,
        );
        look(&mut ez, &mut p, &mut Motion::default(), 2, 1.0);
    }
}

fn look(ez: &mut EzPredictor, p: &mut Parser, m: &mut Motion, sequence: i32, now: f64) -> Shown {
    m.frame(p, now, true, None);
    let pending = Pending {
        commands: Vec::new(),
        held: Usercmd::default(),
        msec: 13,
        sequence,
    };
    let f = FrameIn {
        motion: m,
        origin: [0.0; 3],
        velocity: [0.0; 3],
        onground: true,
        angles: [0.0; 3],
        track: Some(0),
        size: [640.0, 480.0],
        in_game: true,
        pending: &pending,
        since: 0.0,
    };
    ez.frame(p, &f)
}

/// One rocket on a line with a ping of 100 ms: seen and heard at once, and never twice.
#[test]
fn a_rocket_is_shown_once() {
    let map = Collision::load(&box_map(&[29, 0, 0, 0])).unwrap();
    let (mut ez, mut p, mut m) = (predictor(Some(map)), game(), Motion::default());
    ez.setup(&mut p, &mut Reader::new(&setup()));
    let weapon = |attack_finished: f32, time: f32| {
        let mut w = Writer::new();
        raw(&mut w, &[STATE, 255, 0, 7, 5, 0, 5, 0]);
        w.f32(attack_finished);
        w.f32(0.0);
        w.u8(0);
        w.f32(time);
        raw(&mut w, &[0, 0, 0]);
        w.buf
    };
    let update = |ez: &mut EzPredictor, p: &mut Parser, number, bytes: &[u8]| {
        let mut r = Reader::new(bytes);
        assert!(ez.update_entity(p, number, &mut r) && r.eof());
    };
    let clock = |q: i32| 1.0 + f64::from(q) * 0.013;
    let (mut most, mut noises, mut keys) = (0, 0, std::collections::BTreeSet::new());
    let mut farthest = 0.0f32;
    for q in 1..=40 {
        let now = clock(q);
        p.now = now;
        p.stats[STAT_TIME] = (now * 1000.0) as i32;
        // the server is 8 commands behind; the shot is the one of number 12
        if q > 8 {
            let acknowledged = q - 8;
            ez.packet(&mut p, acknowledged, now);
            let time = acknowledged as f32 * 0.013;
            let finished = if acknowledged >= 12 {
                12.0 * 0.013 + 0.8
            } else {
                0.0
            };
            update(&mut ez, &mut p, 90, &weapon(finished, time));
            if acknowledged == 13 {
                let event = SoundEvent {
                    entity: 1,
                    channel: 1,
                    sound: Sound::Listed(1),
                    volume: 1.0,
                    attenuation: 1.0,
                    at: [0.0; 3],
                };
                assert!(ez.heard(&mut p, &event, b"weapons/sgun1.wav"));
                let mut w = Writer::new();
                raw(&mut w, &[FLIGHT, 1 | 2 | 8]);
                // with antilag the server starts it where the ping has it by now
                for v in [58.0 + 104.0, 0.0, 16.0, 1000.0, 0.0, 0.0] {
                    w.i16((v * 8.0) as i16);
                }
                w.f32(now as f32);
                w.i16(2);
                w.i16(0);
                w.i16(1);
                update(&mut ez, &mut p, 91, &w.buf);
            }
        }
        let mut c = Usercmd {
            buttons: u8::from(q == 12),
            ..Default::default()
        };
        ez.command(&mut p, q, &mut c, 13, now);
        let v = look(&mut ez, &mut p, &mut m, q, now);
        noises += ez.take_noises().len();
        most = most.max(v.entities.len());
        assert_eq!(v.entities.is_empty(), q < 12, "command {q}");
        for e in &v.entities {
            keys.insert(format!("{:?}", e.who));
            assert!(
                e.origin[0] > farthest - 0.1,
                "command {q}: {} after {farthest}",
                e.origin[0]
            );
            farthest = e.origin[0];
        }
        // the launcher in the hand: at rest, then as it shoots
        assert_eq!(v.weapon.map(|w| w.0), (q > 8).then_some(3));
        assert!(q != 13 || v.weapon == Some((3, 1)));
    }
    assert_eq!((most, noises, keys.len()), (1, 1, 1));
}
