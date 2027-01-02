use super::*;
use crate::proto::svc::{GameStream, ProtocolError};

pub struct Module<H = ()> {
    pub vm: Vm<H>,
    pub host: H,
    pub float_coords: bool,
    pub on_error: Option<fn(&mut H, &VmError)>,
    error: Option<VmError>,
    numbers: BTreeMap<u16, i32>,
    self_ofs: i32,
    entnum: i32,
    spawn: i32,
    update: i32,
    remove: i32,
    event: i32,
    temp: i32,
}
fn spawn(vm: &mut Vm<impl Sized>, numbers: &mut BTreeMap<u16, i32>) -> Result<i32> {
    let e = vm.spawn()?;
    numbers.retain(|_, v| *v != e);
    Ok(e)
}
fn read<H>(vm: &mut Vm<H>, ctx: &mut Context<'_, '_, H>, n: i32) -> Result<()> {
    let r = ctx
        .reader
        .as_deref_mut()
        .ok_or_else(|| VmError("read outside of a message".into()))?;
    let value = match n {
        360 => r.u8().map(f32::from),
        361 => r.s8().map(f32::from),
        362 => r.s16().map(f32::from),
        363 => r.s32().map(|x| x as f32),
        364 => r.coord(ctx.wide),
        365 => r.angle(ctx.wide),
        366 => {
            return vm.set_s(
                RETURN,
                r.string().unwrap_or_else(|_| {
                    ctx.short = true;
                    vec![]
                }),
            );
        }
        367 => r.f32(),
        _ => r.u16().map(f32::from),
    };
    vm.set_f(
        RETURN,
        value.unwrap_or_else(|_| {
            ctx.short = true;
            -1.
        }),
    )
}
impl<H> Module<H> {
    pub fn new(file: &[u8], host: H) -> Result<Self> {
        let mut vm = Vm::new(file)?;
        vm.add_pure_builtins();
        vm.builtin(14, |vm, ctx, _| {
            let e = if let Some(map) = ctx.numbers.as_deref_mut() {
                spawn(vm, map)?
            } else {
                vm.spawn()?
            };
            vm.set_i(RETURN, e)
        })?;
        for n in 360..=368 {
            vm.builtin(n, read)?
        }
        let event = vm.function(b"CSQC_Parse_Event");
        let temp = vm.function(b"CSQC_Parse_TempEntity");
        Ok(Self {
            self_ofs: vm.global(b"self"),
            entnum: vm.field(b"entnum"),
            spawn: vm.function(b"CSQC_Ent_Spawn"),
            update: vm.function(b"CSQC_Ent_Update"),
            remove: vm.function(b"CSQC_Ent_Remove"),
            event: if event == 0 { temp } else { event },
            temp,
            vm,
            host,
            float_coords: false,
            on_error: None,
            error: None,
            numbers: BTreeMap::new(),
        })
    }
    pub fn error(&self) -> Option<&VmError> {
        self.error.as_ref()
    }
    pub fn entity_of(&self, n: u16) -> i32 {
        self.numbers.get(&n).copied().unwrap_or(0)
    }
    pub(crate) fn fail(&mut self, e: VmError) -> bool {
        if self.error.is_none() {
            if let Some(callback) = self.on_error {
                callback(&mut self.host, &e)
            }
            self.error = Some(e)
        }
        false
    }
    pub fn run(&mut self, f: i32, argc: u8) -> bool {
        self.invoke(f, argc, None).unwrap_or(false)
    }
    fn invoke(
        &mut self,
        f: i32,
        argc: u8,
        reader: Option<&mut Reader<'_>>,
    ) -> std::result::Result<bool, ProtocolError> {
        if self.error.is_some() || f <= 0 {
            return Ok(false);
        }
        let mut ctx = Context {
            host: &mut self.host,
            numbers: Some(&mut self.numbers),
            reader,
            wide: self.float_coords,
            short: false,
        };
        if let Err(e) = self.vm.call(&mut ctx, f, argc) {
            return Ok(self.fail(e));
        }
        if ctx.short {
            return Err(ProtocolError::Invalid(
                "the module read past the end of the message",
            ));
        }
        Ok(true)
    }
    pub fn start(&mut self) -> bool {
        self.vm.world_writable = true;
        let init = self.vm.function(b"CSQC_Init");
        if init != 0 {
            let args = self
                .vm
                .set_f(arg(0), 1.)
                .and_then(|_| self.vm.set_s(arg(1), b"ezQuake".to_vec()))
                .and_then(|_| self.vm.set_f(arg(2), 3.7));
            match args {
                Ok(()) => self.run(init, 3),
                Err(e) => self.fail(e),
            };
        }
        self.run(self.vm.function(b"CSQC_WorldLoaded"), 0);
        self.vm.world_writable = false;
        self.error.is_none()
    }
    fn context(&mut self, e: i32, n: u16) -> Result<()> {
        if self.self_ofs >= 0 {
            self.vm.set_i(self.self_ofs, e)?
        }
        self.vm.set_ef(e, self.entnum, f32::from(n))
    }
}
impl<H: 'static> GameStream for Module<H> {
    fn set_float_coords(&mut self, wide: bool) {
        self.float_coords = wide;
    }
    fn update_entity(
        &mut self,
        n: u16,
        r: &mut Reader<'_>,
    ) -> std::result::Result<bool, ProtocolError> {
        if self.error.is_some() || self.update == 0 {
            return Ok(false);
        }
        let mut e = self.entity_of(n);
        let new = e == 0;
        if new && self.spawn != 0 {
            if self.self_ofs >= 0
                && let Err(err) = self.vm.set_i(self.self_ofs, 0)
            {
                return Ok(self.fail(err));
            }
            self.vm.globals[arg(0) as usize] = f32::from(n).to_bits() as i32;
            if !self.run(self.spawn, 1) {
                return Ok(false);
            }
            e = self.vm.i(self.self_ofs).unwrap_or(0);
            if !self.vm.alive(e) {
                e = 0
            }
        } else if new {
            let Ok(entity) = spawn(&mut self.vm, &mut self.numbers) else {
                return Ok(false);
            };
            e = entity;
        }
        if e != 0 {
            self.numbers.insert(n, e);
            if let Err(err) = self.context(e, n) {
                return Ok(self.fail(err));
            }
        }
        self.vm.globals[arg(0) as usize] = f32::from(new).to_bits() as i32;
        if !self.invoke(self.update, 1, Some(r))? {
            return Ok(false);
        }
        if self.spawn != 0 && self.self_ofs >= 0 {
            let now = self.vm.i(self.self_ofs).unwrap_or(0);
            if now != e {
                if now > 0 && self.vm.alive(now) {
                    self.numbers.insert(n, now);
                } else {
                    self.numbers.remove(&n);
                }
            }
        }
        Ok(true)
    }
    fn remove_entity(&mut self, n: u16) {
        let Some(e) = self.numbers.remove(&n) else {
            return;
        };
        if self.error.is_none() && self.remove != 0 {
            if let Err(err) = self.context(e, n) {
                self.fail(err);
            } else {
                self.run(self.remove, 0);
            }
        } else if let Err(err) = self.vm.remove(e) {
            self.fail(err);
        }
    }
    fn event(&mut self, r: &mut Reader<'_>) -> std::result::Result<bool, ProtocolError> {
        self.invoke(self.event, 0, Some(r))
    }
    fn temporary(&mut self, r: &mut Reader<'_>) -> std::result::Result<bool, ProtocolError> {
        let pos = r.position();
        let taken = self.invoke(self.temp, 0, Some(r)).unwrap_or(false)
            && self.vm.f(RETURN).unwrap_or(0.) != 0.;
        if !taken {
            r.seek(pos)?
        }
        Ok(taken)
    }
    fn turned(&mut self, angles: [f32; 3]) -> bool {
        let f = self.vm.function(b"CSQC_Parse_SetAngles");
        f != 0
            && self.vm.set_v(arg(0), angles).is_ok()
            && self.vm.set_f(arg(1), 0.).is_ok()
            && self.run(f, 2)
            && self.vm.f(RETURN).unwrap_or(0.) != 0.
    }
}
