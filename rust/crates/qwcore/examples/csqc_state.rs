//! The Rust side of the comparison with the C++ virtual machine: prints what `parity/csqc.cpp` prints. See `parity/csqc.sh`.
#![allow(clippy::unwrap_used)] // a tool for a corpus that we made

use qwcore::csqc::Module;
use qwcore::csqc::vm::arg;

fn sum(h: u64, w: u32) -> u64 {
    // the sign of a number that is none
    let w = if w == 0xffc0_0000 { 0x7fc0_0000 } else { w };
    (h ^ u64::from(w)).wrapping_mul(0x100_0000_01b3)
}

fn load(file: &[u8]) -> Option<Module> {
    let mut m = Module::new(file).ok()?;
    for _ in 0..4 {
        m.vm.spawn().ok()?;
    }
    Some(m)
}

fn main() {
    for (k, path) in std::env::args().skip(1).enumerate() {
        let file = std::fs::read(path).unwrap();
        println!("module {}", k + 1);
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        let (functions, words) = (word(36) as i32, word(52) as usize);
        let mut module = None;
        for f in 1..functions.min(2000) {
            if module.is_none() {
                module = load(&file);
            }
            let Some(m) = &mut module else {
                println!("{f} fault");
                break;
            };
            m.vm.world_writable = f % 2 != 0;
            for a in 0..8 {
                if a % 2 == 1 {
                    m.vm.set_i(arg(a), a as i32);
                } else {
                    m.vm.set_f(arg(a), 1.5 * a as f32);
                }
            }
            if !m.run(f, f as usize % 9, &mut ()) {
                println!("{f} fault");
                module = None;
                continue;
            }
            let vm = &m.vm;
            let mut h = (0..words).fold(0xcbf2_9ce4_8422_2325, |h, g| sum(h, vm.i(g) as u32));
            let fields = vm.memory()[1];
            let size = fields.len() / vm.edicts().end as usize;
            for (e, fields) in (0..).zip(fields.chunks(size)) {
                h = sum(h, vm.is_alive(e).into());
                h = fields.iter().fold(h, |h, &w| sum(h, w));
            }
            for s in 1..200 {
                let text = vm.string(-s).unwrap();
                h = text.iter().fold(h, |h, &c| sum(h, c.into()));
            }
            println!("{f} done {} {h:016x}", vm.strings());
        }
    }
}
