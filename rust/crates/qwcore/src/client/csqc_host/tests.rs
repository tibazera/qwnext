use super::*;
use crate::client::motion::Motion;
use crate::client::predict::Pending;
use crate::fs::Vfs;
use crate::proto::svc::Sound;

const HOST: &[u8] = include_bytes!("../../../../../../tests/csqc/host.dat");

fn settings(value: &str) -> Arc<Config> {
    let mut config = Config::default();
    config.set("test_setting", value);
    config.set("server_password", "secret");
    Arc::new(config)
}

fn tools() -> Tools {
    Tools {
        files: Vfs::new(".", b"qw"),
        map: None,
        settings: settings("4"),
    }
}

/// `tests/csqc/host.qc`, as in the C++ `testCsqcHost`.
#[test]
fn a_module_sees_the_game_and_shows_it() {
    let mut p = Parser::new();
    p.now = 1.0;
    p.models = [&b""[..], b"maps/x.bsp", b"progs/thing.mdl"]
        .map(<[u8]>::to_vec)
        .to_vec();
    p.serverinfo.insert(b"sv_antilag".to_vec(), b"1".to_vec());
    p.stat_numbers[15] = 80.0;
    p.stats[15] = 80;
    let mut h = CsqcHost::new(HOST, &mut p, tools()).unwrap();
    h.packet(&mut p, 4, 1.0);
    let mut c = Usercmd {
        buttons: 1,
        ..Default::default()
    };
    h.command(&mut p, 9, &mut c, 13, 1.0);
    assert_eq!(c.buttons, 3); // the module may change what is sent

    let mut motion = Motion::default();
    let pending = Pending {
        commands: Vec::new(),
        held: Usercmd::default(),
        msec: 13,
        sequence: 9,
    };
    let mut show = |h: &mut CsqcHost, p: &mut Parser, now: f64| {
        motion.frame(p, now, true, None);
        let f = FrameIn {
            motion: &motion,
            origin: [100.0, 0.0, 0.0],
            velocity: [0.0; 3],
            onground: false,
            angles: [0.0; 3],
            track: None,
            size: [640.0, 480.0],
            in_game: true,
            pending: &pending,
            since: 7.0,
        };
        h.frame(p, &f)
    };
    let v = show(&mut h, &mut p, 1.0);
    assert!(h.is_ok() && v.drawn && v.engine_entities && !v.engine_weapon);
    assert_eq!((v.entities.len(), v.weapons.len()), (1, 1));
    let e = &v.entities[0];
    assert_eq!((&e.model[..], e.frame), (&b"progs/thing.mdl"[..], 1));
    assert_eq!(e.origin, [45.0, 51.0, 2.0]);
    // the command being typed, the one sent, none after
    assert_eq!(e.angles, [7.0, 3.0, 4.0]);
    assert_eq!(v.weapons[0].origin, [1.0, 2.0, 3.0]);
    assert!(v.moved && v.origin == [100.0, 0.0, 10.0]);
    assert_eq!((p.set_angle_count, p.set_angles[1]), (1, 90.0));
    let light = &v.lights[0];
    assert_eq!((light.radius, light.color), (200.0, [2.0, 1.0, 0.0]));
    let trail = &v.trails[0];
    assert_eq!((trail.flags, trail.to[0]), (mdl::ROCKET, 10.0));
    let beam = p.beams.iter().find(|b| b.end_time > 1.0).unwrap();
    assert!(beam.entity > RD_MAX_EDICTS as i32 && beam.kind == 2);
    let noises = h.take_noises();
    assert_eq!(noises.len(), 1);
    assert_eq!(
        (&noises[0].name[..], noises[0].volume),
        (&b"b.wav"[..], 0.5)
    );
    assert!(noises[0].entity < 0 && h.take_noises().is_empty());

    let sound = |entity| SoundEvent {
        entity,
        channel: 1,
        sound: Sound::Listed(1),
        volume: 1.0,
        attenuation: 1.0,
        at: [0.0; 3],
    };
    assert!(h.heard(&mut p, &sound(7), b"a.wav"));
    assert!(!h.heard(&mut p, &sound(8), b"a.wav"));
    // the module may keep the view as it is
    assert!(!h.turned(&mut p, [0.0, 90.0, 0.0]));
    assert!(h.turned(&mut p, [0.0, 45.0, 0.0]));

    h.use_settings(settings("9")); // changed while playing
    assert!(show(&mut h, &mut p, 2.0).entities.is_empty()); // its predraw said no
    let v = show(&mut h, &mut p, 2.1);
    assert_eq!(v.entities[0].origin[0], 95.0);
    assert!(h.take_notes().is_empty());
}

#[test]
fn passwords_are_not_for_the_server() {
    let s = settings("4");
    assert_eq!(setting(&s, "test_setting"), "4");
    assert_eq!(setting(&s, "Server_Password"), "");
    assert_eq!(setting(&s, "r_drawviewmodelinvis"), "1");
}
