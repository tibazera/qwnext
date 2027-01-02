use qwcore::csqc::{Module, RETURN, VmError};
use qwcore::proto::{Reader, svc::GameStream};
use std::io::{self, BufRead};

fn snapshot(file: &[u8], mode: u8) -> Result<(), VmError> {
    let mut m = Module::new(file, ())?;
    if mode == b'h' {
        m.vm.builtin(3, |_, _, _| Ok(()))?
    }
    print!("{}", u8::from(m.start()));
    if mode == b'h' {
        print!("{}", u8::from(m.turned([0., 45., 0.])));
        m.vm.set_f(m.vm.global(b"input_buttons"), 4.)?;
        print!("{}", u8::from(m.run(m.vm.function(b"CSQC_Input_Frame"), 0)));
    }
    let f = m.vm.function(b"main");
    if f != 0 {
        print!("{}", u8::from(m.run(f, 3)))
    }
    if mode == b's' && m.error().is_none() {
        for c in m.vm.s(RETURN)? {
            print!(",{c}")
        }
    }
    if mode == b'r' {
        let mut r = Reader::new(&[42, 254, 1, 0]);
        let read = (|| {
            print!(
                "{}{}",
                u8::from(m.update_entity(7, &mut r)?),
                m.entity_of(7)
            );
            print!(
                "{}{}",
                u8::from(m.event(&mut r)?),
                u8::from(m.temporary(&mut r)?)
            );
            Ok::<_, qwcore::proto::svc::ProtocolError>(())
        })();
        if read.is_err() {
            print!("short")
        }
        print!(":{}", r.position());
        m.remove_entity(7);
    }
    print!("|{}|{}", m.error().map_or("", |e| &e.0), m.vm.strings());
    for x in m.vm.globals() {
        print!(" {x}")
    }
    for e in 0..m.vm.edict_count() {
        print!("|{}", u8::from(m.vm.alive(e)));
        for k in 0..m.vm.field_words() {
            print!(" {}", m.vm.ei(e, k)?)
        }
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        let Some((&mode, hex)) = line.as_bytes().split_first() else {
            continue;
        };
        if !hex.len().is_multiple_of(2) {
            return Err("odd hex length".into());
        }
        let mut file = vec![];
        for pair in hex.as_chunks::<2>().0 {
            file.push(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?)
        }
        if let Err(e) = snapshot(&file, mode) {
            print!("error {e}")
        }
        println!();
    }
    Ok(())
}
