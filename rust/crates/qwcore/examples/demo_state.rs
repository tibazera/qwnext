//! The Rust side of the comparison of demos: prints what `parity/demo.cpp` prints. See `parity/demo.sh`.
#![allow(clippy::unwrap_used)] // a tool for the developer

#[path = "common/state.rs"]
mod state;

use qwcore::demo::DemoPlayer;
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
    }
}
