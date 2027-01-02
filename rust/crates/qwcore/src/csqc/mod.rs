//! Checked QuakeC v6 interpreter. All names and strings are Quake bytes.
use crate::proto::Reader;
use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    ops::Range,
};
mod builtins;
mod execute;
mod module;
pub use builtins::Random;
pub use module::Module;
#[cfg(test)]
mod tests;

pub const RETURN: i32 = 1;
pub const MAX_EDICTS: usize = 4096;
const MAX_BYTES: usize = 64 << 20;
pub const fn arg(n: u8) -> i32 {
    4 + 3 * n as i32
}

#[derive(Debug, PartialEq, Eq)]
pub struct VmError(pub String);
impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for VmError {}
type Result<T> = std::result::Result<T, VmError>;
fn error(s: impl fmt::Display) -> VmError {
    VmError(format!("csqc: {s}"))
}
fn display(s: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(s)
}
fn int(x: f32) -> i32 {
    if (-2147483648.0..2147483648.0).contains(&x) {
        x as i32
    } else {
        0
    }
}

pub struct Context<'a, 'b, H> {
    pub host: &'a mut H,
    reader: Option<&'a mut Reader<'b>>,
    numbers: Option<&'a mut BTreeMap<u16, i32>>,
    wide: bool,
    short: bool,
}
impl<'a, H> Context<'a, '_, H> {
    pub fn new(host: &'a mut H) -> Self {
        Self {
            host,
            reader: None,
            numbers: None,
            wide: false,
            short: false,
        }
    }
}
/// The last argument is the builtin number (zero for named builtins).
pub type Builtin<H> = fn(&mut Vm<H>, &mut Context<'_, '_, H>, i32) -> Result<()>;
pub type StateHook<H> = fn(&mut Vm<H>, &mut Context<'_, '_, H>, f32, i32) -> Result<()>;

struct Function {
    first: i32,
    locals: Range<usize>,
    parms: [u8; 8],
    name: Range<usize>,
}
struct Def {
    name: Range<usize>,
    kind: u8,
    ofs: i32,
}
pub struct Vm<H = ()> {
    text: Vec<u8>,
    code: Vec<[u16; 4]>,
    functions: Vec<Function>,
    globals: Vec<i32>,
    defs: Vec<Def>,
    fields: Vec<Def>,
    width: i32,
    data: Vec<i32>,
    live: Vec<bool>,
    free: VecDeque<i32>,
    temps: Vec<Vec<u8>>,
    unused: Vec<usize>,
    bytes: usize,
    collect_at: usize,
    builtins: BTreeMap<i32, Builtin<H>>,
    named: BTreeMap<Vec<u8>, Builtin<H>>,
    tokens: Vec<Vec<u8>>,
    random: builtins::Random,
    pub world_writable: bool,
    pub on_state: Option<StateHook<H>>,
    argc: u8,
    current: usize,
    depth: usize,
    calls: usize,
    budget: u32,
}

fn word(b: &[u8], i: usize) -> i32 {
    i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn half(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn name_range(text: &[u8], at: i32) -> Range<usize> {
    let start = at as usize;
    let Some(t) = text.get(start..) else {
        return 0..0;
    };
    start..start + t.iter().position(|&c| c == 0).unwrap_or(t.len())
}
impl<H> Vm<H> {
    pub fn new(b: &[u8]) -> Result<Self> {
        if b.len() < 60 {
            return Err(error("file too short"));
        }
        if word(b, 0) != 6 {
            return Err(error(format!(
                "bytecode version {}, expected 6",
                word(b, 0)
            )));
        }
        let lump = |n: usize, size: usize| {
            let at = word(b, 8 + n * 8) as usize;
            let count = word(b, 12 + n * 8) as usize;
            count
                .checked_mul(size)
                .and_then(|len| b.get(at..)?.get(..len))
                .ok_or_else(|| error("lump outside the file"))
        };
        let st = lump(0, 8)?;
        let gd = lump(1, 8)?;
        let fd = lump(2, 8)?;
        let funcs = lump(3, 36)?;
        let strings = lump(4, 1)?;
        let gl = lump(5, 4)?;
        let width = word(b, 56);
        let count = gl.len() / 4;
        if !(1..=65536).contains(&width)
            || !(28..=65536).contains(&count)
            || funcs.is_empty()
            || st.is_empty()
        {
            return Err(error("impossible sizes"));
        }
        let mut text = strings.to_vec();
        if text.last() != Some(&0) {
            text.push(0)
        }
        let mut globals: Vec<_> = gl.as_chunks::<4>().0.iter().map(|x| word(x, 0)).collect();
        globals.extend([0, 0]);
        let code = st
            .as_chunks::<8>()
            .0
            .iter()
            .map(|x| std::array::from_fn(|k| half(x, 2 * k)))
            .collect();
        let mut functions = Vec::new();
        for x in funcs.as_chunks::<36>().0 {
            let first = word(x, 0);
            let start = word(x, 4);
            let len = word(x, 8);
            let n = word(x, 24);
            if first >= (st.len() / 8) as i32 {
                return Err(error("function starts outside the code"));
            }
            let mut parms = [0; 8];
            let mut locals = 0..0;
            if first > 0 {
                if !(0..=8).contains(&n)
                    || len < 0
                    || start < 0
                    || i64::from(start) + i64::from(len) > count as i64
                {
                    return Err(error("function with impossible locals"));
                }
                locals = start as usize..(start + len) as usize;
                parms[..n as usize].copy_from_slice(&x[28..28 + n as usize]);
                if parms.iter().any(|&p| p > 3) {
                    return Err(error("parameter too big"));
                }
                if parms.iter().copied().sum::<u8>() as i32 > len {
                    return Err(error("function with impossible parameters"));
                }
            }
            functions.push(Function {
                first,
                locals,
                parms,
                name: name_range(&text, word(x, 16)),
            });
        }
        let definitions = |bytes: &[u8], limit: i32| -> Result<Vec<Def>> {
            let mut defs = Vec::new();
            for x in bytes.as_chunks::<8>().0 {
                let t = (half(x, 0) & 0x7fff) as usize;
                let ofs = i32::from(half(x, 2));
                let name = name_range(&text, word(x, 4));
                if name.is_empty() || t > 7 {
                    continue;
                }
                if ofs + if t == 3 { 3 } else { 1 } > limit {
                    return Err(error(format!(
                        "definition out of range: {}",
                        display(&text[name])
                    )));
                }
                defs.push(Def {
                    name,
                    kind: b"\0sfvednp"[t],
                    ofs,
                });
            }
            defs.sort_by_key(|d| &text[d.name.clone()]);
            defs.dedup_by_key(|d| &text[d.name.clone()]);
            Ok(defs)
        };
        let defs = definitions(gd, count as i32)?;
        let fields = definitions(fd, width)?;
        Ok(Self {
            text,
            code,
            functions,
            globals,
            defs,
            fields,
            width,
            data: vec![0; width as usize],
            live: vec![true],
            free: VecDeque::new(),
            temps: vec![],
            unused: vec![],
            bytes: 0,
            collect_at: 4096,
            builtins: BTreeMap::new(),
            named: BTreeMap::new(),
            tokens: vec![],
            random: builtins::Random::new(),
            world_writable: false,
            on_state: None,
            argc: 0,
            current: 0,
            depth: 0,
            calls: 0,
            budget: 0,
        })
    }
    fn bad(&self, s: impl fmt::Display) -> VmError {
        if self.current == 0 {
            error(s)
        } else {
            error(format!(
                "{s} in {}",
                display(&self.text[self.functions[self.current].name.clone()])
            ))
        }
    }
    pub fn builtin(&mut self, n: i32, f: Builtin<H>) -> Result<()> {
        if n <= 0 {
            return Err(error("invalid builtin number"));
        }
        self.builtins.insert(n, f);
        Ok(())
    }
    pub fn named_builtin(&mut self, name: &[u8], f: Builtin<H>) -> Result<()> {
        if name.is_empty() || name.contains(&0) {
            return Err(error("invalid builtin name"));
        }
        self.named.insert(name.to_vec(), f);
        Ok(())
    }
    pub fn has_builtin(&self, n: i32) -> bool {
        self.builtins.contains_key(&n)
    }
    pub fn function(&self, name: &[u8]) -> i32 {
        if name.is_empty() {
            return 0;
        }
        self.functions
            .iter()
            .position(|f| &self.text[f.name.clone()] == name)
            .unwrap_or(0) as i32
    }
    pub fn function_name(&self, n: i32) -> Result<&[u8]> {
        let f = self
            .functions
            .get(n as usize)
            .ok_or_else(|| self.bad("function out of range"))?;
        Ok(&self.text[f.name.clone()])
    }
    fn lookup(&self, defs: &[Def], name: &[u8]) -> i32 {
        defs.binary_search_by(|d| self.text[d.name.clone()].cmp(name))
            .map_or(-1, |k| defs[k].ofs)
    }
    pub fn global(&self, name: &[u8]) -> i32 {
        self.lookup(&self.defs, name)
    }
    pub fn field(&self, name: &[u8]) -> i32 {
        self.lookup(&self.fields, name)
    }
    pub fn field_type(&self, name: &[u8]) -> Option<u8> {
        let k = self
            .fields
            .binary_search_by(|d| self.text[d.name.clone()].cmp(name))
            .ok()?;
        Some(self.fields[k].kind)
    }
    pub fn globals_with_prefix(&self, prefix: &[u8]) -> impl Iterator<Item = (&[u8], i32)> {
        self.defs
            .iter()
            .map(|d| (&self.text[d.name.clone()], d.ofs))
            .filter(move |(n, _)| n.starts_with(prefix))
    }
    pub fn global_type(&self, ofs: i32) -> u8 {
        let mut kind = 0;
        for d in &self.defs {
            if d.ofs == ofs {
                kind = d.kind;
                if kind != b'f' {
                    break;
                }
            }
        }
        kind
    }
    pub fn globals(&self) -> &[i32] {
        &self.globals
    }
    pub fn argc(&self) -> u8 {
        self.argc
    }
    pub fn i(&self, a: i32) -> Result<i32> {
        self.globals
            .get(a as usize)
            .copied()
            .ok_or_else(|| self.bad("global out of range"))
    }
    pub fn set_i(&mut self, a: i32, x: i32) -> Result<()> {
        let Some(g) = self.globals.get_mut(a as usize) else {
            return Err(self.bad("global out of range"));
        };
        *g = x;
        Ok(())
    }
    pub fn f(&self, a: i32) -> Result<f32> {
        Ok(f32::from_bits(self.i(a)? as u32))
    }
    pub fn set_f(&mut self, a: i32, x: f32) -> Result<()> {
        self.set_i(a, x.to_bits() as i32)
    }
    pub fn v(&self, a: i32) -> Result<[f32; 3]> {
        Ok([self.f(a)?, self.f(a + 1)?, self.f(a + 2)?])
    }
    pub fn set_v(&mut self, a: i32, v: [f32; 3]) -> Result<()> {
        for (k, x) in v.into_iter().enumerate() {
            self.set_f(a + k as i32, x)?
        }
        Ok(())
    }
    pub fn s(&self, a: i32) -> Result<&[u8]> {
        self.string(self.i(a)?)
    }
    pub fn set_s(&mut self, a: i32, t: Vec<u8>) -> Result<()> {
        let h = self.new_string(t)?;
        self.set_i(a, h)
    }
    pub fn string(&self, h: i32) -> Result<&[u8]> {
        if h < 0 {
            return Ok(self.temps.get(!h as usize).map_or(&[], Vec::as_slice));
        }
        if h as usize >= self.text.len() {
            return Err(self.bad("string out of range"));
        }
        Ok(&self.text[name_range(&self.text, h)])
    }
    pub fn new_string(&mut self, t: Vec<u8>) -> Result<i32> {
        if t.is_empty() {
            return Ok(0);
        }
        if t.len() > MAX_BYTES - self.bytes {
            return Err(self.bad("out of string memory"));
        }
        self.bytes += t.len();
        let k = if let Some(k) = self.unused.pop() {
            self.temps[k] = t;
            k
        } else {
            self.temps.push(t);
            self.temps.len() - 1
        };
        Ok(!(k as i32))
    }
    pub fn strings(&self) -> usize {
        self.temps.len() - self.unused.len()
    }
    fn collect(&mut self) {
        let mut mark = vec![false; self.temps.len()];
        for &w in self.globals.iter().chain(&self.data) {
            if let Some(m) = mark.get_mut(!w as usize) {
                *m = true
            }
        }
        self.unused.clear();
        self.bytes = 0;
        for (k, t) in self.temps.iter_mut().enumerate() {
            if !mark[k] {
                *t = vec![]
            }
            if t.is_empty() {
                self.unused.push(k)
            }
            self.bytes += t.len()
        }
        self.collect_at = 4096.max(self.strings() * 2);
    }
    pub fn field_words(&self) -> i32 {
        self.width
    }
    pub fn edict_count(&self) -> i32 {
        self.live.len() as i32
    }
    pub fn alive(&self, e: i32) -> bool {
        self.live.get(e as usize) == Some(&true)
    }
    fn at(&self, e: i32, f: i32) -> Result<usize> {
        if !(0..self.edict_count()).contains(&e) {
            return Err(self.bad(format!("entity {e} does not exist")));
        }
        if !(0..self.width).contains(&f) {
            return Err(self.bad("field out of range"));
        }
        Ok((e * self.width + f) as usize)
    }
    pub fn spawn(&mut self) -> Result<i32> {
        if let Some(e) = self.free.pop_front() {
            self.live[e as usize] = true;
            self.clear(e);
            return Ok(e);
        }
        if self.live.len() >= MAX_EDICTS {
            return Err(self.bad("no free entities"));
        }
        self.data
            .try_reserve(self.width as usize)
            .map_err(|_| self.bad("no free entities"))?;
        self.data.resize(self.data.len() + self.width as usize, 0);
        self.live.push(true);
        Ok(self.edict_count() - 1)
    }
    /// A new entity at the end: a server keeps the slots of its dead ones for a while, and brings them back with
    /// [`Vm::revive`].
    pub fn append(&mut self) -> Result<i32> {
        let free = std::mem::take(&mut self.free);
        let e = self.spawn();
        self.free = free;
        e
    }
    /// An entity is as new again, dead or alive.
    pub fn revive(&mut self, e: i32) -> Result<()> {
        self.at(e, 0)?;
        self.live[e as usize] = true;
        self.clear(e);
        Ok(())
    }
    /// An entity dies but keeps its fields, and only [`Vm::revive`] uses its slot again.
    pub fn bury(&mut self, e: i32) -> Result<()> {
        self.at(e, 0)?;
        self.live[e as usize] = false;
        Ok(())
    }
    /// `rand()` of the C library, shared with the program's `random`.
    pub fn rand(&mut self) -> u32 {
        self.random.draw()
    }
    fn clear(&mut self, e: i32) {
        self.data[(e * self.width) as usize..][..self.width as usize].fill(0)
    }
    pub fn remove(&mut self, e: i32) -> Result<()> {
        if e == 0 {
            return Err(self.bad("remove(world)"));
        }
        if self.alive(e) {
            self.live[e as usize] = false;
            self.clear(e);
            self.free.push_back(e)
        }
        Ok(())
    }
    pub fn ei(&self, e: i32, f: i32) -> Result<i32> {
        if f < 0 {
            Ok(0)
        } else {
            Ok(self.data[self.at(e, f)?])
        }
    }
    pub fn set_ei(&mut self, e: i32, f: i32, x: i32) -> Result<()> {
        if f >= 0 {
            let k = self.at(e, f)?;
            self.data[k] = x
        }
        Ok(())
    }
    pub fn ef(&self, e: i32, f: i32) -> Result<f32> {
        Ok(f32::from_bits(self.ei(e, f)? as u32))
    }
    pub fn set_ef(&mut self, e: i32, f: i32, x: f32) -> Result<()> {
        self.set_ei(e, f, x.to_bits() as i32)
    }
    pub fn ev(&self, e: i32, f: i32) -> Result<[f32; 3]> {
        if f < 0 {
            return Ok([0.; 3]);
        }
        Ok([self.ef(e, f)?, self.ef(e, f + 1)?, self.ef(e, f + 2)?])
    }
    pub fn set_ev(&mut self, e: i32, f: i32, v: [f32; 3]) -> Result<()> {
        if f >= 0 {
            for (k, x) in v.into_iter().enumerate() {
                self.set_ef(e, f + k as i32, x)?
            }
        }
        Ok(())
    }
}
