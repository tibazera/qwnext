use super::*;

impl<H> Vm<H> {
    pub fn call(&mut self, ctx: &mut Context<'_, '_, H>, function: i32, argc: u8) -> Result<()> {
        if argc > 8 {
            return Err(self.bad("too many arguments"));
        }
        // Builtins can call back into the VM without entering a bytecode frame.
        if self.calls >= 64 {
            return Err(self.bad("calls too deep"));
        }
        if self.calls == 0 {
            self.budget = 10_000_000
        }
        self.argc = argc;
        self.calls += 1;
        let result = self.run(ctx, function);
        self.calls -= 1;
        if result.is_ok() && self.calls == 0 && self.strings() > self.collect_at {
            self.collect()
        }
        result
    }
    fn run(&mut self, ctx: &mut Context<'_, '_, H>, function: i32) -> Result<()> {
        let index = function as usize;
        if index == 0 || index >= self.functions.len() {
            return Err(self.bad("call of a null function"));
        }
        let me = &self.functions[index];
        if me.first <= 0 {
            let name = &self.text[me.name.clone()];
            let n = me
                .first
                .checked_neg()
                .ok_or_else(|| self.bad("invalid builtin number"))?;
            let callback = if n == 0 {
                self.named.get(name).ok_or_else(|| {
                    self.bad(format!("builtin {} is not implemented", display(name)))
                })?
            } else {
                self.builtins.get(&n).ok_or_else(|| {
                    self.bad(format!(
                        "builtin #{n} ({}) is not implemented",
                        display(name)
                    ))
                })?
            };
            return callback(self, ctx, n);
        }
        if self.depth >= 64 {
            return Err(self.bad("calls too deep"));
        }
        let locals = me.locals.clone();
        let saved = self.globals[locals.clone()].to_vec();
        let mut dest = locals.start;
        for (p, &size) in me.parms.iter().enumerate() {
            for k in 0..size {
                self.globals[dest] = self.globals[4 + 3 * p + k as usize];
                dest += 1
            }
        }
        let before = self.current;
        self.current = index;
        self.depth += 1;
        let result = self.execute(ctx, i64::from(me.first));
        self.depth -= 1;
        self.current = before;
        if result.is_ok() {
            self.globals[locals].copy_from_slice(&saved)
        }
        result
    }
    fn execute(&mut self, ctx: &mut Context<'_, '_, H>, mut pc: i64) -> Result<()> {
        loop {
            let &[op, a, b, c] = self
                .code
                .get(pc as usize)
                .ok_or_else(|| self.bad("jump outside the code"))?;
            self.budget = self
                .budget
                .checked_sub(1)
                .ok_or_else(|| self.bad("runaway loop"))?;
            let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
            pc += 1;
            match op {
                0 | 43 => {
                    for k in 0..3 {
                        self.globals[1 + k] = self.i(a + k as i32)?
                    }
                    return Ok(());
                }
                49 | 50 => {
                    if self.truth(a)? == (op == 49) {
                        pc += i64::from(b as i16) - 1
                    }
                }
                51..=59 => {
                    self.argc = (op - 51) as u8;
                    self.run(ctx, self.i(a)?)?
                }
                60 => {
                    if let Some(hook) = self.on_state {
                        hook(self, ctx, self.f(a)?, self.i(b)?)?
                    } else {
                        let g = self.global(b"self");
                        let time = self.global(b"time");
                        if g < 0 {
                            return Err(self.bad("state without self"));
                        }
                        let e = self.i(g)?;
                        self.set_ef(e, self.field(b"frame"), self.f(a)?)?;
                        self.set_ei(e, self.field(b"think"), self.i(b)?)?;
                        self.set_ef(
                            e,
                            self.field(b"nextthink"),
                            if time < 0 { 0. } else { self.f(time)? } + 0.1,
                        )?;
                    }
                }
                61 => pc += i64::from(a as i16) - 1,
                _ => self.operation(op, a, b, c)?,
            }
        }
    }
    fn truth(&self, a: i32) -> Result<bool> {
        Ok(self.i(a)? & i32::MAX != 0)
    }
    fn operation(&mut self, op: u16, a: i32, b: i32, c: i32) -> Result<()> {
        let x = match op {
            1 => self.f(a)? * self.f(b)?,
            2 => {
                let x = self.v(a)?;
                let y = self.v(b)?;
                x[0] * y[0] + x[1] * y[1] + x[2] * y[2]
            }
            3 => {
                let k = self.f(a)?;
                return self.set_v(c, self.v(b)?.map(|y| k * y));
            }
            4 => {
                let k = self.f(b)?;
                return self.set_v(c, self.v(a)?.map(|x| x * k));
            }
            5 => {
                if self.f(b)? == 0. {
                    0.
                } else {
                    self.f(a)? / self.f(b)?
                }
            }
            6 => self.f(a)? + self.f(b)?,
            7 | 9 => {
                let x = self.v(a)?;
                let y = self.v(b)?;
                return self.set_v(
                    c,
                    std::array::from_fn(|k| if op == 7 { x[k] + y[k] } else { x[k] - y[k] }),
                );
            }
            8 => self.f(a)? - self.f(b)?,
            10 | 15 => f32::from((self.f(a)? == self.f(b)?) == (op == 10)),
            11 | 16 => f32::from((self.v(a)? == self.v(b)?) == (op == 11)),
            12 | 17 => {
                f32::from((self.i(a)? == self.i(b)? || self.s(a)? == self.s(b)?) == (op == 12))
            }
            13 | 14 | 18 | 19 => f32::from((self.i(a)? == self.i(b)?) == (op < 15)),
            20 => f32::from(self.f(a)? <= self.f(b)?),
            21 => f32::from(self.f(a)? >= self.f(b)?),
            22 => f32::from(self.f(a)? < self.f(b)?),
            23 => f32::from(self.f(a)? > self.f(b)?),
            24..=29 => {
                let e = self.i(a)?;
                let f = self.i(b)?;
                for k in 0..if op == 25 { 3 } else { 1 } {
                    self.set_i(c + k, self.data[self.at(e, f + k)?])?
                }
                return Ok(());
            }
            30 => return self.set_i(c, self.at(self.i(a)?, self.i(b)?)? as i32),
            32 => return self.set_v(b, self.v(a)?),
            31..=36 => return self.set_i(b, self.i(a)?),
            37..=42 => {
                let width = if op == 38 { 3 } else { 1 };
                let at = self.i(b)? as u32 as usize;
                if at < (self.width as usize) && !self.world_writable {
                    return Err(self.bad("write to the world"));
                }
                if at > self.data.len().saturating_sub(width) || width > self.data.len() {
                    return Err(self.bad("write outside the entities"));
                }
                for k in 0..width {
                    self.data[at + k] = self.i(a + k as i32)?
                }
                return Ok(());
            }
            44 => f32::from(!self.truth(a)?),
            45 => f32::from(self.f(a)? == 0. && self.f(a + 1)? == 0. && self.f(a + 2)? == 0.),
            46 => f32::from(self.i(a)? == 0 || self.s(a)?.is_empty()),
            47 | 48 => f32::from(self.i(a)? == 0),
            62 => f32::from(self.truth(a)? && self.truth(b)?),
            63 => f32::from(self.truth(a)? || self.truth(b)?),
            64 => (int(self.f(a)?) & int(self.f(b)?)) as f32,
            65 => (int(self.f(a)?) | int(self.f(b)?)) as f32,
            _ => return Err(self.bad(format!("opcode {op}"))),
        };
        self.set_f(c, x)
    }
}
