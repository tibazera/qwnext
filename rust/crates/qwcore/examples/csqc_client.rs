use qwcore::{
    client::{
        csqc::{CsqcHost, EzPredictor, Frame, Host, Sound},
        motion::Motion,
        prediction::PendingMoves,
    },
    csqc::{Vm, VmError},
    fs::Vfs,
    proto::{
        Reader,
        effects::Temporary,
        protocol::Usercmd,
        svc::{GameStream, Parser, ServerData},
    },
    world::collision::Collision,
};
use std::io::{self, BufRead};

fn vec(v: [f32; 3]) {
    for x in v {
        print!(" {}", x.to_bits())
    }
}
fn snapshot(v: &Vm<Host>) -> Result<(), VmError> {
    print!(" |{}", v.strings());
    for x in v.globals() {
        print!(" {x}")
    }
    for e in 0..v.edict_count() {
        print!(" e{}", u8::from(v.alive(e)));
        for k in 0..v.field_words() {
            print!(" {}", v.ei(e, k)?)
        }
    }
    Ok(())
}
fn predict(mut h: Host, mut r: Reader<'_>) -> Result<(), Box<dyn std::error::Error>> {
    h.parser.stats[0] = 100;
    h.parser.sounds = vec![vec![], b"shot.wav".to_vec()];
    h.cvar = Box::new(|n| {
        if matches!(
            n,
            "cl_predict_weaponsound" | "cl_predict_projectiles" | "cl_predict_beam"
        ) {
            "1".into()
        } else {
            "0".into()
        }
    });
    let mut ez = EzPredictor::new(h);
    ez.setup(&mut r)?;
    ez.packet(1, 1.);
    ez.update_entity(100, &mut r)?;
    let mut motion = Motion::default();
    let f = Frame {
        origin: [0., 0., 24.],
        ..Default::default()
    };
    for q in 2..30 {
        let now = 1. + f64::from(q) * 0.013;
        let c = Usercmd {
            buttons: u8::from(q < 19),
            ..Default::default()
        };
        ez.command(q, c, 13, now);
        let moves = PendingMoves {
            sequence: q,
            msec: 13,
            ms: 0.,
            held: Usercmd::default(),
            cmds: vec![],
        };
        motion.frame(&ez.host.parser, now, &Default::default());
        if q == 4 {
            ez.update_entity(200, &mut r)?;
        }
        if q == 15 {
            ez.remove_entity(200)
        }
        ez.frame(f, &motion, &moves);
        let own = ez.own_beam(&Temporary::Beam {
            entity: 1,
            kind: 2,
            start: [0.; 3],
            end: [0.; 3],
        });
        let heard = ez.heard(&Sound {
            entity: 1,
            name: b"shot.wav".to_vec(),
            ..Default::default()
        });
        let out = &ez.host.view;
        print!(
            " |{} {} {} {} {} {}",
            r.position(),
            out.weapon_model,
            out.weapon_frame,
            ez.flights(),
            u8::from(own),
            u8::from(heard)
        );
        for e in &out.entities {
            print!(" e {} {}", e.number, e.model);
            vec(e.origin);
            vec(e.angles)
        }
        for s in ez.host.sounds.drain(..) {
            print!(" s {} {}", String::from_utf8_lossy(&s.name), s.channel)
        }
        for b in &ez.host.parser.beams {
            if b.kind != 0 {
                print!(" b {}", b.end_time.to_bits());
                vec(b.start);
                vec(b.end)
            }
        }
    }
    println!();
    Ok(())
}
fn run(file: &[u8], map: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut p = Box::<Parser>::default();
    p.server = Some(ServerData {
        extensions: Default::default(),
        servercount: 1,
        gamedir: vec![],
        level: vec![],
        player: 0,
        spectator: false,
        movevars: [800., 100., 320., 500., 10., 0.7, 10., 4., 4., 1.],
    });
    p.models = vec![vec![], b"maps/x.bsp".to_vec(), b"progs/thing.mdl".to_vec()];
    p.serverinfo.insert(b"sv_antilag".to_vec(), b"1".to_vec());
    p.stats[15] = 80;
    p.stat_numbers[15] = 80.;
    p.stat_texts.insert(15, b"abc".to_vec());
    p.userinfo[0].info = b"\\name\\42".to_vec();
    let host = Host::new(
        p,
        Vfs::new(".", "qw"),
        Some(Collision::load(map)?),
        Box::new(|n| {
            if n == "test_setting" {
                "4".into()
            } else {
                String::new()
            }
        }),
    );
    if file.first() == Some(&1) {
        return predict(host, Reader::new(file));
    }
    let mut m = CsqcHost::bind(file, host)?;
    m.vm.builtin(900, |v, _, _| snapshot(v))?;
    m.initialize()?;
    snapshot(&m.vm)?;
    m.packet(4, 1.);
    snapshot(&m.vm)?;
    for i in 0..2 {
        let mut c = Usercmd {
            forward: 280,
            buttons: if i == 0 { 1 } else { 4 },
            ..Usercmd::default()
        };
        m.command(9 + i, &mut c, 13, 1.);
        print!(
            " cmd {} {} {} {} {} {}",
            c.buttons, c.msec, c.impulse, c.forward, c.side, c.up
        );
        vec(c.angles);
        snapshot(&m.vm)?;
    }
    let mut r = Reader::new(&[42, 254, 1, 0, 0, 0, 0, 0]);
    // With an argument no messages come: a real module knows only those of its own server.
    if std::env::args().len() == 1 {
        for _ in 0..2 {
            let ok = m.update_entity(7, &mut r)?;
            print!(" u {} {} {}", u8::from(ok), m.entity_of(7), r.position());
            snapshot(&m.vm)?;
        }
        m.remove_entity(7);
        snapshot(&m.vm)?;
        let event = m.event(&mut r)?;
        print!(" event {} {}", u8::from(event), r.position());
        snapshot(&m.vm)?;
        let temp = m.temporary(&mut r)?;
        print!(" temp {} {}", u8::from(temp), r.position());
        snapshot(&m.vm)?;
    }
    for i in 0..2 {
        let mut motion = Motion::default();
        motion.frame(
            &m.host.parser,
            1. + f64::from(i) * 0.05,
            &Default::default(),
        );
        let f = Frame {
            origin: [100., 0., 0.],
            width: 800,
            height: 600,
            ..Frame::default()
        };
        let moves = PendingMoves {
            sequence: 9,
            ms: 7.,
            cmds: vec![],
            held: Usercmd::default(),
            msec: 13,
        };
        m.frame(f, &motion, &moves);
        let out = &m.host.view;
        let p = &m.host.parser;
        print!(" view ");
        for x in [
            out.drawn,
            out.engine_entities,
            out.engine_weapon,
            out.moved,
            out.turned,
        ] {
            print!("{}", u8::from(x))
        }
        vec(out.origin);
        vec(out.velocity);
        vec(out.angles);
        print!(" {}", p.set_angle_count);
        vec(p.set_angles);
        for list in [&out.entities, &out.weapons] {
            print!(" list");
            for e in list {
                print!(" {} {} {}", e.model, e.frame, e.skinnum);
                vec(e.origin);
                vec(e.angles)
            }
        }
        for l in &out.lights {
            print!(" l {}", l.radius.to_bits());
            vec(l.origin);
            vec(l.color)
        }
        for t in &out.trails {
            print!(" t {} {}", t.key, t.flags);
            vec(t.from);
            vec(t.to)
        }
        for s in m.host.sounds.drain(..) {
            print!(
                " s {} {} {} {} {}",
                s.entity,
                s.channel,
                String::from_utf8_lossy(&s.name),
                s.volume.to_bits(),
                s.attenuation.to_bits()
            );
            vec(s.pos)
        }
        for b in &p.beams {
            if b.kind != 0 {
                print!(" b {} {} {}", b.entity, b.kind, b.end_time.to_bits());
                vec(b.start);
                vec(b.end)
            }
        }
        for t in &p.temp_events {
            print!(" fx {} {} {}", t.kind, t.count, t.time.to_bits());
            vec(t.pos)
        }
        snapshot(&m.vm)?;
        let a = [0., 45., 0.];
        let heard = m.heard(&Sound {
            entity: 7 + i,
            channel: 1,
            name: b"a.wav".to_vec(),
            volume: 1.,
            attenuation: 1.,
            pos: a,
        });
        let turned = m.turned(a);
        print!(" heard {}{}", u8::from(heard), u8::from(turned));
        snapshot(&m.vm)?;
    }
    if let Some(e) = m.error() {
        return Err(e.0.clone().into());
    }
    println!();
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut map = vec![];
    for line in io::stdin().lock().lines() {
        let line = line?;
        if !line.len().is_multiple_of(2) || !line.is_ascii() {
            return Err("invalid hex".into());
        }
        let file = (0..line.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&line[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        if map.is_empty() {
            map = file
        } else {
            run(&file, &map)?
        }
    }
    Ok(())
}
