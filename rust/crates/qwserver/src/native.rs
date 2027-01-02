//! Rules that come as a native module, as KTX does: a library with `dllEntry` and `vmMain`, interface 16 to 18 of ezquakesv.
//!
//! The library runs inside this program and can do all this program can: open only one the player installed.
#![allow(unsafe_code)] // the memory and the functions of the module; each use says what must hold
use super::*;
use builtins::send;
use qwcore::{csqc::Random, fs::Vfs, proto::protocol::Usercmd};
use std::{
    cell::Cell,
    collections::HashMap,
    ffi::{CStr, c_char},
    marker::PhantomData,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

type Syscall = extern "C" fn(
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
    isize,
) -> isize;
type Entry = unsafe extern "C" fn(Syscall);
type Main =
    unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32) -> isize;

/// `entvars_t` and `globalvars_t` of every module, in order; `*` marks three numbers.
const ENTITY: &str = "modelindex *absmin *absmax ltime lastruntime movetype solid *origin *oldorigin *velocity *angles \
    *avelocity classname model frame skin effects *mins *maxs *size touch use think blocked nextthink groundentity health \
    frags weapon weaponmodel weaponframe currentammo ammo_shells ammo_nails ammo_rockets ammo_cells items takedamage chain \
    deadflag *view_ofs button0 button1 button2 impulse fixangle *v_angle netname enemy flags colormap team max_health \
    teleport_time armortype armorvalue waterlevel watertype ideal_yaw yaw_speed aiment goalentity spawnflags target \
    targetname dmg_take dmg_save dmg_inflictor owner *movedir message sounds noise noise1 noise2 noise3";
const GLOBAL: &str = "self other world time frametime newmis force_retouch mapname serverflags total_secrets \
    total_monsters found_secrets killed_monsters parm1 parm2 parm3 parm4 parm5 parm6 parm7 parm8 parm9 parm10 parm11 \
    parm12 parm13 parm14 parm15 parm16 *v_forward *v_up *v_right trace_allsolid trace_startsolid trace_fraction \
    *trace_endpos *trace_plane_normal trace_plane_dist trace_ent trace_inopen trace_inwater msg_entity";

/// Where each name is, counted in words from `at`, and the word after the last.
fn layout(names: &str, mut at: i32) -> (HashMap<Vec<u8>, i32>, i32) {
    let mut map = HashMap::new();
    for name in names.split_whitespace() {
        let (name, words) = name.strip_prefix('*').map_or((name, 1), |name| (name, 3));
        map.insert(name.as_bytes().to_vec(), at);
        at += words
    }
    (map, at)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GameData {
    ents: usize,
    sizeofent: i32,
    global: usize,
    fields: usize,
    api: i32,
    maxentities: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Field {
    name: usize,
    ofs: i32,
    kind: i32,
}

/// The module keeps its state in its own variables, so one copy of it runs at a time.
static LOADED: AtomicBool = AtomicBool::new(false);
struct Turn;
impl Drop for Turn {
    fn drop(&mut self) {
        LOADED.store(false, Ordering::Release)
    }
}

thread_local! {
    /// Who the module talks to while it runs; `None` at any other time.
    static NOW: Cell<Option<(*mut Module, *mut World)>> = const { Cell::new(None) };
}

pub struct Module {
    main: Main,
    ents: &'static [Cell<i32>],
    globals: &'static [Cell<i32>],
    fields: HashMap<Vec<u8>, i32>,
    names: HashMap<Vec<u8>, i32>,
    /// Words of an entity.
    width: i32,
    /// Entities there is room for.
    most: i32,
    count: i32,
    alive: Vec<bool>,
    api: i32,
    random: Random,
    /// What went wrong in a call of the module: it cannot be told, whoever called it is.
    failed: Option<VmError>,
    /// What the map says is in it, and how much of it was read.
    entities: String,
    read: usize,
    /// The start of a command for the console of each player.
    stuffed: [Vec<u8>; 32],
    /// Files open for reading, and how far.
    open: Vec<Option<(Vec<u8>, usize)>>,
    /// In this order: unloaded first, then another may be loaded.
    _library: libloading::Library,
    _turn: Turn,
    /// Its memory has no locks.
    _here: PhantomData<*mut ()>,
}

/// What a map starts with, beside itself.
#[derive(Default)]
pub struct Setup {
    /// What the module and `exec` may read.
    pub files: Option<Arc<Vfs>>,
    /// Commands to run before the rules start.
    pub commands: Vec<u8>,
    pub seed: i32,
    /// What the map before left.
    pub kept: Option<Kept>,
}
/// What outlives a map: variables and notes.
pub struct Kept {
    cvars: Cvars,
    localinfo: std::collections::BTreeMap<Vec<u8>, Vec<u8>>,
}

impl Server<Module> {
    pub fn open(map: &str, bsp: &[u8], library: &Path, setup: Setup) -> Result<Self> {
        let (mut w, mut text) = World::open(map, bsp)?;
        let mut v = Module::load(library)?;
        w.files = setup.files;
        if let Some(kept) = setup.kept {
            w.keep(kept.cvars);
            w.localinfo = kept.localinfo
        }
        w.console(&setup.commands)?;
        console::run(&mut v, &mut w)?;
        w.next_map = None;
        v.init(&mut w, setup.seed)?;
        w.look_up(&v)?;
        for e in 0..v.most {
            v.revive(&mut w, e)?;
            v.alive[e as usize] = e <= CLIENTS
        }
        v.count = CLIENTS + 1;
        for (f, x) in [(w.f.modelindex, 1.), (w.f.solid, 4.), (w.f.movetype, 7.)] {
            v.set_ef(0, f, x)?
        }
        v.set_f(w.g.time, w.time as f32)?;
        physics::call(&mut v, &mut w, 0, 0, Call::Frame(false))?;
        if w.cvars.get(b"sv_loadentfiles") != 0.
            && let Some(own) = w
                .files
                .as_ref()
                .and_then(|f| f.read(&format!("maps/{map}.ent"), false, 0))
        {
            text = String::from_utf8_lossy(&own).into_owned()
        }
        v.entities = text;
        v.call(&mut w, 1, &[])?;
        Self::settle(v, w)
    }
    /// The end of the map, which the rules hear of.
    pub fn close(mut self) -> Result<Kept> {
        self.vm.call(&mut self.world, 2, &[])?;
        Ok(Kept {
            cvars: self.world.cvars,
            localinfo: self.world.localinfo,
        })
    }
}

impl Module {
    fn load(path: &Path) -> Result<Self> {
        if !cfg!(all(target_arch = "x86_64", target_pointer_width = "64")) {
            return Err(error("game modules run on 64-bit x86 only"));
        }
        if LOADED.swap(true, Ordering::Acquire) {
            return Err(error("a game module is already running"));
        }
        let turn = Turn;
        let bad = |e: libloading::Error| VmError(format!("{}: {e}", path.display()));
        // SAFETY: what the library does when it loads is up to who installed it, as the module says at the top.
        let library = unsafe { libloading::Library::new(path) }.map_err(bad)?;
        // SAFETY: these are the types of the two functions in every module of this interface.
        let (entry, main) = unsafe {
            (
                *library.get::<Entry>(b"dllEntry\0").map_err(bad)?,
                *library.get::<Main>(b"vmMain\0").map_err(bad)?,
            )
        };
        // SAFETY: only keeps the pointer. The module calls it with fewer arguments and as a variadic function, which on
        // x86-64 puts them in the same places; the rest are not looked at, but for calls that have them.
        unsafe { entry(syscall) };
        Ok(Self {
            main,
            ents: &[],
            globals: &[],
            fields: HashMap::new(),
            names: HashMap::new(),
            width: 1,
            most: 0,
            count: 0,
            alive: vec![],
            api: 0,
            random: Random::new(),
            failed: None,
            entities: String::new(),
            read: 0,
            stuffed: Default::default(),
            open: vec![],
            _library: library,
            _turn: turn,
            _here: PhantomData,
        })
    }
    fn init(&mut self, w: &mut World, seed: i32) -> Result<()> {
        w.set(b"sv_pr2references", b"0");
        let data = self.call(w, 0, &[(w.time * 1000.) as i32, seed])?;
        if data == 0 {
            return Err(error("the game module does not start"));
        }
        // SAFETY: GAME_INIT answers with a gameData_t that lives as long as the module.
        let data = unsafe { (data as *const GameData).read_unaligned() };
        let (fields, least) = layout(ENTITY, 0);
        let (names, globals) = layout(GLOBAL, 28);
        if !(16..=18).contains(&data.api) {
            return Err(VmError(format!(
                "game interface {}, not 16 to 18",
                data.api
            )));
        }
        if w.cvars.get(b"sv_pr2references") == 0. {
            return Err(error("the game module is too old: no sv_pr2references"));
        }
        if data.sizeofent % 4 != 0
            || !(least..=1 << 20).contains(&(data.sizeofent / 4))
            || !(CLIENTS + 2..=1 << 16).contains(&data.maxentities)
            || data.ents == 0
            || data.ents % 8 != 0
            || data.global == 0
            || data.global % 4 != 0
        {
            return Err(error("bad game module data"));
        }
        self.width = data.sizeofent / 4;
        self.most = data.maxentities.min(qwcore::csqc::MAX_EDICTS as i32);
        // SAFETY: the module says so many entities of this size start there, and the fixed part of its globals. They are
        // static variables, used from this thread only and always through cells, as the module writes them too.
        unsafe {
            let words = self.width as usize * self.most as usize;
            self.ents = std::slice::from_raw_parts(data.ents as *const Cell<i32>, words);
            self.globals =
                std::slice::from_raw_parts(data.global as *const Cell<i32>, globals as usize)
        }
        self.fields = fields;
        self.names = names;
        let mut at = data.fields as *const Field;
        for _ in 0..4096 {
            if at.is_null() {
                break;
            }
            // SAFETY: a list of these that ends with one without a name, which stops this.
            let field = unsafe { at.read_unaligned() };
            at = at.wrapping_add(1);
            let name = text(field.name as isize).to_ascii_lowercase();
            if name.is_empty() {
                break;
            }
            // Three words at most: a field that would leave its entity is not there.
            if field.ofs >= 0 && field.ofs % 4 == 0 && field.ofs / 4 + 3 <= self.width {
                self.fields.entry(name).or_insert(field.ofs / 4);
            }
        }
        self.count = self.most;
        self.alive = vec![true; self.most as usize];
        self.api = data.api;
        Ok(())
    }
    /// Calls the module, which may call back before it returns.
    fn call(&mut self, w: &mut World, what: i32, with: &[i32]) -> Result<isize> {
        let a = |i: usize| with.get(i).copied().unwrap_or_default();
        let (main, me) = (self.main, std::ptr::from_mut(self));
        let before = NOW.replace(Some((me, std::ptr::from_mut(w))));
        // SAFETY: the library is loaded as long as `self` lives, and `self` and `w` are not touched here until it returns:
        // in between they belong to `syscall`.
        let answer = unsafe { main(what, a(0), a(1), a(2), 0, 0, 0, 0, 0, 0, 0, 0, 0) };
        NOW.set(before);
        // SAFETY: as above; nothing else points at it now.
        match unsafe { (*me).failed.take() } {
            Some(e) => Err(e),
            None => Ok(answer),
        }
    }
    fn spot(&self, e: i32, f: i32) -> Result<&Cell<i32>> {
        if !(0..self.count).contains(&e) || f >= self.width {
            return Err(error("bad entity"));
        }
        let at = e as usize * self.width as usize + f as usize;
        self.ents.get(at).ok_or_else(|| error("bad entity"))
    }
    fn entity(&self, e: isize) -> Result<i32> {
        Some(e as i32)
            .filter(|e| (0..self.count).contains(e))
            .ok_or_else(|| error("the game asks for an entity that is not there"))
    }
    /// The address of an entity as the module has it, and the entity at one.
    fn address(&self, e: i32) -> isize {
        self.ents.as_ptr() as isize + e as isize * self.width as isize * 4
    }
    fn at(&self, p: isize) -> Result<i32> {
        let from = p.wrapping_sub(self.ents.as_ptr() as isize);
        if from < 0 {
            return Err(error("the game has a bad entity"));
        }
        self.entity((from / (self.width as isize * 4)).min(i32::MAX as isize))
    }
    /// The place, in the memory of an entity, of the pointer that its text field stands for.
    fn place(&self, offset: i32) -> Option<*mut usize> {
        let end = self.ents.len() as i64 * 4 - 8;
        (offset > 0 && i64::from(offset) <= end)
            .then(|| (self.ents.as_ptr() as usize + offset as usize) as *mut usize)
    }
}

/// A text of the module; an address of nothing is an empty one.
fn text<'a>(p: isize) -> &'a [u8] {
    if p == 0 {
        return &[];
    }
    // SAFETY: the module gives texts that end in 0, its own, and does not change them during the call. Where it may run
    // again before the last use, a copy is made first.
    unsafe { CStr::from_ptr(p as *const c_char) }.to_bytes()
}
/// Writes a text where the module has room for `room` bytes with the 0 at the end.
fn store(p: isize, room: isize, text: &[u8]) {
    let room = room as i32;
    if p == 0 || room <= 0 {
        return;
    }
    let n = text.len().min(room as usize - 1);
    // SAFETY: the module says there is room for so much; it may be the text's own place.
    unsafe {
        std::ptr::copy(text.as_ptr(), p as *mut u8, n);
        *(p as *mut u8).add(n) = 0
    }
}

impl Game for Module {
    const BOTS: bool = true;
    fn field(&self, name: &[u8]) -> i32 {
        let found = self.fields.get(&name.to_ascii_lowercase());
        found.copied().unwrap_or(-1)
    }
    fn global(&self, name: &[u8]) -> i32 {
        self.names.get(name).copied().unwrap_or(-1)
    }
    fn function(&self, _: &[u8]) -> i32 {
        0
    }
    fn i(&self, a: i32) -> Result<i32> {
        if a < 0 {
            return Ok(0);
        }
        let spot = self.globals.get(a as usize);
        spot.map(Cell::get).ok_or_else(|| error("bad global"))
    }
    fn set_i(&mut self, a: i32, x: i32) -> Result<()> {
        if a < 0 {
            return Ok(());
        }
        let spot = self.globals.get(a as usize);
        spot.ok_or_else(|| error("bad global"))?.set(x);
        Ok(())
    }
    fn ei(&self, e: i32, f: i32) -> Result<i32> {
        if f < 0 {
            return Ok(0);
        }
        Ok(self.spot(e, f)?.get())
    }
    fn set_ei(&mut self, e: i32, f: i32, x: i32) -> Result<()> {
        if f >= 0 {
            self.spot(e, f)?.set(x)
        }
        Ok(())
    }
    fn field_words(&self) -> i32 {
        self.width
    }
    fn edict_count(&self) -> i32 {
        self.count
    }
    fn alive(&self, e: i32) -> bool {
        e < self.count && self.alive.get(e as usize) == Some(&true)
    }
    fn append(&mut self, w: &mut World) -> Result<i32> {
        if self.count == self.most {
            return Err(error("no free entity"));
        }
        self.count += 1;
        self.revive(w, self.count - 1)?;
        Ok(self.count - 1)
    }
    fn revive(&mut self, w: &mut World, e: i32) -> Result<()> {
        for f in 0..self.width {
            self.spot(e, f)?.set(0)
        }
        self.alive[e as usize] = true;
        // The module has more to say of it than zeros: where its texts are.
        let (at, before) = (self.global(b"self"), self.i(self.global(b"self"))?);
        self.set_one(at, e)?;
        let done = self.call(w, 20, &[]);
        self.set_i(at, before)?;
        done.map(|_| ())
    }
    fn bury(&mut self, e: i32) -> Result<()> {
        self.entity(e as isize)?;
        self.alive[e as usize] = false;
        Ok(())
    }
    fn rand(&mut self) -> u32 {
        self.random.draw()
    }
    fn text(&self, e: i32, f: i32) -> Result<&[u8]> {
        let Some(place) = self.place(self.ei(e, f)?) else {
            return Ok(&[]);
        };
        // SAFETY: inside the entities, where the module keeps a pointer to a text or 0.
        Ok(text(unsafe { place.read_unaligned() } as isize))
    }
    /// Texts are the module's: it asks for what it wants to have.
    fn set_text(&mut self, _: i32, _: i32, _: &[u8]) -> Result<()> {
        Ok(())
    }
    fn written(&self, e: i32) -> i32 {
        e.saturating_mul(self.width * 4)
    }
    fn read(&self, x: i32) -> i32 {
        x / (self.width * 4)
    }
    fn run(&mut self, w: &mut World, call: Call) -> Result<bool> {
        let now = (w.time * 1000.) as i32;
        let (what, with) = match call {
            Call::Frame(bots) => (11, [now, i32::from(bots)]),
            Call::PreThink => (8, [0; 2]),
            Call::PostThink => (10, [0; 2]),
            Call::NewParms => (13, [0; 2]),
            Call::Connect => (3, [0; 2]),
            Call::PutIn => (4, [0; 2]),
            Call::Disconnect => (6, [0; 2]),
            Call::Kill | Call::Command => (7, [0; 2]),
            Call::Touch(_) => (15, [0; 2]),
            Call::Think(_) => (16, [0; 2]),
            Call::Blocked(_) => (17, [0; 2]),
            Call::Say(team) => (18, [i32::from(team), 0]),
            Call::Console => (14, [0; 2]),
            Call::Info(after) => (5, [i32::from(after), 0]),
            Call::Paused(ms) => (19, [ms, 0]),
        };
        Ok(self.call(w, what, &with)? as i32 != 0)
    }
}

#[rustfmt::skip]
extern "C" fn syscall(
    a: isize, b: isize, c: isize, d: isize, e: isize, f: isize, g: isize, h: isize,
    i: isize, j: isize, k: isize, l: isize, m: isize, n: isize, o: isize, p: isize,
) -> isize {
    let Some((v, w)) = NOW.get() else {
        return 0; // nobody is running it
    };
    // SAFETY: `Module::call` put them there and waits; the module is one thread, so this is their only user now.
    let (v, w) = unsafe { (&mut *v, &mut *w) };
    let args = [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p];
    // Nothing may unwind through the module.
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serve(v, w, &args)));
    match done.unwrap_or_else(|_| Err(VmError(format!("call {a} of the game failed")))) {
        Ok(x) => x,
        Err(e) => {
            v.failed.get_or_insert(e);
            0
        }
    }
}

/// One call of the module to the server, numbered as `gameImport_t`.
fn serve(v: &mut Module, w: &mut World, a: &[isize; 16]) -> Result<isize> {
    let int = |k: usize| a[k] as i32;
    let real = |k: usize| f32::from_bits(a[k] as u32);
    let three = |k: usize| [real(k), real(k + 1), real(k + 2)];
    let float = |x: f64| (x as f32).to_bits() as isize;
    match a[0] {
        0 => return Ok(18),
        1 | 75 => w.event(Event::Print(text(a[1]).to_vec())),
        2 => {
            let said = String::from_utf8_lossy(text(a[1])).into_owned();
            return Err(VmError(said));
        }
        3 => {
            let Module { entities, read, .. } = v;
            let mut rest = entities.get(*read..).unwrap_or_default();
            let word = token(&mut rest)?;
            // Two quotes are an empty word, the end of the text is none.
            let more =
                !word.is_empty() || entities[*read..entities.len() - rest.len()].ends_with('"');
            store(a[1], a[2], word.as_bytes());
            *read = entities.len() - rest.len();
            return Ok(isize::from(more));
        }
        4 => return Ok(area::spawn(v, w)? as isize),
        5 => {
            let e = v.entity(a[1])?;
            if e <= CLIENTS {
                return Err(error("the game removes the world or a player"));
            }
            area::free(v, w, e)?
        }
        6 | 7 => {
            precache_name(w, a[0] == 6, text(a[1]))?;
        }
        8 => builtins::light_style(w, int(1), text(a[2]))?,
        9 => {
            let e = v.entity(a[1])?;
            v.set_ev(e, w.f.origin, three(2))?;
            area::link(v, w, e)?
        }
        10 => area::size(v, w, v.entity(a[1])?, three(2), three(5))?,
        11 => {
            let (e, name) = (v.entity(a[1])?, text(a[2]));
            let Some(i) = w.models.iter().position(|m| m == name) else {
                let name = String::from_utf8_lossy(name);
                return Err(VmError(format!("no precache: {name}")));
            };
            if let Some(place) = v.place(v.ei(e, w.f.model)?) {
                // SAFETY: inside the entities, where the module keeps the pointer to this text, here its own.
                unsafe { place.write_unaligned(a[2] as usize) }
            }
            builtins::set_model(v, w, e, i)?
        }
        12 => w.reliable.add(&console::line(int(1), text(a[2]))),
        13 | 14 => {
            let Ok(i) = slot(int(1)) else {
                return Ok(0);
            };
            if a[0] == 13 {
                w.tell(i, int(2), text(a[3]))
            } else if w.active[i] {
                let mut b = Writer::default();
                b.u8(26);
                b.string(text(a[2]));
                w.direct[i].add(&b.bytes)
            }
        }
        15 => {
            w.flush_signon()?;
            builtins::ambient(w, three(1), text(a[4]), real(5), real(6))?
        }
        16 => {
            let (e, loud) = (v.entity(a[1])?, (real(4) * 255.) as i32);
            builtins::start_sound(v, w, e, int(2), text(a[3]), loud, real(5))?
        }
        17 => {
            let pass = v.entity(a[8])?;
            let t = area::trace(v, w, pass, three(1), three(4), ([0.; 3], [0.; 3]), int(7))?;
            builtins::tell_trace(v, w, &t)?
        }
        58 => {
            let pass = v.entity(a[8])?;
            let t = area::trace(
                v,
                w,
                pass,
                three(1),
                three(4),
                (three(9), three(12)),
                int(7),
            )?;
            builtins::tell_trace(v, w, &t)?
        }
        18 => {
            let me = v.one(w.g.this)?;
            return Ok(monsters::check_client(v, w, me)? as isize);
        }
        19 => {
            let i = slot(int(1)).ok();
            match (i, text(a[2])) {
                (_, _) if int(3) & 2 != 0 => {} // for a recording only
                (None, _) => return Err(error("the game sends a command to nobody")),
                (Some(i), b"disconnect\n") => w.dropped[i] = true,
                (Some(i), line) => {
                    let wait = &mut v.stuffed[i];
                    if wait.len() + line.len() >= 1400 {
                        return Err(error("the game sends too long a command"));
                    }
                    wait.extend(line);
                    if wait.contains(&b'\n') {
                        let mut b = Writer::default();
                        b.u8(9);
                        b.string(&std::mem::take(wait));
                        if w.active[i] {
                            w.direct[i].add(&b.bytes)
                        }
                    }
                }
            }
        }
        20 => w.console(text(a[1]))?,
        21 => return Ok(float(f64::from(w.cvars.get(text(a[1]))))),
        22 => w.change(text(a[1]), text(a[2])),
        66 => w.change(text(a[1]), &console::written(real(2))),
        67 => store(a[2], a[3], w.cvars.text(text(a[1]))),
        23 => {
            let center = vector(a[2])?;
            for e in v.at(a[1])? + 1..v.count {
                if !v.alive(e) || v.ef(e, w.f.solid)? == 0. {
                    continue;
                }
                let (at, (lo, hi)) = (v.ev(e, w.f.origin)?, area::bounds(v, w, e)?);
                let way: Vec3 = std::array::from_fn(|k| {
                    let middle = f64::from(at[k]) + f64::from(lo[k] + hi[k]) * 0.5;
                    (f64::from(center[k]) - middle) as f32
                });
                if area::dot(way, way).sqrt() <= real(3) {
                    return Ok(v.address(e));
                }
            }
        }
        24 => {
            let (e, me) = (v.entity(a[1])?, v.i(w.g.this)?);
            let moves = physics::ONGROUND | physics::FLY | physics::SWIM;
            if physics::flags(v, w, e)? & moves == 0 {
                return Ok(0);
            }
            let done = monsters::walk(v, w, e, monsters::ahead(real(2), real(3)), true);
            v.set_i(w.g.this, me)?;
            return Ok(isize::from(done?));
        }
        25 => return Ok(isize::from(monsters::drop(v, w, v.entity(a[1])?)?)),
        26 => return Ok(isize::from(area::bottom(v, w, v.entity(a[1])?)?)),
        27 => return Ok(w.collision.point_contents(&three(1)) as isize),
        28 => {
            let next = (int(1).max(-1) + 1..v.count).find(|&e| v.alive(e));
            return Ok(next.unwrap_or_default() as isize);
        }
        88 => {
            let next = (v.at(a[1])? + 1..=CLIENTS).find(|&e| w.active[e as usize - 1]);
            return Ok(next.map_or(0, |e| v.address(e)));
        }
        73 => {
            let (word, name) = (int(2) / 4, text(a[3]));
            let Some(pointer) =
                (int(2) % 8 == 0 && word >= 0 && word + 2 <= v.width).then_some(word as usize * 4)
            else {
                return Err(error("the game searches by a bad field"));
            };
            for e in v.at(a[1])? + 1..v.count {
                // SAFETY: a pointer to a text inside entity `e`, or 0.
                let value =
                    unsafe { ((v.address(e) as usize + pointer) as *const usize).read_unaligned() };
                if v.alive(e) && value != 0 && text(value as isize) == name {
                    return Ok(v.address(e));
                }
            }
        }
        29 | 36 => {} // never aims; what follows is for everybody
        45 => w.flush_signon()?,
        30 => {
            let e = v.entity(a[1])?;
            w.flush_signon()?;
            builtins::make_static(v, w, e)?
        }
        31 => builtins::set_parms(v, w, int(1))?,
        32 => {
            let (map, ents) = (text(a[1]).to_vec(), text(a[2]));
            let path = format!("maps/{}.bsp", String::from_utf8_lossy(&map));
            let there = w
                .files
                .as_ref()
                .is_none_or(|f| f.read(&path, true, 0).is_some());
            if !there {
                w.print(format!("Can't find {path}\n").as_bytes())
            } else if w.next_map.is_none() {
                let more = if ents.is_empty() { &b""[..] } else { b" " };
                w.next_map = Some([&map[..], more, ents].concat())
            }
        }
        33 => {
            if slot(int(1)).is_ok() && slot(int(2)).is_ok() {
                w.event(Event::Frag(int(1), int(2)))
            }
        }
        34 => store(a[3], a[4], &key_of(w, int(1), text(a[2]))),
        35 => {
            let bytes = std::mem::take(&mut w.multicast);
            let mode = match int(4) {
                _ if v.api == 0 || bytes.is_empty() => return Ok(0),
                7 if v.api < 18 => 17,
                6.. if v.api < 18 => return Err(error("the game sends to a bad group")),
                mode => mode,
            };
            match mode {
                16 | 17 => {} // for recordings
                6 | 7 | 9 | 10 => {
                    let i = slot(v.one(w.g.msg_entity)?)?;
                    if matches!(mode, 7 | 10) {
                        w.direct[i].add(&bytes)
                    } else if w.unreliable[i].len() + bytes.len() <= 1450 {
                        w.unreliable[i].extend(&bytes)
                    }
                }
                _ => builtins::multicast(v, w, three(1), mode, &bytes)?,
            }
        }
        37..=44 => {
            let mut b = Writer::default();
            match a[0] {
                37 | 38 => b.u8(int(2) as u8),
                39 | 44 => b.s16(int(2) as i16),
                40 => b.s32(int(2)),
                41 => b.u8(angle(real(2))),
                42 => b.s16(coord(real(2))),
                _ => b.string(text(a[2])),
            }
            send(w, int(1), v.one(w.g.msg_entity)?, &b.bytes)?
        }
        49 => return Ok(float(f64::from(real(1)).sin())),
        50 => return Ok(float(f64::from(real(1)).cos())),
        51 => return Ok(float(f64::from(real(1)).atan2(f64::from(real(2))))),
        52 => return Ok(float(f64::from(real(1)).sqrt())),
        53 => return Ok(float(f64::from(real(1)).floor())),
        54 => return Ok(float(f64::from(real(1)).ceil())),
        55 => return Ok(float(f64::from(real(1)).acos())),
        46 => {
            // SAFETY: the module says there is room for so much at each place.
            unsafe { std::ptr::write_bytes(a[1] as *mut u8, a[2] as u8, length(a[3])?) }
            return Ok(a[1]);
        }
        47 => {
            // SAFETY: the module says there is room for so much at each place.
            unsafe { std::ptr::copy(a[2] as *const u8, a[1] as *mut u8, length(a[3])?) }
            return Ok(a[1]);
        }
        48 => {
            let (room, from) = (length(a[3])?, text(a[2]));
            let n = from.len().min(room);
            // SAFETY: the module says there is room for so much at each place.
            unsafe {
                std::ptr::copy(from.as_ptr(), a[1] as *mut u8, n);
                std::ptr::write_bytes((a[1] as *mut u8).add(n), 0, room - n)
            }
            return Ok(a[1]);
        }
        69..=72 => {
            let (mut x, mut y) = (text(a[1]).to_vec(), text(a[2]).to_vec());
            if a[0] >= 71 {
                x.make_ascii_lowercase();
                y.make_ascii_lowercase()
            }
            if a[0] == 70 || a[0] == 72 {
                x.truncate(length(a[3])?);
                y.truncate(length(a[3])?)
            }
            return Ok(x.cmp(&y) as isize);
        }
        85 => {
            let from = text(a[2]);
            store(a[1], a[3], from);
            return Ok(from.len() as isize);
        }
        86 => {
            let (to, from) = (text(a[1]).len() as isize, text(a[2]));
            store(a[1] + to, a[3] - to, from);
            return Ok(to + from.len() as isize);
        }
        56 => return Ok(w.args.words.len() as isize),
        57 => store(a[2], a[3], w.args.get(int(1).max(0) as usize)),
        83 => store(a[1], a[2], &w.args.rest),
        84 => w.args = console::Args::new(text(a[1])),
        59 => {
            let path = String::from_utf8_lossy(text(a[1])).replace('\\', "/");
            // ponytail: reading only. What KTX writes, its records, waits for a place to keep them in.
            let data = (int(3) <= 1)
                .then(|| w.files.as_ref()?.read(&path, false, 0))
                .flatten();
            let free = v.open.iter().position(Option::is_none);
            let (Some(data), Some(out)) = (data, std::ptr::NonNull::new(a[2] as *mut i32)) else {
                return Ok(-1);
            };
            let at = free.unwrap_or(v.open.len());
            if at == 32 {
                return Ok(-1);
            }
            let size = data.len() as isize;
            if at == v.open.len() {
                v.open.push(None)
            }
            v.open[at] = Some((data, 0));
            // SAFETY: the module's variable for the number of the file.
            unsafe { out.as_ptr().write_unaligned(at as i32 + 1) };
            return Ok(size);
        }
        60..=64 => {
            let file = if a[0] == 61 || a[0] == 62 {
                int(3)
            } else {
                int(1)
            };
            let file = usize::try_from(file - 1)
                .ok()
                .and_then(|i| v.open.get_mut(i));
            let Some(file) = file.filter(|f| f.is_some()) else {
                return Ok(if a[0] >= 63 { -1 } else { 0 });
            };
            let Some((data, at)) = file else {
                return Ok(0);
            };
            match a[0] {
                60 => *file = None,
                61 if a[1] != 0 => {
                    let room = usize::try_from(int(2)).unwrap_or_default();
                    let piece = &data[*at..(*at + room).min(data.len())];
                    // SAFETY: the module has room for `room` bytes there, and this is no more.
                    unsafe { std::ptr::copy(piece.as_ptr(), a[1] as *mut u8, piece.len()) };
                    *at += piece.len();
                    return Ok(piece.len() as isize);
                }
                63 => {
                    let from = match a[3] {
                        0 => *at,
                        1 => data.len(),
                        2 => 0,
                        _ => return Ok(-1),
                    };
                    let to = from.checked_add_signed(a[2]).filter(|&to| to <= data.len());
                    let Some(to) = to else {
                        return Ok(-1);
                    };
                    *at = to
                }
                64 => return Ok(*at as isize),
                _ => {}
            }
        }
        65 => return Ok(files(w, text(a[1]), text(a[2]), a[3], a[4], int(5))),
        68 => return Ok(-1), // no extension of the interface yet: the game does without
        74 => {
            let (me, other) = (v.i(w.g.this)?, v.i(w.g.other)?);
            let done = console::run(v, w);
            v.set_i(w.g.this, me)?;
            v.set_i(w.g.other, other)?;
            done?
        }
        76 => {
            let said = console::answer(v, w, text(a[1]))?;
            store(a[2], a[3], &said)
        }
        77 => {
            let (i, asked) = (slot(v.at(a[1])?)?, text(a[2]).to_vec());
            let said = console::answer(v, w, &asked)?;
            for piece in said.chunks(1000) {
                w.tell(i, 2, piece)
            }
        }
        78 => {
            return Ok(add_bot(
                v,
                w,
                text(a[1]).to_vec(),
                int(2),
                int(3),
                text(a[4]).to_vec(),
            )? as isize);
        }
        79..=81 | 91 => {
            let Ok(i) = slot(int(1)) else {
                return Ok(0);
            };
            match (a[0], w.bots[i].is_some()) {
                (91, false) => set_info(v, w, i, text(a[2]).to_vec(), text(a[3]).to_vec())?,
                (_, false) => {}
                (79, _) => remove_bot(v, w, i)?,
                (81, _) => order_bot(v, w, i, a)?,
                _ => {
                    info::set_key_within(&mut w.userinfo[i], text(a[2]), text(a[3]), 512);
                    w.changed[i] = true
                }
            }
        }
        82 => {
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            let date = date(text(a[3]), seconds.saturating_add(a[4] as i64));
            store(a[1], a[2], &date);
            return Ok(date.len() as isize);
        }
        87 => {
            let [forward, right, up] = qwcore::world::pmove::server_vectors(vector(a[1])?);
            v.set_v(w.g.v_forward, forward)?;
            v.set_v(w.g.v_right, right)?;
            v.set_v(w.g.v_up, up)?
        }
        // ponytail: the weapons in the hands of others are not told to the clients yet.
        89 => {
            if !w.loading || w.vwep.len() == 64 {
                return Err(error("invalid weapon precache"));
            }
            w.vwep.push(text(a[1]).to_vec());
            return Ok(w.vwep.len() as isize - 1);
        }
        90 => {
            if w.paused != (a[1] as i32 != 0) {
                w.paused = !w.paused;
                w.paused_for = 0.;
                let now = u8::from(w.paused);
                w.set(b"sv_paused", now.to_string().as_bytes());
                w.reliable.add(&[24, now])
            }
        }
        92 => {
            let me = v.i(w.g.this)?;
            let done = monsters::to_goal(v, w, real(1));
            v.set_i(w.g.this, me)?;
            done?
        }
        93 => {
            let (viewer, first, count) = (v.entity(a[1])?, int(2).max(0), int(3).max(0));
            let eye = area::add(v.ev(viewer, w.f.origin)?, v.ev(viewer, w.f.view_ofs)?);
            if let Some(sight) = &mut w.sight {
                sight.look(eye)
            }
            for k in 0..count {
                let e = first.saturating_add(k);
                let there = v.alive(e) && (!(1..=CLIENTS).contains(&e) || w.active[e as usize - 1]);
                let seen = there && snapshot::seen(v, w, e)?;
                // SAFETY: the module has `count` bytes there.
                unsafe { *(a[4] as *mut u8).add(k as usize) = u8::from(seen) }
            }
        }
        n => return Err(VmError(format!("the game makes an unknown call, {n}"))),
    }
    Ok(0)
}
fn length(n: isize) -> Result<usize> {
    usize::try_from(n).map_err(|_| error("the game gives a bad length"))
}
fn vector(p: isize) -> Result<Vec3> {
    if p == 0 {
        return Err(error("the game gives no vector"));
    }
    // SAFETY: the address of three numbers of the module.
    Ok(unsafe { (p as *const Vec3).read_unaligned() })
}

/// What `infokey` answers: the server (0) or a player.
fn key_of(w: &World, e: i32, key: &[u8]) -> Vec<u8> {
    let yes = |b: bool| if b { b"yes".to_vec() } else { b"no".to_vec() };
    if e == 0 {
        return match key {
            [b'\\', known @ ..] => yes(matches!(
                known,
                b"ip"
                    | b"realip"
                    | b"date_str"
                    | b"*userid"
                    | b"*state"
                    | b"netname"
                    | b"mapname"
                    | b"modelname"
                    | b"version"
                    | b"servername"
            )),
            b"date_str" => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                date(
                    b"%a %b %d, %H:%M:%S %Y",
                    now.map_or(0, |d| d.as_secs() as i64),
                )
            }
            b"mapname" => w.map.as_bytes().to_vec(),
            b"modelname" => w.models[1].clone(),
            b"version" => concat!("QWNext ", env!("CARGO_PKG_VERSION")).into(),
            b"servername" => b"QWNext".to_vec(),
            b"*version" => concat!("QWNext ", env!("CARGO_PKG_VERSION")).into(),
            _ => info::pairs(&w.serverinfo)
                .remove(key)
                .or_else(|| w.localinfo.get(key).cloned())
                .unwrap_or_default(),
        };
    }
    let Ok(i) = slot(e) else {
        return vec![];
    };
    let of = |key: &[u8]| info::pairs(&w.userinfo[i]).remove(key).unwrap_or_default();
    match key {
        b"ip" | b"realip" => b"127.0.0.1".to_vec(), // who connects from where is not for the rules
        b"download" => b"-1".to_vec(),
        b"ping" | b"*ping_current" | b"*VIP" | b"csqcactive" | b"*csqcactive" => b"0".to_vec(),
        b"*userid" => e.to_string().into_bytes(),
        b"netname" => of(b"name"),
        b"*state" if w.active[i] => b"spawned".to_vec(),
        b"*state" if !w.userinfo[i].is_empty() => b"connected".to_vec(),
        b"*state" => b"free".to_vec(),
        _ => of(key),
    }
}
/// The rules change the info of a person, who hears of it as if it were theirs to change.
fn set_info(v: &mut Module, w: &mut World, i: usize, key: Vec<u8>, value: Vec<u8>) -> Result<()> {
    if w.userinfo[i].is_empty() {
        return Ok(());
    }
    let (me, e) = (v.i(w.g.this)?, i as i32 + 1);
    let words = vec![b"setinfo".to_vec(), key.clone(), value.clone()];
    w.args = console::Args {
        rest: [&key[..], b" ", &value].concat(),
        words,
    };
    let mut done = physics::ask(v, w, e, Call::Info(false));
    if matches!(done, Ok(false)) && info::set_key_within(&mut w.userinfo[i], &key, &value, 512) {
        w.changed[i] = true;
        done = physics::ask(v, w, e, Call::Info(true))
    }
    v.set_i(w.g.this, me)?;
    done.map(|_| ())
}

fn add_bot(
    v: &mut Module,
    w: &mut World,
    name: Vec<u8>,
    bottom: i32,
    top: i32,
    skin: Vec<u8>,
) -> Result<i32> {
    let playing = w.active.iter().filter(|a| **a).count();
    let free = (0..32).find(|&i| !w.active[i] && w.userinfo[i].is_empty());
    let Some(i) = free.filter(|_| (playing as f32) < w.cvars.get(b"maxclients")) else {
        return Ok(0);
    };
    let e = i as i32 + 1;
    let mut about = vec![];
    for (key, value) in [
        (&b"name"[..], &name[..]),
        (b"topcolor", top.to_string().as_bytes()),
        (b"bottomcolor", bottom.to_string().as_bytes()),
        (b"skin", &skin),
        (b"*bot", b"1"),
    ] {
        info::set_key_within(&mut about, key, value, 512);
    }
    w.userinfo[i] = about;
    w.changed[i] = true;
    w.active[i] = true;
    w.told[i] = Default::default();
    w.players[i] = Default::default();
    w.bots[i] = Some(Usercmd::default());
    v.revive(w, e)?;
    w.edict(e).ran = 0.;
    v.set_ef(e, w.f.colormap, e as f32)?;
    v.set_ef(e, w.f.gravity, 1.)?;
    v.set_ef(e, w.f.maxspeed, w.movevars[2])?;
    v.set_ei(e, v.field(b"isbot"), 1)?;
    let me = v.i(w.g.this)?;
    physics::about(v, w, e, Call::Connect)?;
    physics::about(v, w, e, Call::PutIn)?;
    v.set_i(w.g.this, me)?;
    Ok(e)
}
fn remove_bot(v: &mut Module, w: &mut World, i: usize) -> Result<()> {
    let (me, e) = (v.i(w.g.this)?, i as i32 + 1);
    v.set_one(w.g.this, e)?;
    let done = v.run(w, Call::Disconnect);
    v.set_i(w.g.this, me)?;
    v.set_ef(e, w.f.frags, 0.)?;
    w.active[i] = false;
    w.bots[i] = None;
    w.userinfo[i].clear();
    w.changed[i] = true;
    done.map(|_| ())
}
/// What a computer player does next.
fn order_bot(v: &mut Module, w: &mut World, i: usize, a: &[isize; 16]) -> Result<()> {
    let short = |k: usize| (a[k] as i32).clamp(-32768, 32767) as i16;
    let e = i as i32 + 1;
    let mut angles: Vec3 = std::array::from_fn(|k| f32::from_bits(a[3 + k] as u32));
    if v.ef(e, w.f.fixangle)? != 0. {
        angles = v.ev(e, w.f.angles)?;
        angles[0] *= -3.;
        v.set_ef(e, w.f.fixangle, 0.)?
    }
    if angles.iter().any(|x| !x.is_finite()) {
        return Err(error("the game turns a player to nowhere"));
    }
    w.bots[i] = Some(Usercmd {
        msec: (a[2] as i32).clamp(0, 255),
        angles,
        forward: short(6),
        side: short(7),
        up: short(8),
        buttons: a[9] as u8,
        impulse: a[10] as u8,
    });
    Ok(())
}

/// The names in a folder that end as asked, one after the other, and how many. Flag 2 asks for the folder before each, 4 for
/// the ending to stay.
fn files(w: &World, folder: &[u8], ending: &[u8], out: isize, room: isize, flags: i32) -> isize {
    let (folder, ending) = (
        String::from_utf8_lossy(folder),
        String::from_utf8_lossy(ending),
    );
    let folder = folder.trim_end_matches('/');
    // ponytail: the game gives a pattern, always an ending such as `\.bsp$`. Any other finds nothing.
    let ending = ending.replace('\\', "").to_ascii_lowercase();
    let ending = ending.trim_end_matches('$');
    let (mut count, mut used) = (0, 0);
    let names = w.files.as_ref().map(|f| f.folders(folder, true));
    for name in names.unwrap_or_default() {
        let Some(stem) = name.strip_suffix(ending) else {
            continue;
        };
        let name = if flags & 4 != 0 { &name } else { stem };
        let name = if flags & 2 != 0 {
            format!("{folder}/{name}")
        } else {
            name.into()
        };
        let size = name.len() as isize + 1;
        if out == 0 || used + size > room as i32 as isize {
            break;
        }
        store(out + used, size, name.as_bytes());
        used += size;
        count += 1
    }
    count
}

/// `strftime` with what the games ask for, in universal time.
fn date(format: &[u8], seconds: i64) -> Vec<u8> {
    let (days, second) = (seconds.div_euclid(86400), seconds.rem_euclid(86400));
    // Civil from days, by Howard Hinnant: years start in March.
    let z = days + 719468;
    let day = z.rem_euclid(146097);
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let left = day - (365 * year + year / 4 - year / 100);
    let m = (5 * left + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = year + z.div_euclid(146097) * 400 + i64::from(month <= 2);
    let name = |names: &str, i: i64| {
        names
            .split(' ')
            .nth(i as usize)
            .unwrap_or_default()
            .to_owned()
    };
    let mut out = vec![];
    let mut rest = format.iter();
    while let Some(&c) = rest.next() {
        if c != b'%' {
            out.push(c);
            continue;
        }
        let piece = match rest.next() {
            Some(b'Y') => year.to_string(),
            Some(b'y') => format!("{:02}", year.rem_euclid(100)),
            Some(b'm') => format!("{month:02}"),
            Some(b'd') => format!("{:02}", left - (153 * m + 2) / 5 + 1),
            Some(b'H') => format!("{:02}", second / 3600),
            Some(b'M') => format!("{:02}", second / 60 % 60),
            Some(b'S') => format!("{:02}", second % 60),
            Some(b'a') => name("Thu Fri Sat Sun Mon Tue Wed", days.rem_euclid(7)),
            Some(b'b') => name("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec", month - 1),
            Some(b'Z') => "UTC".into(),
            Some(&c) => char::from(c).into(),
            None => break,
        };
        out.extend(piece.as_bytes())
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_and_dates() {
        let (fields, words) = layout(ENTITY, 0);
        assert_eq!((fields[&b"origin"[..]], words), (11, 102));
        let (globals, _) = layout(GLOBAL, 28);
        assert_eq!(globals[&b"parm1"[..]], 41);
        assert_eq!(
            date(b"%Y-%m-%d %H:%M:%S %a %b %Z%%", 0),
            b"1970-01-01 00:00:00 Thu Jan UTC%"
        );
        assert_eq!(date(b"%Y%m%d %H%M %a", 1_709_210_096), b"20240229 1234 Thu");
        assert_eq!(date(b"%y%m%d", -1), b"691231");
    }
}
