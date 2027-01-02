//! What the server asks of the rules of the game, whether they come as QuakeC or as a native module.
use super::*;

/// What the server calls. Those with a number hold the field the entity had for it: 0 for none.
#[derive(Clone, Copy, Debug)]
pub enum Call {
    /// True for the one before the computer players move.
    Frame(bool),
    PreThink,
    PostThink,
    NewParms,
    Connect,
    PutIn,
    Disconnect,
    Kill,
    Touch(i32),
    Think(i32),
    Blocked(i32),
    /// The words typed by a player, `say` and `say_team` (true) after nobody knew them, and `mod` of the server's console.
    /// The answer tells whether the rules took care of it.
    Command,
    Say(bool),
    Console,
    /// Before (false) and after a player's info changes: the answer of the first tells whether it may not.
    Info(bool),
    /// The game stands still, for so many milliseconds by now.
    Paused(i32),
}

/// The entities and globals of the rules, as words found by [`field`](Game::field) and [`global`](Game::global),
/// where -1 stands for what they do not have. Entities are numbers here, however the rules write them.
pub trait Game: Sized {
    /// Whether the rules bring players of their own.
    const BOTS: bool = false;
    fn field(&self, name: &[u8]) -> i32;
    fn global(&self, name: &[u8]) -> i32;
    fn function(&self, name: &[u8]) -> i32;
    fn i(&self, a: i32) -> Result<i32>;
    fn set_i(&mut self, a: i32, x: i32) -> Result<()>;
    fn ei(&self, e: i32, f: i32) -> Result<i32>;
    fn set_ei(&mut self, e: i32, f: i32, x: i32) -> Result<()>;
    fn field_words(&self) -> i32;
    fn edict_count(&self) -> i32;
    fn alive(&self, e: i32) -> bool;
    /// A new entity at the end; [`revive`](Game::revive) gives the slot of a dead one again, all zero.
    fn append(&mut self, w: &mut World) -> Result<i32>;
    fn revive(&mut self, w: &mut World, e: i32) -> Result<()>;
    fn bury(&mut self, e: i32) -> Result<()>;
    fn rand(&mut self) -> u32;
    fn text(&self, e: i32, f: i32) -> Result<&[u8]>;
    fn set_text(&mut self, e: i32, f: i32, text: &[u8]) -> Result<()>;
    /// The answer matters to those that say so.
    fn run(&mut self, w: &mut World, call: Call) -> Result<bool>;

    /// An entity as the rules write it, and back.
    fn written(&self, e: i32) -> i32 {
        e
    }
    fn read(&self, x: i32) -> i32 {
        x
    }
    fn who(&self, e: i32, f: i32) -> Result<i32> {
        Ok(self.read(self.ei(e, f)?))
    }
    fn set_who(&mut self, e: i32, f: i32, who: i32) -> Result<()> {
        self.set_ei(e, f, self.written(who))
    }
    fn one(&self, a: i32) -> Result<i32> {
        Ok(self.read(self.i(a)?))
    }
    fn set_one(&mut self, a: i32, who: i32) -> Result<()> {
        self.set_i(a, self.written(who))
    }
    fn f(&self, a: i32) -> Result<f32> {
        Ok(f32::from_bits(self.i(a)? as u32))
    }
    fn set_f(&mut self, a: i32, x: f32) -> Result<()> {
        self.set_i(a, x.to_bits() as i32)
    }
    fn set_v(&mut self, a: i32, v: Vec3) -> Result<()> {
        for (k, x) in v.into_iter().enumerate() {
            self.set_f(a + k as i32, x)?
        }
        Ok(())
    }
    fn ef(&self, e: i32, f: i32) -> Result<f32> {
        Ok(f32::from_bits(self.ei(e, f)? as u32))
    }
    fn set_ef(&mut self, e: i32, f: i32, x: f32) -> Result<()> {
        self.set_ei(e, f, x.to_bits() as i32)
    }
    fn ev(&self, e: i32, f: i32) -> Result<Vec3> {
        if f < 0 {
            return Ok([0.; 3]);
        }
        Ok([self.ef(e, f)?, self.ef(e, f + 1)?, self.ef(e, f + 2)?])
    }
    fn set_ev(&mut self, e: i32, f: i32, v: Vec3) -> Result<()> {
        if f >= 0 {
            for (k, x) in v.into_iter().enumerate() {
                self.set_ef(e, f + k as i32, x)?
            }
        }
        Ok(())
    }
}

impl Game for Vm<World> {
    fn field(&self, name: &[u8]) -> i32 {
        self.field(name)
    }
    fn global(&self, name: &[u8]) -> i32 {
        self.global(name)
    }
    fn function(&self, name: &[u8]) -> i32 {
        self.function(name)
    }
    fn i(&self, a: i32) -> Result<i32> {
        self.i(a)
    }
    fn set_i(&mut self, a: i32, x: i32) -> Result<()> {
        self.set_i(a, x)
    }
    fn ei(&self, e: i32, f: i32) -> Result<i32> {
        self.ei(e, f)
    }
    fn set_ei(&mut self, e: i32, f: i32, x: i32) -> Result<()> {
        self.set_ei(e, f, x)
    }
    fn field_words(&self) -> i32 {
        self.field_words()
    }
    fn edict_count(&self) -> i32 {
        self.edict_count()
    }
    fn alive(&self, e: i32) -> bool {
        self.alive(e)
    }
    fn append(&mut self, _: &mut World) -> Result<i32> {
        self.append()
    }
    fn revive(&mut self, _: &mut World, e: i32) -> Result<()> {
        self.revive(e)
    }
    fn bury(&mut self, e: i32) -> Result<()> {
        self.bury(e)
    }
    fn rand(&mut self) -> u32 {
        self.rand()
    }
    fn text(&self, e: i32, f: i32) -> Result<&[u8]> {
        self.string(self.ei(e, f)?)
    }
    fn set_text(&mut self, e: i32, f: i32, text: &[u8]) -> Result<()> {
        let text = self.new_string(text.to_vec())?;
        self.set_ei(e, f, text)
    }
    fn run(&mut self, w: &mut World, call: Call) -> Result<bool> {
        let n = w.n;
        let f = match call {
            Call::Frame(true)
            | Call::Command
            | Call::Say(_)
            | Call::Console
            | Call::Info(_)
            | Call::Paused(_) => 0,
            Call::Frame(false) => n.start_frame,
            Call::PreThink => n.pre_think,
            Call::PostThink => n.post_think,
            Call::NewParms => n.new_parms,
            Call::Connect => n.connect,
            Call::PutIn => n.put_in,
            Call::Disconnect => n.disconnect,
            Call::Kill => n.kill,
            Call::Touch(f) | Call::Think(f) | Call::Blocked(f) => f,
        };
        if f == 0 {
            return Ok(false);
        }
        self.call(&mut Context::new(w), f, 0).map(|()| true)
    }
}
