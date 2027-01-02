use qwcore::{
    demo::{
        item_clock::ItemClock,
        moments::{Death, MomentFinder, read_obituary},
        player::{DemoPlayer, demo_moments},
        qwd::QwdWriter,
        stuff_filter::StuffFilter,
    },
    net::qtv_stream::QtvStream,
    proto::{protocol::Usercmd, svc::Parser},
};
use std::{path::PathBuf, sync::atomic::AtomicBool};
fn hex(bytes: &[u8]) {
    for b in bytes {
        print!("{b:02x}");
    }
    println!();
}
fn play(label: &str, d: &mut DemoPlayer) -> Result<(), Box<dyn std::error::Error>> {
    println!("open {label} 1 {:.3}", d.length()?);
    d.watch(Some(0))?;
    for (step, dt) in [0.0, 0.1, 0.1, 0.1, 0.3].into_iter().enumerate() {
        d.set_paused(step == 1);
        let ok = d.advance(dt).is_ok();
        println!(
            "step {step} {} {} {:.3} {} {} {} {} {:.3}",
            u8::from(ok),
            u8::from(d.finished()),
            d.time(),
            d.parser.stats[0],
            d.parser.player_stats[1][0],
            d.serverdata_count(),
            d.marks(),
            d.parser.players[0].angles[1]
        );
        for line in d.take_prints() {
            println!("print {}|{}", line.level, line.text);
        }
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(std::env::args_os().nth(1).ok_or("fixture directory")?);
    for name in [
        "fixture.qwd",
        "wide.qwd",
        "fixture.mvd",
        ".MVD",
        "gzip.mvd",
        "cut.qwd",
        "cut.mvd",
    ] {
        play(name, &mut DemoPlayer::open(root.join(name))?)?;
    }
    let mut live = DemoPlayer::live(
        QtvStream::from_bytes(std::fs::read(root.join("fixture.mvd"))?),
        1.0,
    )?;
    play("qtv", &mut live)?;
    let mut writer = QwdWriter::new(Vec::new());
    writer.set(0.0, 1, 2)?;
    writer.command(
        0.05,
        10,
        Usercmd {
            angles: [10.0, 20.0, 30.0],
            forward: 1,
            side: -2,
            up: 3,
            buttons: 3,
            impulse: 7,
            ..Usercmd::default()
        },
    )?;
    let written = writer.finish(0.5)?;
    print!("writer ");
    hex(&written);
    let mut filter = StuffFilter::default();
    for text in [
        "say keep;pa",
        "cket host hi\n",
        "say \"a;b\";\"packet\" host hi\n",
        "p\ra\rc\rk\re\rt bad\n$name bad\n",
        "//comment;packet bad\n",
    ] {
        print!("filter ");
        hex(&filter.feed(text.as_bytes()));
    }
    let mut f = MomentFinder::default();
    f.powerups(10.0, "ana", 4194304);
    for t in [12.0, 13.0] {
        f.death(
            t,
            Death {
                killer: "ana".into(),
                victim: "caio".into(),
                weapon: "rl".into(),
                ..Death::default()
            },
        );
    }
    f.powerups(40.0, "ana", 0);
    f.death(
        41.0,
        Death {
            killer: "ana".into(),
            victim: "caio".into(),
            weapon: "rl".into(),
            ..Death::default()
        },
    );
    for t in [50.0, 54.0, 58.0, 70.0] {
        f.death(
            t,
            Death {
                killer: "bia".into(),
                victim: "caio".into(),
                weapon: "rl".into(),
                ..Death::default()
            },
        );
    }
    f.mark(60.0);
    f.powerups(80.0, "bia", 4194304 | 1048576);
    f.items(1.0, "ana", 100, 100, 1 | 8192);
    f.items(2.0, "ana", 100, 200, 1 | 32768 | 32);
    f.items(3.0, "ana", 100, 150, 1 | 32768 | 32);
    f.items(4.0, "ana", 200, 200, 1 | 32768 | 32 | 65536);
    let found = f.finish();
    for m in found.moments {
        println!("moment {:.3}|{}|{}|{}", m.time, m.kind, m.who, m.frags);
    }
    for t in found.taken {
        println!("taken {:.3}|{}|{}", t.time, t.who, t.item);
    }
    let mut parser = Parser::default();
    parser.models.push(b"progs/quaddama.mdl".to_vec());
    parser.baselines[9].model = 1;
    let mut clock = ItemClock::default();
    for (now, text) in [
        "//ktx took 9 30 1",
        "//ktx timer 9 10",
        "//ktx drop 50 32 1",
        "//ktx bp 50 2",
        "//ktx expire 9",
    ]
    .into_iter()
    .enumerate()
    {
        let now = (now + 10) as f64;
        println!(
            "item {} {} {}",
            u8::from(clock.read(text.as_bytes(), &parser, now)),
            clock.due(now, 60.0).len(),
            clock.taken_count
        );
    }
    for line in std::fs::read_to_string(root.join("deaths.txt"))?.lines() {
        if let Some(o) = read_obituary(line, &["ana".into(), "bia".into()]) {
            println!(
                "death {}|{}|{}|{}|{}",
                o.killer,
                o.victim,
                o.weapon,
                u8::from(o.suicide),
                u8::from(o.teamkill)
            );
        } else {
            println!("death none");
        }
    }
    let cancel = AtomicBool::new(false);
    for name in ["fixture.qwd", "fixture.mvd"] {
        let found = demo_moments(root.join(name), &cancel)?;
        println!(
            "scan {name} {} {} {}",
            found.moments.len(),
            found.deaths.len(),
            found.taken.len()
        );
    }
    Ok(())
}
