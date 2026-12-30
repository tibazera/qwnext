//! QuakeC virtual machine for client modules (bytecode version 6). The module comes from a server, so nothing in it is trusted:
//! every offset, string, entity and jump is checked, and its time, its depth and its memory have an end. A [`Fault`] is the
//! worst that it can cause.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::client::script::from_bytes;

pub const MAX_EDICTS: usize = 4096;
pub const MAX_DEPTH: usize = 64;
/// Statements in one call from outside. What a builtin does counts too: see [`Vm::charge`].
pub const BUDGET: i64 = 10_000_000;
/// Bytes of text that a module may hold, each piece with [`TEXT_COST`] more for its place.
pub const MAX_TEXT: usize = 64 << 20;
const TEXT_COST: usize = 64;
/// Words in the fields of all the entities: 64 MB.
const MAX_FIELDS: usize = 16 << 20;
/// Texts that nothing holds are dropped when there are more than this.
const COLLECT_AT: usize = 4096;

/// Where a function leaves its result, and where its arguments are.
pub const RETURN: usize = 1;
const PARM: usize = 4;
const FIRST_FREE: usize = 28;

/// The place of an argument, from 0 to 7.
pub const fn arg(n: usize) -> usize {
    PARM + 3 * n
}

pub type Vector = [f32; 3];

/// Why a module was refused, or stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    TooShort,
    Version(i32),
    /// A part of the file is past its end.
    Lump,
    Sizes,
    /// A function with a start, locals or parameters that cannot be.
    Function(String),
    Definition(String),

    Global,
    Field,
    Entity(i32),
    Text,
    WorldWrite,
    OutsideWrite,
    Jump,
    Runaway,
    TooDeep,
    NoFreeEntity,
    RemovedWorld,
    Memory,
    NullCall,
    Opcode(u16),
    /// A builtin that this client does not have.
    Missing(i32, String),
    NoSelf,
    /// The module itself gave up: `error()`.
    Raised(String),
    /// A read when no message is being read, and one past its end.
    NoMessage,
    ShortRead,
    /// The function that was running.
    In(String, Box<Fault>),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::TooShort => f.write_str("file too short"),
            Fault::Version(v) => write!(f, "bytecode version {v}, expected 6"),
            Fault::Lump => f.write_str("lump outside the file"),
            Fault::Sizes => f.write_str("impossible sizes"),
            Fault::Function(name) => write!(f, "impossible function {name}"),
            Fault::Definition(name) => write!(f, "definition out of range: {name}"),
            Fault::Global => f.write_str("global out of range"),
            Fault::Field => f.write_str("field out of range"),
            Fault::Entity(e) => write!(f, "entity {e} does not exist"),
            Fault::Text => f.write_str("string out of range"),
            Fault::WorldWrite => f.write_str("write to the world"),
            Fault::OutsideWrite => f.write_str("write outside the entities"),
            Fault::Jump => f.write_str("jump outside the code"),
            Fault::Runaway => f.write_str("runaway loop"),
            Fault::TooDeep => f.write_str("calls too deep"),
            Fault::NoFreeEntity => f.write_str("no free entities"),
            Fault::RemovedWorld => f.write_str("remove(world)"),
            Fault::Memory => f.write_str("out of string memory"),
            Fault::NullCall => f.write_str("call of a null function"),
            Fault::Opcode(op) => write!(f, "opcode {op}"),
            Fault::Missing(n, name) => write!(f, "builtin #{n} ({name}) is not implemented"),
            Fault::NoSelf => f.write_str("state without self"),
            Fault::Raised(why) => write!(f, "error(): {why}"),
            Fault::NoMessage => f.write_str("read outside of a message"),
            Fault::ShortRead => f.write_str("read past the end of the message"),
            Fault::In(name, why) => write!(f, "{why} in {name}"),
        }
    }
}

impl std::error::Error for Fault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Fault::In(_, why) => Some(why),
            _ => None,
        }
    }
}

type Result<T> = std::result::Result<T, Fault>;

/// What the module may ask of the client.
pub trait Engine {
    /// `number` is 0 for a function declared by its name only. False: there is no such builtin.
    fn builtin(&mut self, vm: &mut Vm, number: i32, name: &[u8]) -> Result<bool>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Void,
    Text,
    Float,
    Vector,
    Entity,
    Field,
    Function,
    Pointer,
}

const KINDS: [Kind; 8] = [
    Kind::Void,
    Kind::Text,
    Kind::Float,
    Kind::Vector,
    Kind::Entity,
    Kind::Field,
    Kind::Function,
    Kind::Pointer,
];

#[derive(Clone, Copy)]
struct Statement {
    op: u16,
    a: u16,
    b: u16,
    c: u16,
}

struct Function {
    /// A statement; below 1, a builtin.
    first: i32,
    parm_start: usize,
    locals: usize,
    /// How many words each has.
    parms: Vec<u8>,
    name: Vec<u8>,
}

type Defs = BTreeMap<Vec<u8>, (Kind, usize)>;

/// What of the module never changes.
struct Code {
    statements: Vec<Statement>,
    functions: Vec<Function>,
    by_name: BTreeMap<Vec<u8>, i32>,
    globals: Defs,
    fields: Defs,
    /// The module's own strings; ends with a NUL.
    text: Vec<u8>,
}

#[derive(Default)]
struct Temp {
    text: Vec<u8>,
    used: bool,
    mark: bool,
}

pub struct Vm {
    code: Arc<Code>,
    /// Only while the module starts.
    pub world_writable: bool,
    globals: Vec<u32>,
    fields: Vec<u32>,
    field_words: usize,
    /// The locals of every caller on the way down.
    saved: Vec<u32>,
    live: Vec<bool>,
    free_edicts: std::collections::VecDeque<usize>,
    /// Handle -(index + 1).
    temps: Vec<Temp>,
    free_temps: Vec<usize>,
    text_bytes: usize,
    collect_at: usize,
    argc: usize,
    depth: usize,
    current: i32,
    budget: i64,
}

/// A whole number of a float; 0 for one that has none.
pub fn whole(x: f32) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        x as i32
    } else {
        0
    }
}

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The bytes from `at` to the NUL.
fn text_at(text: &[u8], at: usize) -> &[u8] {
    let rest = text.get(at..).unwrap_or_default();
    let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
    &rest[..end]
}

/// The file, whose offsets are all checked before.
struct File<'a>(&'a [u8]);

impl File<'_> {
    fn i32(&self, at: usize) -> i32 {
        let bytes = self.0.get(at..).and_then(<[u8]>::first_chunk);
        bytes.map_or(0, |b| i32::from_le_bytes(*b))
    }

    fn u16(&self, at: usize) -> u16 {
        let bytes = self.0.get(at..).and_then(<[u8]>::first_chunk);
        bytes.map_or(0, |b| u16::from_le_bytes(*b))
    }

    /// Where the records of a lump are.
    fn lump(&self, n: usize, size: usize) -> Result<impl ExactSizeIterator<Item = usize> + use<>> {
        let part = |at| usize::try_from(self.i32(at)).map_err(|_| Fault::Lump);
        let (start, count) = (part(8 + 8 * n)?, part(12 + 8 * n)?);
        let end = count.checked_mul(size).and_then(|n| n.checked_add(start));
        if end.is_none_or(|end| end > self.0.len()) {
            return Err(Fault::Lump);
        }
        Ok((0..count).map(move |k| start + k * size))
    }
}

impl Vm {
    /// Refuses a file that is not a sane module.
    pub fn new(data: &[u8]) -> Result<Vm> {
        if data.len() < 60 {
            return Err(Fault::TooShort);
        }
        let file = File(data);
        if file.i32(0) != 6 {
            return Err(Fault::Version(file.i32(0)));
        }
        let (statements, globals) = (file.lump(0, 8)?, file.lump(5, 4)?);
        let (global_defs, field_defs) = (file.lump(1, 8)?, file.lump(2, 8)?);
        let (functions, strings) = (file.lump(3, 36)?, file.lump(4, 1)?);
        let field_words = usize::try_from(file.i32(56)).unwrap_or(0);
        let global_count = globals.len();
        if !(1..=65536).contains(&field_words)
            || !(FIRST_FREE..=65536).contains(&global_count)
            || functions.len() == 0
            || statements.len() == 0
        {
            return Err(Fault::Sizes);
        }
        let mut text: Vec<u8> = strings.map(|at| data[at]).collect();
        if text.last() != Some(&0) {
            text.push(0);
        }
        let name = |at: usize| {
            let at = usize::try_from(file.i32(at));
            at.map_or(&[][..], |at| text_at(&text, at)).to_vec()
        };
        let statements: Vec<_> = statements
            .map(|at| Statement {
                op: file.u16(at),
                a: file.u16(at + 2),
                b: file.u16(at + 4),
                c: file.u16(at + 6),
            })
            .collect();

        let mut by_name = BTreeMap::new();
        let mut list = Vec::with_capacity(functions.len());
        for (number, at) in (0..).zip(functions) {
            let mut f = Function {
                first: file.i32(at),
                parm_start: 0,
                locals: 0,
                parms: Vec::new(),
                name: name(at + 16),
            };
            let bad = |f: &Function| Fault::Function(from_bytes(&f.name));
            if usize::try_from(f.first).is_ok_and(|first| first >= statements.len()) {
                return Err(bad(&f));
            }
            if f.first > 0 {
                let part = |at| usize::try_from(file.i32(at)).ok();
                let (Some(start), Some(locals), Some(count @ 0..=8)) =
                    (part(at + 4), part(at + 8), part(at + 24))
                else {
                    return Err(bad(&f));
                };
                f.parms = data[at + 28..][..count].to_vec();
                let words: usize = f.parms.iter().map(|&n| usize::from(n)).sum();
                if start + locals > global_count || words > locals || f.parms.iter().any(|&n| n > 3)
                {
                    return Err(bad(&f));
                }
                (f.parm_start, f.locals) = (start, locals);
            }
            if !f.name.is_empty() {
                by_name.entry(f.name.clone()).or_insert(number);
            }
            list.push(f);
        }

        fn defs(
            file: &File<'_>,
            at: impl Iterator<Item = usize>,
            name: impl Fn(usize) -> Vec<u8>,
            limit: usize,
        ) -> Result<Defs> {
            let mut to = Defs::new();
            for at in at {
                let (kind, offset) = (file.u16(at) & 0x7fff, usize::from(file.u16(at + 2)));
                let (name, kind) = (name(at + 4), KINDS.get(usize::from(kind)));
                let Some(&kind) = kind.filter(|_| !name.is_empty()) else {
                    continue;
                };
                let words = if kind == Kind::Vector { 3 } else { 1 };
                if offset + words > limit {
                    return Err(Fault::Definition(from_bytes(&name)));
                }
                to.entry(name).or_insert((kind, offset));
            }
            Ok(to)
        }
        let global_defs = defs(&file, global_defs, name, global_count)?;
        let field_defs = defs(&file, field_defs, name, field_words)?;
        let mut globals: Vec<u32> = globals.map(|at| file.i32(at) as u32).collect();
        globals.extend([0; 2]); // a vector at the last offset stays inside
        Ok(Vm {
            code: Arc::new(Code {
                statements,
                functions: list,
                by_name,
                globals: global_defs,
                fields: field_defs,
                text,
            }),
            world_writable: false,
            globals,
            fields: vec![0; field_words],
            field_words,
            saved: Vec::new(),
            live: vec![true],
            free_edicts: Default::default(),
            temps: Vec::new(),
            free_temps: Vec::new(),
            text_bytes: 0,
            collect_at: COLLECT_AT,
            argc: 0,
            depth: 0,
            current: 0,
            budget: BUDGET,
        })
    }

    /// 0 when the module has none.
    pub fn function(&self, name: &str) -> i32 {
        self.code.by_name.get(name.as_bytes()).copied().unwrap_or(0)
    }

    pub fn global(&self, name: &str) -> Option<usize> {
        self.code.globals.get(name.as_bytes()).map(|d| d.1)
    }

    pub fn field(&self, name: &str) -> Option<usize> {
        self.code.fields.get(name.as_bytes()).map(|d| d.1)
    }

    /// Those whose name starts so: the rest of the name, the kind and the place.
    pub fn globals_with(&self, prefix: &str) -> Vec<(String, Kind, usize)> {
        let first = prefix.as_bytes().to_vec();
        let from = self.code.globals.range(first..);
        let named = from.map_while(|(name, &(_, at))| {
            let rest = name.strip_prefix(prefix.as_bytes())?;
            Some((from_bytes(rest), self.global_kind(at), at))
        });
        named.collect()
    }

    /// Of a place: the `_x` of a vector is a float of its own at the same one.
    fn global_kind(&self, at: usize) -> Kind {
        let mut kinds = self.code.globals.values().filter(|d| d.1 == at);
        let other = kinds.clone().find(|d| d.0 != Kind::Float);
        other.or(kinds.next()).map_or(Kind::Void, |d| d.0)
    }

    pub fn argc(&self) -> usize {
        self.argc
    }

    /// Work done outside of the statements, in about their size: a module must not hang the client through a builtin either.
    pub fn charge(&mut self, work: usize) -> Result<()> {
        if self.depth == 0 {
            return Ok(()); // the client's own, between two calls
        }
        self.budget -= i64::try_from(work).unwrap_or(BUDGET);
        if self.budget < 0 {
            return Err(Fault::Runaway);
        }
        Ok(())
    }

    fn word(&self, at: usize) -> Result<u32> {
        self.globals.get(at).copied().ok_or(Fault::Global)
    }

    fn put(&mut self, at: usize, value: u32) -> Result<()> {
        *self.globals.get_mut(at).ok_or(Fault::Global)? = value;
        Ok(())
    }

    // For the client, whose offsets are those of `arg`, `RETURN` and `global`: any other reads as 0 and takes no value.

    pub fn i(&self, at: usize) -> i32 {
        self.word(at).unwrap_or(0) as i32
    }

    pub fn f(&self, at: usize) -> f32 {
        f32::from_bits(self.word(at).unwrap_or(0))
    }

    pub fn v(&self, at: usize) -> Vector {
        [0, 1, 2].map(|k| self.f(at + k))
    }

    pub fn set_i(&mut self, at: usize, x: i32) {
        _ = self.put(at, x as u32);
    }

    pub fn set_f(&mut self, at: usize, x: f32) {
        _ = self.put(at, x.to_bits());
    }

    pub fn set_v(&mut self, at: usize, x: Vector) {
        for (k, x) in x.into_iter().enumerate() {
            self.set_f(at + k, x);
        }
    }

    pub fn set_s(&mut self, at: usize, x: impl Into<Vec<u8>>) -> Result<()> {
        let handle = self.new_string(x.into())?;
        self.set_i(at, handle);
        Ok(())
    }

    /// The string of a global. Long ones count as work.
    pub fn s(&mut self, at: usize) -> Result<Vec<u8>> {
        let text = self.string(self.i(at))?.to_vec();
        self.charge(text.len() / 32)?;
        Ok(text)
    }

    pub fn string(&self, handle: i32) -> Result<&[u8]> {
        match usize::try_from(handle) {
            Ok(at) if at < self.code.text.len() => Ok(text_at(&self.code.text, at)),
            Ok(_) => Err(Fault::Text),
            Err(_) => {
                let temp = self.temps.get(!handle as usize).filter(|t| t.used);
                Ok(temp.map_or(&[], |t| &t.text))
            }
        }
    }

    /// Without looking for its end.
    fn is_empty(&self, handle: i32) -> Result<bool> {
        match usize::try_from(handle) {
            Ok(at) => self.code.text.get(at).map(|&c| c == 0).ok_or(Fault::Text),
            Err(_) => self.string(handle).map(<[u8]>::is_empty),
        }
    }

    /// Lives while a global or a field holds it.
    pub fn new_string(&mut self, text: Vec<u8>) -> Result<i32> {
        if text.is_empty() {
            return Ok(0);
        }
        self.charge(text.len() / 32)?;
        self.text_bytes += text.len() + TEXT_COST;
        if self.text_bytes > MAX_TEXT {
            return Err(Fault::Memory);
        }
        let at = self.free_temps.pop().unwrap_or_else(|| {
            self.temps.push(Temp::default());
            self.temps.len() - 1
        });
        self.temps[at] = Temp {
            text,
            used: true,
            mark: false,
        };
        Ok(!(at as i32))
    }

    pub fn strings(&self) -> usize {
        self.temps.len() - self.free_temps.len()
    }

    /// Drops the strings that no global and no field holds. Any word that looks like a handle keeps its string.
    fn collect(&mut self) {
        for t in &mut self.temps {
            t.mark = false;
        }
        for &word in self.globals.iter().chain(&self.fields) {
            let handle = word as i32;
            if handle < 0
                && let Some(t) = self.temps.get_mut(!handle as usize)
            {
                t.mark = true;
            }
        }
        self.free_temps.clear();
        self.text_bytes = 0;
        for (k, t) in self.temps.iter_mut().enumerate() {
            if !t.mark {
                *t = Temp::default();
            }
            if t.used {
                self.text_bytes += t.text.len() + TEXT_COST;
            } else {
                self.free_temps.push(k);
            }
        }
        self.collect_at = COLLECT_AT.max(self.strings() * 2);
    }

    // The entities: 0 is the world. A field that the module does not have (`None`) reads as 0 and takes no value.

    pub fn spawn(&mut self) -> Result<i32> {
        self.charge(self.field_words / 8)?;
        let e = match self.free_edicts.pop_back() {
            Some(e) => e,
            None => {
                let e = self.live.len();
                if e >= MAX_EDICTS || self.fields.len() + self.field_words > MAX_FIELDS {
                    return Err(Fault::NoFreeEntity);
                }
                self.live.push(false);
                self.fields.resize(self.fields.len() + self.field_words, 0);
                e
            }
        };
        self.live[e] = true;
        self.fields[e * self.field_words..][..self.field_words].fill(0);
        Ok(e as i32)
    }

    pub fn remove(&mut self, ent: i32) -> Result<()> {
        if ent == 0 {
            return Err(Fault::RemovedWorld);
        }
        if self.is_alive(ent) {
            self.charge(self.field_words / 8)?;
            let e = ent as usize;
            self.live[e] = false;
            self.fields[e * self.field_words..][..self.field_words].fill(0);
            // used again as late as possible: the module may still hold the number
            self.free_edicts.push_front(e);
        }
        Ok(())
    }

    pub fn is_alive(&self, ent: i32) -> bool {
        usize::try_from(ent).is_ok_and(|e| self.live.get(e) == Some(&true))
    }

    /// The numbers that entities have, or had.
    pub fn edicts(&self) -> std::ops::Range<i32> {
        1..self.live.len() as i32
    }

    fn field_at(&self, ent: i32, field: i32) -> Result<usize> {
        let e = usize::try_from(ent).ok().filter(|&e| e < self.live.len());
        let e = e.ok_or(Fault::Entity(ent))?;
        let field = usize::try_from(field).ok();
        let field = field.filter(|&f| f < self.field_words);
        Ok(e * self.field_words + field.ok_or(Fault::Field)?)
    }

    pub fn ei(&self, ent: i32, field: Option<usize>) -> Result<i32> {
        match field {
            Some(f) => Ok(self.fields[self.field_at(ent, f as i32)?] as i32),
            None => Ok(0),
        }
    }

    pub fn ef(&self, ent: i32, field: Option<usize>) -> Result<f32> {
        self.ei(ent, field).map(|x| f32::from_bits(x as u32))
    }

    pub fn ev(&self, ent: i32, field: Option<usize>) -> Result<Vector> {
        let mut out = [0.0; 3];
        for (k, out) in out.iter_mut().enumerate() {
            *out = self.ef(ent, field.map(|f| f + k))?;
        }
        Ok(out)
    }

    pub fn set_ei(&mut self, ent: i32, field: Option<usize>, x: i32) -> Result<()> {
        if let Some(f) = field {
            let at = self.field_at(ent, f as i32)?;
            self.fields[at] = x as u32;
        }
        Ok(())
    }

    pub fn set_ef(&mut self, ent: i32, field: Option<usize>, x: f32) -> Result<()> {
        self.set_ei(ent, field, x.to_bits() as i32)
    }

    pub fn set_ev(&mut self, ent: i32, field: Option<usize>, x: Vector) -> Result<()> {
        for (k, x) in x.into_iter().enumerate() {
            self.set_ef(ent, field.map(|f| f + k), x)?;
        }
        Ok(())
    }

    /// Runs a function, with its arguments in [`arg`]. May come from inside of a builtin.
    pub fn call(&mut self, function: i32, argc: usize, engine: &mut dyn Engine) -> Result<()> {
        let code = Arc::clone(&self.code);
        if self.depth == 0 {
            self.budget = BUDGET;
            self.saved.clear();
        }
        let (current, depth) = (self.current, self.depth);
        self.argc = argc;
        let result = self.run(&code, function, depth + 1, engine);
        let place = std::mem::replace(&mut self.current, current);
        self.depth = depth;
        match result {
            Err(why @ Fault::In(..)) => return Err(why),
            Err(why) => {
                let within = usize::try_from(place).ok().filter(|&n| n > 0);
                let within = within.and_then(|n| code.functions.get(n));
                return Err(match within {
                    Some(f) => Fault::In(from_bytes(&f.name), Box::new(why)),
                    None => why,
                });
            }
            Ok(()) => {}
        }
        if depth == 0 && self.strings() > self.collect_at {
            self.collect();
        }
        Ok(())
    }

    fn vector(&self, at: usize) -> Result<Vector> {
        Ok([self.float(at)?, self.float(at + 1)?, self.float(at + 2)?])
    }

    fn float(&self, at: usize) -> Result<f32> {
        self.word(at).map(f32::from_bits)
    }

    fn put_float(&mut self, at: usize, x: f32) -> Result<()> {
        self.put(at, x.to_bits())
    }

    fn put_vector(&mut self, at: usize, x: Vector) -> Result<()> {
        for (k, x) in x.into_iter().enumerate() {
            self.put_float(at + k, x)?;
        }
        Ok(())
    }

    fn same_text(&mut self, a: usize, b: usize) -> Result<bool> {
        let (a, b) = (self.word(a)? as i32, self.word(b)? as i32);
        if a == b {
            return Ok(true);
        }
        let (a, b) = (self.string(a)?, self.string(b)?);
        let (same, work) = (a == b, (a.len() + b.len()) / 32);
        self.charge(work)?;
        Ok(same)
    }

    /// The fields that an address (opcode 30) names, for a write.
    fn target(&self, at: usize, words: usize) -> Result<usize> {
        let to = self.word(at)? as usize;
        if to < self.field_words && !self.world_writable {
            return Err(Fault::WorldWrite);
        }
        if to + words > self.fields.len() {
            return Err(Fault::OutsideWrite);
        }
        Ok(to)
    }

    fn run(
        &mut self,
        code: &Code,
        function: i32,
        depth: usize,
        engine: &mut dyn Engine,
    ) -> Result<()> {
        let number = usize::try_from(function).ok().filter(|&n| n > 0);
        let me = number
            .and_then(|n| code.functions.get(n))
            .ok_or(Fault::NullCall)?;
        let Some(first) = usize::try_from(me.first).ok().filter(|&n| n > 0) else {
            self.charge(1)?;
            let number = me.first.checked_neg().unwrap_or(0);
            if !engine.builtin(self, number, &me.name)? {
                return Err(Fault::Missing(number, from_bytes(&me.name)));
            }
            return Ok(());
        };
        if depth > MAX_DEPTH {
            return Err(Fault::TooDeep);
        }
        self.depth = depth;
        self.current = function;
        // The locals are the caller's again on the way out; a fault ends the module, so there is nothing to restore then.
        let locals = me.parm_start..me.parm_start + me.locals;
        let base = self.saved.len();
        self.saved.extend(&self.globals[locals.clone()]);
        self.charge(me.locals / 8)?;
        let mut to = me.parm_start;
        for (p, &words) in me.parms.iter().enumerate() {
            for k in 0..usize::from(words) {
                self.globals[to] = self.globals[arg(p) + k];
                to += 1;
            }
        }

        let mut pc = first;
        loop {
            let st = *code.statements.get(pc).ok_or(Fault::Jump)?;
            self.budget -= 1;
            if self.budget < 0 {
                return Err(Fault::Runaway);
            }
            let (a, b, c) = (usize::from(st.a), usize::from(st.b), usize::from(st.c));
            let mut jump = None;
            match st.op {
                // done, return
                0 | 43 => {
                    for k in 0..3 {
                        self.globals[RETURN + k] = self.word(a + k)?;
                    }
                    self.globals[locals].copy_from_slice(&self.saved[base..]);
                    self.saved.truncate(base);
                    return Ok(());
                }
                1 => self.put_float(c, self.float(a)? * self.float(b)?)?,
                2 => self.put_float(c, dot(self.vector(a)?, self.vector(b)?))?,
                3 => {
                    let k = self.float(a)?;
                    self.put_vector(c, self.vector(b)?.map(|x| k * x))?;
                }
                4 => {
                    let k = self.float(b)?;
                    self.put_vector(c, self.vector(a)?.map(|x| x * k))?;
                }
                5 => {
                    let (x, y) = (self.float(a)?, self.float(b)?);
                    self.put_float(c, if y == 0.0 { 0.0 } else { x / y })?;
                }
                6 => self.put_float(c, self.float(a)? + self.float(b)?)?,
                8 => self.put_float(c, self.float(a)? - self.float(b)?)?,
                7 | 9 => {
                    let (x, y) = (self.vector(a)?, self.vector(b)?);
                    let of = |k: usize| {
                        if st.op == 7 { x[k] + y[k] } else { x[k] - y[k] }
                    };
                    self.put_vector(c, [0, 1, 2].map(of))?;
                }
                10..=23 => {
                    let yes = match st.op {
                        10 => self.float(a)? == self.float(b)?,
                        11 => self.vector(a)? == self.vector(b)?,
                        12 => self.same_text(a, b)?,
                        13 | 14 => self.word(a)? == self.word(b)?,
                        15 => self.float(a)? != self.float(b)?,
                        16 => self.vector(a)? != self.vector(b)?,
                        17 => !self.same_text(a, b)?,
                        18 | 19 => self.word(a)? != self.word(b)?,
                        20 => self.float(a)? <= self.float(b)?,
                        21 => self.float(a)? >= self.float(b)?,
                        22 => self.float(a)? < self.float(b)?,
                        _ => self.float(a)? > self.float(b)?,
                    };
                    self.put_float(c, f32::from(yes))?;
                }
                // a field; its address
                24..=30 => {
                    let (ent, field) = (self.word(a)? as i32, self.word(b)? as i32);
                    if st.op == 30 {
                        self.put(c, self.field_at(ent, field)? as u32)?;
                    } else {
                        for k in 0..if st.op == 25 { 3 } else { 1 } {
                            let at = self.field_at(ent, field.saturating_add(k))?;
                            self.put(c + k as usize, self.fields[at])?;
                        }
                    }
                }
                31 | 33..=36 => self.put(b, self.word(a)?)?,
                32 => self.put_vector(b, self.vector(a)?)?,
                37..=42 => {
                    let words = if st.op == 38 { 3 } else { 1 };
                    let to = self.target(b, words)?;
                    for k in 0..words {
                        self.fields[to + k] = self.word(a + k)?;
                    }
                }
                44 => self.put_float(c, f32::from(!self.truth(a)?))?,
                45 => {
                    let none = self.vector(a)? == [0.0; 3];
                    self.put_float(c, f32::from(none))?;
                }
                46 => {
                    let none = self.is_empty(self.word(a)? as i32)?;
                    self.put_float(c, f32::from(none))?;
                }
                47 | 48 => self.put_float(c, f32::from(self.word(a)? == 0))?,
                49 | 50 => {
                    if self.truth(a)? == (st.op == 49) {
                        jump = Some(st.b);
                    }
                }
                51..=59 => {
                    self.argc = usize::from(st.op) - 51;
                    let called = self.word(a)? as i32;
                    self.run(code, called, depth + 1, engine)?;
                    self.depth = depth;
                    self.current = function;
                }
                60 => {
                    let ent = self.global("self").ok_or(Fault::NoSelf)?;
                    let ent = self.i(ent);
                    let time = self.global("time").map_or(0.0, |at| self.f(at));
                    self.set_ef(ent, self.field("frame"), self.float(a)?)?;
                    self.set_ei(ent, self.field("think"), self.word(b)? as i32)?;
                    self.set_ef(ent, self.field("nextthink"), time + 0.1)?;
                }
                61 => jump = Some(st.a),
                62 | 63 => {
                    let (x, y) = (self.truth(a)?, self.truth(b)?);
                    let yes = if st.op == 62 { x && y } else { x || y };
                    self.put_float(c, f32::from(yes))?;
                }
                64 | 65 => {
                    let (x, y) = (whole(self.float(a)?), whole(self.float(b)?));
                    let bits = if st.op == 64 { x & y } else { x | y };
                    self.put_float(c, bits as f32)?;
                }
                op => return Err(Fault::Opcode(op)),
            }
            pc = match jump {
                Some(by) => pc.checked_add_signed(isize::from(by as i16)),
                None => Some(pc + 1),
            }
            .ok_or(Fault::Jump)?;
        }
    }

    /// -0 is false.
    fn truth(&self, at: usize) -> Result<bool> {
        Ok(self.word(at)? << 1 != 0)
    }

    /// For the comparison with the C++: the globals, then the fields of the entities.
    pub fn memory(&self) -> [&[u32]; 2] {
        [&self.globals, &self.fields]
    }
}
