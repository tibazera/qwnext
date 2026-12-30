//! The Rust side of the comparison of demos: prints what `parity/demo.cpp` prints. See `parity/demo.sh`.
#![allow(clippy::unwrap_used)] // a tool for the developer

#[path = "common/state.rs"]
mod state;

use std::sync::atomic::AtomicBool;

use qwcore::demo::{DemoPlayer, moments};
use state::{Out, sum_of};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pace: f64 = args[0].parse().unwrap();
    let show: i64 = args[1].parse().unwrap();
    let mut line = 0;
    let mut out = Out::default();
    for file in &args[2..] {
        let mut d = DemoPlayer::open(file, std::fs::read(file).unwrap()).unwrap();
        out.name("demo");
        out.n((d.duration() * 1000.0) as i64);
        for step in 0.. {
            let good = d.advance(pace).is_ok();
            out.name("step");
            out.b(good);
            out.b(d.is_finished());
            out.n(d.marks());
            out.n(d.maps());
            out.0 += &d.time().to_bits().to_string();
            for p in d.take_prints() {
                out.name("print");
                out.n(p.level);
                out.s(p.text.as_bytes());
            }
            for e in d.items().due(d.time(), 30.0) {
                out.name("item");
                out.n(e.kind);
                out.n(e.entity);
                out.d(e.due);
                out.b(e.from.is_some());
                out.n(e.from.map_or(-1, |slot| slot as i64));
                out.fs(&e.at);
            }
            out.state(d.parser());
            if line == show {
                println!("{}", out.0);
                return;
            }
            let how = if good { "read" } else { "refused" };
            let time = d.time();
            println!("{line} {file} {time:.3} {how} {:016x}", sum_of(&out.0));
            out.0.clear();
            line += 1;
            if d.is_finished() {
                break;
            }
            if step % 40 == 39 {
                d.watch(usize::try_from(step / 40 % 9 - 1).ok());
            }
        }
        let mut d = DemoPlayer::open(file, std::fs::read(file).unwrap()).unwrap();
        let all = moments::find(&mut d, &AtomicBool::new(false)).unwrap();
        for m in &all.moments {
            out.name("moment");
            out.d(m.time);
            out.n(m.what.letter() as u32);
            out.n(m.frags);
            out.s(m.who.as_bytes());
        }
        for m in &all.deaths {
            out.name("death");
            out.d(m.time);
            for text in [&m.how.killer, &m.how.victim, m.how.weapon] {
                out.s(text.as_bytes());
            }
            out.b(m.how.suicide);
            out.b(m.how.teamkill);
        }
        for m in &all.taken {
            out.name("taken");
            out.d(m.time);
            out.n(m.item);
            out.s(m.who.as_bytes());
        }
        if line == show {
            println!("{}", out.0);
            return;
        }
        let counts = [all.moments.len(), all.deaths.len(), all.taken.len()];
        let [moments, deaths, taken] = counts;
        let sum = sum_of(&out.0);
        println!("{line} {file} moments {moments} {deaths} {taken} {sum:016x}");
        out.0.clear();
        line += 1;
    }
}
