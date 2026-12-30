//! The module of the server while it runs: its entities, and what it reads from the messages. After a fault it is off for
//! good. Behaviour as ezQuake's `csqc_client.c`.

use std::collections::BTreeMap;

use super::builtins::Pure;
use super::vm::{Engine, Fault, RETURN, Vm, arg};
use crate::proto::msg::{BadRead, Reader};

/// The builtins that need the game.
pub trait Outside {
    /// As [`Engine::builtin`]. `inside` is for a call back into the module.
    fn builtin(
        &mut self,
        vm: &mut Vm,
        inside: &mut Inside,
        number: i32,
        name: &[u8],
    ) -> Result<bool, Fault>;
}

/// No game at all.
impl Outside for () {
    fn builtin(&mut self, _: &mut Vm, _: &mut Inside, _: i32, _: &[u8]) -> Result<bool, Fault> {
        Ok(false)
    }
}

/// What the module has besides its memory.
#[derive(Default)]
pub struct Inside {
    pure: Pure,
    /// Ours, by the server's number.
    numbers: BTreeMap<usize, i32>,
    /// It read past the end of the message.
    short: bool,
}

struct Calls<'a, 'r> {
    inside: &'a mut Inside,
    outside: &'a mut dyn Outside,
    /// The message, while one is being read.
    message: Option<&'a mut Reader<'r>>,
}

impl Engine for Calls<'_, '_> {
    fn builtin(&mut self, vm: &mut Vm, number: i32, name: &[u8]) -> Result<bool, Fault> {
        match number {
            14 => {
                let e = vm.spawn()?;
                self.inside.taken(e);
                vm.set_i(RETURN, e);
            }
            360..=368 => {
                let r = self.message.as_mut().ok_or(Fault::NoMessage)?;
                if number == 366 {
                    let text = r.str().unwrap_or_else(|_| {
                        self.inside.short = true;
                        Vec::new()
                    });
                    vm.set_s(RETURN, text)?;
                    return Ok(true);
                }
                let x: Result<f32, BadRead> = match number {
                    360 => r.u8().map(f32::from),
                    361 => r.i8().map(f32::from),
                    362 => r.i16().map(f32::from),
                    363 => r.i32().map(|x| x as f32),
                    364 => r.coord(),
                    365 => r.angle(),
                    367 => r.f32(),
                    _ => r.u16().map(f32::from),
                };
                self.inside.short |= x.is_err();
                vm.set_f(RETURN, x.unwrap_or(-1.0));
            }
            _ => {
                return Ok(self.inside.pure.builtin(vm, number)?
                    || self.outside.builtin(vm, self.inside, number, name)?);
            }
        }
        Ok(true)
    }
}

impl Inside {
    /// A removed entity keeps the number of the server until something else takes its place.
    fn taken(&mut self, e: i32) {
        self.numbers.retain(|_, ours| *ours != e);
    }

    /// Calls the module from inside of a builtin.
    pub fn call(
        &mut self,
        vm: &mut Vm,
        function: i32,
        argc: usize,
        outside: &mut dyn Outside,
    ) -> Result<(), Fault> {
        let mut calls = Calls {
            inside: self,
            outside,
            message: None,
        };
        vm.call(function, argc, &mut calls)
    }
}

pub struct Module {
    pub vm: Vm,
    inside: Inside,
    failure: Option<Fault>,
    told: bool,
    self_: Option<usize>,
    entnum: Option<usize>,
    spawn: i32,
    update: i32,
    remove: i32,
    event: i32,
    temp: i32,
}

impl Module {
    /// Refuses a file that is not a sane module.
    pub fn new(file: &[u8]) -> Result<Module, Fault> {
        let vm = Vm::new(file)?;
        let temp = vm.function("CSQC_Parse_TempEntity");
        let event = vm.function("CSQC_Parse_Event");
        Ok(Module {
            inside: Inside::default(),
            failure: None,
            told: false,
            self_: vm.global("self"),
            entnum: vm.field("entnum"),
            spawn: vm.function("CSQC_Ent_Spawn"),
            update: vm.function("CSQC_Ent_Update"),
            remove: vm.function("CSQC_Ent_Remove"),
            event: if event == 0 { temp } else { event },
            temp,
            vm,
        })
    }

    pub fn is_ok(&self) -> bool {
        self.failure.is_none()
    }

    pub fn failure(&self) -> Option<&Fault> {
        self.failure.as_ref()
    }

    /// Why it went off, once: the server must be told to stop its stream.
    pub fn news(&mut self) -> Option<&Fault> {
        let news = !std::mem::replace(&mut self.told, self.failure.is_some());
        self.failure.as_ref().filter(|_| news)
    }

    /// The first failure is the reason.
    pub fn fail(&mut self, why: Fault) {
        self.failure.get_or_insert(why);
    }

    /// Runs a function that the module may not have; false when it has none or it failed.
    pub fn run(&mut self, function: i32, argc: usize, outside: &mut dyn Outside) -> bool {
        self.read(function, argc, None, outside)
    }

    fn read(
        &mut self,
        function: i32,
        argc: usize,
        message: Option<&mut Reader<'_>>,
        outside: &mut dyn Outside,
    ) -> bool {
        if !self.is_ok() || function <= 0 {
            return false;
        }
        self.inside.short = false;
        let mut calls = Calls {
            inside: &mut self.inside,
            outside,
            message,
        };
        let result = self.vm.call(function, argc, &mut calls);
        if let Err(why) = result {
            self.fail(why);
        }
        self.is_ok()
    }

    /// As [`Module::read`], for a message that must have all that the module asks of it.
    fn read_whole(
        &mut self,
        function: i32,
        argc: usize,
        r: &mut Reader<'_>,
        outside: &mut dyn Outside,
    ) -> bool {
        let done = self.read(function, argc, Some(r), outside);
        if done && self.inside.short {
            self.fail(Fault::ShortRead);
        }
        done && self.is_ok()
    }

    /// `CSQC_Init` and `CSQC_WorldLoaded`; false when the module failed.
    pub fn start(&mut self, outside: &mut dyn Outside) -> bool {
        self.vm.world_writable = true;
        self.vm.set_f(arg(0), 1.0);
        // modules look for this name before they use its extensions
        if let Err(why) = self.vm.set_s(arg(1), "ezQuake") {
            self.fail(why);
        }
        self.vm.set_f(arg(2), 3.7);
        self.run(self.vm.function("CSQC_Init"), 3, outside);
        self.run(self.vm.function("CSQC_WorldLoaded"), 0, outside);
        self.vm.world_writable = false;
        self.is_ok()
    }

    /// Ours for a number of the server; 0 = none.
    pub fn entity_of(&self, number: usize) -> i32 {
        self.inside.numbers.get(&number).copied().unwrap_or(0)
    }

    pub fn set_self(&mut self, e: i32) {
        if let Some(at) = self.self_ {
            self.vm.set_i(at, e);
        }
    }

    fn context(&mut self, e: i32, number: usize) {
        self.set_self(e);
        let set = self.vm.set_ef(e, self.entnum, number as f32);
        if let Err(why) = set {
            self.fail(why);
        }
    }

    /// One record of `svc_fte_csqcentities`, whose payload the module reads. False: it could not.
    pub fn update_entity(
        &mut self,
        number: usize,
        r: &mut Reader<'_>,
        outside: &mut dyn Outside,
    ) -> bool {
        if !self.is_ok() || self.update == 0 {
            return false;
        }
        let mut e = self.entity_of(number);
        let new = e == 0;
        if new && self.spawn != 0 {
            // the module makes the entity and leaves it in self; it may refuse
            self.set_self(0);
            self.vm.set_f(arg(0), number as f32);
            if !self.run(self.spawn, 1, outside) {
                return false;
            }
            e = self.self_.map_or(0, |at| self.vm.i(at));
            if !self.vm.is_alive(e) {
                e = 0;
            }
        } else if new {
            // full: this entity is lost, the module goes on
            let Ok(ours) = self.vm.spawn() else {
                return false;
            };
            self.inside.taken(ours);
            e = ours;
        }
        if e != 0 {
            self.inside.numbers.insert(number, e);
            self.context(e, number);
        }
        self.vm.set_f(arg(0), f32::from(new));
        if !self.read_whole(self.update, 1, r, outside) {
            return false;
        }
        if self.spawn != 0
            && let Some(at) = self.self_
        {
            // such a module may also hand the number to another entity
            let now = self.vm.i(at);
            if now > 0 && self.vm.is_alive(now) {
                self.inside.numbers.insert(number, now);
            } else if now != e {
                self.inside.numbers.remove(&number);
            }
        }
        true
    }

    pub fn remove_entity(&mut self, number: usize, outside: &mut dyn Outside) {
        let Some(e) = self.inside.numbers.remove(&number) else {
            return;
        };
        if self.is_ok() && self.remove != 0 {
            // the module frees it
            self.context(e, number);
            self.run(self.remove, 0, outside);
        } else {
            _ = self.vm.remove(e);
        }
    }

    /// `svc_fte_cgamepacket`; false: it could not read it.
    pub fn event(&mut self, r: &mut Reader<'_>, outside: &mut dyn Outside) -> bool {
        self.read_whole(self.event, 0, r, outside)
    }

    /// True: the module took it; false: nothing was read.
    pub fn temp_entity(&mut self, r: &mut Reader<'_>, outside: &mut dyn Outside) -> bool {
        let before = r.pos();
        let done = self.read(self.temp, 0, Some(r), outside);
        let taken = done && !self.inside.short && self.vm.f(RETURN) != 0.0;
        if !taken {
            _ = r.seek(before);
        }
        taken
    }

    /// `svc_setangle`; true: the module leaves the view as it is.
    pub fn turned(&mut self, angles: [f32; 3], outside: &mut dyn Outside) -> bool {
        self.vm.set_v(arg(0), angles);
        self.vm.set_f(arg(1), 0.0);
        let function = self.vm.function("CSQC_Parse_SetAngles");
        self.run(function, 2, outside) && self.vm.f(RETURN) != 0.0
    }
}
