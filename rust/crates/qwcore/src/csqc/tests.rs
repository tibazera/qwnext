use super::vm::{BUDGET, Engine, MAX_DEPTH, MAX_EDICTS, RETURN, arg};
use super::*;
use crate::proto::consts::FTE_CSQC;
use crate::proto::consts::svc;
use crate::proto::msg::Reader;
use crate::proto::svc::{Beam, GameStream, Host, Parser};

/// A module made by hand.
pub(crate) struct Maker {
    pub code: Vec<[i16; 4]>,
    pub globals: Vec<u32>,
    text: Vec<u8>,
    functions: Vec<[i32; 9]>,
    global_defs: Vec<(u16, u16, i32)>,
    field_defs: Vec<(u16, u16, i32)>,
    field_words: i32,
}

impl Maker {
    pub fn new(globals: usize, field_words: i32) -> Maker {
        Maker {
            code: vec![[0; 4]],
            globals: vec![0; globals],
            text: vec![0],
            functions: vec![[0; 9]],
            global_defs: Vec::new(),
            field_defs: Vec::new(),
            field_words,
        }
    }

    pub fn text(&mut self, text: &str) -> i32 {
        let at = self.text.len() as i32;
        self.text.extend(text.bytes());
        self.text.push(0);
        at
    }

    /// Its number, for a global that calls it. `parms`: the words of each.
    pub fn function(&mut self, name: &str, first: i32, locals: [i32; 2], parms: &[u8]) -> u32 {
        let name = self.text(name);
        let mut sizes = [0; 8];
        sizes[..parms.len()].copy_from_slice(parms);
        let size = |k: usize| i32::from_le_bytes(sizes[k * 4..][..4].try_into().unwrap());
        let [start, count] = locals;
        let parms = parms.len() as i32;
        self.functions
            .push([first, start, count, 0, name, 0, parms, size(0), size(1)]);
        self.functions.len() as u32 - 1
    }

    /// A function of the module, with its code.
    pub fn body(&mut self, name: &str, locals: [i32; 2], parms: &[u8], code: &[[i16; 4]]) -> u32 {
        let first = self.code.len() as i32;
        self.code.extend(code);
        self.function(name, first, locals, parms)
    }

    pub fn global(&mut self, kind: u16, at: u16, name: &str) {
        let name = self.text(name);
        self.global_defs.push((kind, at, name));
    }

    pub fn field(&mut self, kind: u16, at: u16, name: &str) {
        let name = self.text(name);
        self.field_defs.push((kind, at, name));
    }

    pub fn build(&self) -> Vec<u8> {
        let mut out = vec![0; 60];
        out[0] = 6;
        out[56..60].copy_from_slice(&self.field_words.to_le_bytes());
        let mut lump = |n: usize, count: usize, data: Vec<u8>| {
            let at = out.len() as u32;
            out[8 + 8 * n..][..4].copy_from_slice(&at.to_le_bytes());
            out[12 + 8 * n..][..4].copy_from_slice(&(count as u32).to_le_bytes());
            out.extend(data);
        };
        let code = self.code.iter().flatten().flat_map(|w| w.to_le_bytes());
        lump(0, self.code.len(), code.collect());
        for (n, defs) in [(1, &self.global_defs), (2, &self.field_defs)] {
            let mut data = Vec::new();
            for (kind, at, name) in defs {
                data.extend(kind.to_le_bytes());
                data.extend(at.to_le_bytes());
                data.extend(name.to_le_bytes());
            }
            lump(n, defs.len(), data);
        }
        let functions = self.functions.iter().flatten();
        let functions = functions.flat_map(|w| w.to_le_bytes()).collect();
        lump(3, self.functions.len(), functions);
        lump(4, self.text.len(), self.text.clone());
        let globals = self.globals.iter().flat_map(|w| w.to_le_bytes());
        lump(5, self.globals.len(), globals.collect());
        out
    }
}

/// The module of the C++ tests: add(a, b), str() = ftos(1.5), loop(), poke(entity), and entities whose hp is one byte.
fn small() -> Vec<u8> {
    let mut m = Maker::new(38, 4);
    m.global(4, 31, "self");
    m.field(2, 2, "hp");
    m.field(2, 3, "entnum");
    m.body("add", [28, 3], &[1, 1], &[[6, 28, 29, 30], [43, 30, 0, 0]]);
    m.body("loop", [0, 0], &[], &[[61, 0, 0, 0]]);
    let str_code = [[31, 32, 4, 0], [52, 33, 0, 0], [43, 1, 0, 0]];
    m.body("str", [0, 0], &[], &str_code);
    let ftos = m.function("ftos", -26, [0, 0], &[1]);
    let poke = [[30, 4, 34, 35], [37, 32, 35, 0], [43, 32, 0, 0]];
    m.body("poke", [0, 0], &[], &poke);
    let update = [
        [51, 36, 0, 0],
        [30, 31, 34, 35],
        [37, 1, 35, 0],
        [43, 1, 0, 0],
    ];
    m.body("CSQC_Ent_Update", [28, 1], &[1], &update);
    let remove = [[34, 31, 4, 0], [52, 37, 0, 0], [43, 1, 0, 0]];
    m.body("CSQC_Ent_Remove", [0, 0], &[], &remove);
    let temp = [[51, 36, 0, 0], [43, 1, 0, 0]];
    m.body("CSQC_Parse_TempEntity", [0, 0], &[], &temp);
    let read = m.function("readbyte", -360, [0, 0], &[]);
    let free = m.function("remove", -15, [0, 0], &[1]);
    m.globals[32] = 1.5_f32.to_bits();
    m.globals[33] = ftos;
    m.globals[34] = 2;
    m.globals[36] = read;
    m.globals[37] = free;
    m.build()
}

impl Engine for () {
    fn builtin(&mut self, vm: &mut Vm, number: i32, _: &[u8]) -> Result<bool, Fault> {
        builtins::Pure::default().builtin(vm, number)
    }
}

/// Without the function that was running.
fn plain(why: Fault) -> Fault {
    match why {
        Fault::In(_, why) => *why,
        why => why,
    }
}

fn call(vm: &mut Vm, name: &str, argc: usize) -> Result<(), Fault> {
    vm.call(vm.function(name), argc, &mut ()).map_err(plain)
}

#[test]
fn runs_and_keeps_what_belongs_to_the_caller() {
    let mut vm = Vm::new(&small()).unwrap();
    vm.set_f(arg(0), 2.0);
    vm.set_f(arg(1), 40.0);
    vm.set_f(28, 7.0);
    call(&mut vm, "add", 2).unwrap();
    assert_eq!((vm.f(RETURN), vm.f(28)), (42.0, 7.0));
    call(&mut vm, "str", 0).unwrap();
    assert_eq!(vm.s(RETURN).unwrap(), b"1.5");
    for _ in 0..20000 {
        call(&mut vm, "str", 0).unwrap();
    }
    assert!(vm.strings() < 9000); // what nothing holds goes away
    let e = vm.spawn().unwrap();
    vm.set_i(arg(0), e);
    call(&mut vm, "poke", 1).unwrap();
    assert_eq!((e, vm.ef(e, vm.field("hp"))), (1, Ok(1.5)));
    assert_eq!(vm.ef(e, None), Ok(0.0));
    vm.remove(e).unwrap();
    assert!(!vm.is_alive(e) && vm.spawn() == Ok(e));
}

#[test]
fn what_a_module_may_not_do() {
    let mut vm = Vm::new(&small()).unwrap();
    assert_eq!(call(&mut vm, "loop", 0), Err(Fault::Runaway));
    assert_eq!(call(&mut vm, "nothing", 0), Err(Fault::NullCall));
    vm.set_i(arg(0), 0);
    assert_eq!(call(&mut vm, "poke", 1), Err(Fault::WorldWrite));
    for e in [77, -1, i32::MAX, i32::MIN] {
        vm.set_i(arg(0), e);
        assert_eq!(call(&mut vm, "poke", 1), Err(Fault::Entity(e)));
    }
    assert_eq!(vm.remove(0), Err(Fault::RemovedWorld));
    assert_eq!(vm.string(1 << 20), Err(Fault::Text));
    assert_eq!(vm.string(i32::MIN), Ok(&b""[..]));

    /// Runs only this code.
    fn fault(globals: &[(usize, u32)], code: &[[i16; 4]]) -> Fault {
        let mut m = Maker::new(40, 4);
        m.globals[30] = m.functions.len() as u32; // itself
        for &(at, value) in globals {
            m.globals[at] = value;
        }
        m.body("main", [0, 0], &[], code);
        for (name, number) in [("spawn", -14), ("strcat", -115), ("strange", -999)] {
            m.function(name, number, [0, 0], &[]);
        }
        let mut vm = Vm::new(&m.build()).unwrap();
        vm.call(1, 0, &mut ()).map_err(plain).unwrap_err()
    }
    let done = [43, 0, 0, 0];
    assert_eq!(fault(&[], &[[61, -9, 0, 0]]), Fault::Jump);
    assert_eq!(fault(&[], &[[61, 99, 0, 0]]), Fault::Jump);
    assert_eq!(fault(&[], &[[6, 28, 29, 31]]), Fault::Jump); // no end
    assert_eq!(fault(&[], &[[6, -1, 29, 31], done]), Fault::Global);
    assert_eq!(fault(&[], &[[6, 28, 29, 42], done]), Fault::Global);
    assert_eq!(fault(&[], &[[7, 28, 28, 40], done]), Fault::Global);
    assert_eq!(fault(&[], &[[66, 0, 0, 0], done]), Fault::Opcode(66));
    assert_eq!(fault(&[], &[[-1, 0, 0, 0], done]), Fault::Opcode(65535));
    assert_eq!(fault(&[(28, 4)], &[[24, 31, 28, 32]]), Fault::Field);
    assert_eq!(fault(&[(28, 2)], &[[25, 31, 28, 32]]), Fault::Field);
    assert_eq!(fault(&[(28, u32::MAX)], &[[24, 31, 28, 32]]), Fault::Field);
    assert_eq!(fault(&[(28, 1 << 30)], &[[12, 28, 31, 32]]), Fault::Text);
    assert_eq!(fault(&[(28, 1 << 30)], &[[46, 28, 0, 32]]), Fault::Text);
    assert_eq!(fault(&[(28, 4)], &[[37, 29, 28, 0]]), Fault::OutsideWrite);
    let far = u32::MAX;
    assert_eq!(fault(&[(28, far)], &[[38, 29, 28, 0]]), Fault::OutsideWrite);
    assert_eq!(fault(&[(28, 99)], &[[51, 28, 0, 0]]), Fault::NullCall);
    assert_eq!(fault(&[(28, far)], &[[51, 28, 0, 0]]), Fault::NullCall);
    assert_eq!(fault(&[], &[[60, 28, 29, 0]]), Fault::NoSelf);
    assert_eq!(fault(&[], &[[51, 30, 0, 0], done]), Fault::TooDeep);
    let missing = Fault::Missing(999, "strange".to_owned());
    assert_eq!(fault(&[(28, 4)], &[[51, 28, 0, 0]]), missing);
    // entities, or text twice as long each time, until there is no more
    let forever = [[51, 28, 0, 0], [61, -1, 0, 0]];
    assert_eq!(fault(&[(28, 2)], &forever), Fault::NoFreeEntity);
    let double = [
        [33, 28, 4, 0],
        [33, 28, 7, 0],
        [53, 29, 0, 0],
        [33, 1, 28, 0],
        [61, -4, 0, 0],
    ];
    assert_eq!(fault(&[(28, 1), (29, 3)], &double), Fault::Memory);
}

#[test]
fn the_limits_are_where_they_should_be() {
    // a function that calls itself so many times
    let mut m = Maker::new(40, 4);
    m.globals[30] = 1;
    m.globals[29] = 1.0_f32.to_bits();
    let code = [
        [50, 28, 3, 0],
        [8, 28, 29, 28],
        [51, 30, 0, 0],
        [43, 0, 0, 0],
    ];
    m.body("down", [0, 0], &[], &code);
    let mut vm = Vm::new(&m.build()).unwrap();
    vm.set_f(28, MAX_DEPTH as f32 - 1.0);
    assert_eq!(call(&mut vm, "down", 0), Ok(()));
    vm.set_f(28, MAX_DEPTH as f32);
    assert_eq!(call(&mut vm, "down", 0), Err(Fault::TooDeep));

    let mut vm = Vm::new(&small()).unwrap();
    for _ in 1..MAX_EDICTS {
        vm.spawn().unwrap();
    }
    assert_eq!(vm.spawn(), Err(Fault::NoFreeEntity));
    // entities as large as they can be take no more memory than others
    let mut wide = Vm::new(&Maker::new(28, 65536).build()).unwrap();
    let count = (0..MAX_EDICTS).take_while(|_| wide.spawn().is_ok()).count();
    assert!((200..300).contains(&count));
    const { assert!(BUDGET <= 10_000_000) };
}

#[test]
fn a_damaged_module_does_no_harm() {
    let file = small();
    for cut in 0..file.len() {
        _ = Vm::new(&file[..cut]);
    }
    let mut seed = 1_u32;
    let mut dice = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        seed >> 8
    };
    for _ in 0..3000 {
        let mut bad = file.clone();
        for _ in 0..3 {
            let at = dice() as usize % bad.len();
            bad[at] = dice() as u8;
        }
        if let Ok(mut vm) = Vm::new(&bad) {
            for name in ["add", "str", "poke"] {
                _ = call(&mut vm, name, 2);
            }
        }
    }
}

/// The module as the parser sees it.
struct Stream {
    m: Module,
    on: bool,
}

impl GameStream for Stream {
    fn update_entity(&mut self, _: &mut Parser, number: usize, r: &mut Reader<'_>) -> bool {
        self.m.update_entity(number, r, &mut ())
    }
    fn remove_entity(&mut self, _: &mut Parser, number: usize) {
        self.m.remove_entity(number, &mut ());
    }
    fn event(&mut self, _: &mut Parser, r: &mut Reader<'_>) -> bool {
        self.m.event(r, &mut ())
    }
    fn temp_entity(&mut self, _: &mut Parser, r: &mut Reader<'_>) -> bool {
        self.m.temp_entity(r, &mut ())
    }
    fn own_beam(&mut self, _: &mut Parser, _: &Beam) -> bool {
        false
    }
}

impl Host for Stream {
    fn game(&mut self) -> Option<&mut dyn GameStream> {
        if self.on { Some(self) } else { None }
    }
}

#[test]
fn the_messages_of_the_game() {
    let start = || {
        let mut m = Module::new(&small()).unwrap();
        assert!(m.start(&mut ()));
        Stream { m, on: true }
    };
    let mut s = start();
    let mut p = Parser::new();
    let send = |p: &mut Parser, s: &mut Stream, b: &[u8]| p.parse(&mut Reader::new(b), 1, 1, s);
    assert!(send(&mut p, &mut s, &[76, 0, 0]).is_err()); // never without the extension
    p.ext.fte = FTE_CSQC;
    let hp = s.m.vm.field("hp");
    // two entities, then an ordinary message
    let two = [76, 5, 0, 77, 9, 1, 33, 0, 0, svc::UPDATESTAT, 40, 7];
    send(&mut p, &mut s, &two).unwrap();
    let (a, b) = (s.m.entity_of(5), s.m.entity_of(265));
    assert!(a != 0 && b != 0 && a != b);
    assert_eq!((s.m.vm.ef(a, hp), s.m.vm.ef(b, hp)), (Ok(77.0), Ok(33.0)));
    assert_eq!(s.m.vm.ef(b, s.m.vm.field("entnum")), Ok(265.0));
    assert_eq!(p.stat_numbers[40], 7.0);
    // with lengths, what the module leaves is passed over
    send(&mut p, &mut s, &[92, 5, 0, 3, 0, 78, 1, 2, 0, 0]).unwrap();
    assert_eq!((s.m.entity_of(5), s.m.vm.ef(a, hp)), (a, Ok(78.0)));
    send(&mut p, &mut s, &[76, 5, 0x80, 0, 0]).unwrap();
    assert!(s.m.entity_of(5) == 0 && !s.m.vm.is_alive(a) && s.m.is_ok());
    // taken by the module, which returns the type
    let taken = [svc::TEMP_ENTITY, 3, 90, 2, 0, 9, 9, svc::NOP];
    send(&mut p, &mut s, &taken).unwrap();
    assert!(p.temp_events.is_empty() && s.m.is_ok());

    // no module: the rest of the packet is dropped
    s.on = false;
    send(&mut p, &mut s, &[76, 5, 0, 77, 255]).unwrap();
    s.on = true;
    // one that reads too far goes off, and the lengths keep the rest readable
    assert!(s.m.news().is_none());
    send(&mut p, &mut s, &[76, 6, 0]).unwrap();
    assert_eq!(s.m.news(), Some(&Fault::ShortRead));
    assert!(s.m.news().is_none() && !s.m.is_ok());
    let rest = [
        92,
        7,
        0,
        1,
        0,
        1,
        8,
        0,
        1,
        0,
        1,
        0,
        0,
        92,
        7,
        0x80,
        0,
        0,
        svc::UPDATESTAT,
        40,
        8,
    ];
    send(&mut p, &mut s, &rest).unwrap();
    assert_eq!(p.stat_numbers[40], 8.0);
}
