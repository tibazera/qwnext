//! Caller-clocked, classic QuakeWorld server.
use qwcore::{
    csqc::{Context, RETURN, Vm, VmError, arg},
    proto::{Reader, Writer, entities::Entity, info},
    world::{
        bsp::Sight,
        collision::{Collision, Vec3},
    },
};

type Result<T> = std::result::Result<T, VmError>;
type Code = Vm<World>;
const CLIENTS: i32 = 32;
fn error(s: &str) -> VmError {
    VmError(s.into())
}

pub struct Server<G = Code> {
    pub vm: G,
    pub world: World,
}
mod net;
pub use net::Host;
mod area;
mod builtins;
mod console;
pub use console::{Cvars, Mail};
mod game;
pub use game::{Call, Game};
mod monsters;
mod native;
pub use native::{Kept, Module, Setup};
mod offsets;
mod physics;
mod snapshot;
#[derive(Debug)]
pub enum Event {
    Frag(i32, i32),
    Command(Vec<u8>),
    Print(Vec<u8>),
}
fn slot(e: i32) -> Result<usize> {
    if !(1..=CLIENTS).contains(&e) {
        return Err(error("invalid client"));
    }
    Ok((e - 1) as usize)
}
pub struct World {
    pub safe_strafe: i32,
    pub movevars: [f32; 10],
    told: [snapshot::Told; 32],
    players: [qwcore::world::pmove::PmoveState; 32],
    strafe: [qwcore::client::prediction::SafeStrafe; 32],
    active: [bool; 32],
    links: [[Vec<i32>; 2]; 31],
    edicts: Vec<Edict>,
    f: offsets::Fields,
    g: offsets::Globals,
    n: offsets::Functions,
    /// The player the monsters look for now, since when, and its eyes then.
    check: (i32, f64, Vec3),
    unreliable: [Vec<u8>; 32],
    /// When the last frame ran: 0 before the map has settled.
    old_time: f64,
    /// How long what runs now lasts.
    frametime: f64,
    reliable: Mail,
    direct: [Mail; 32],
    multicast: Vec<u8>,
    parms: [[f32; 16]; 32],
    pub events: Vec<Event>,
    pub next_map: Option<Vec<u8>>,
    pub cvars: Cvars,
    /// Notes of the rules to themselves, by key.
    pub localinfo: std::collections::BTreeMap<Vec<u8>, Vec<u8>>,
    /// What `exec` and the rules may read.
    pub files: Option<std::sync::Arc<qwcore::fs::Vfs>>,
    commands: Vec<u8>,
    args: console::Args,
    output: Option<Vec<u8>>,
    /// Whose name and colours the others are still to hear of.
    changed: [bool; 32],
    frags: [i32; 32],
    /// What the client was told of its gravity and top speed.
    limits: [[f32; 2]; 32],
    /// Sent away by the rules.
    dropped: [bool; 32],
    /// Models of the weapons in the hands of others.
    vwep: Vec<Vec<u8>>,
    paused: bool,
    paused_for: f64,
    /// The next command of each computer player.
    bots: [Option<qwcore::proto::protocol::Usercmd>; 32],
    /// When the computer players last ran, and what was left over then.
    bot_time: (f64, f64),
    pub time: f64,
    pub map: String,
    pub checksums: qwcore::fs::MapChecksums,
    pub collision: Collision,
    pub sight: Option<Sight>,
    pub models: Vec<Vec<u8>>,
    pub sounds: Vec<Vec<u8>>,
    pub styles: [Vec<u8>; 64],
    pub serverinfo: Vec<u8>,
    pub userinfo: [Vec<u8>; 32],
    pub baselines: Vec<Entity>,
    pub signon: Vec<Vec<u8>>,
    loading: bool,
}

/// What the server knows of an entity beside its fields.
#[derive(Clone, Default)]
struct Edict {
    freed: f64,
    ran: f64, // the time of the frame it ran in, once each
    at: Option<(usize, usize)>,
}

impl World {
    fn edict(&mut self, e: i32) -> &mut Edict {
        let e = e.max(0) as usize;
        if self.edicts.len() <= e {
            self.edicts.resize(e + 1, Edict::default())
        }
        &mut self.edicts[e]
    }
    fn flush_signon(&mut self) -> Result<()> {
        if self.signon.last().is_some_and(|v| v.len() >= 1450 - 512) {
            if self.signon.len() >= 15 {
                return Err(error("signon overflow"));
            }
            self.signon.push(Vec::new());
        }
        Ok(())
    }
    fn signon_write(&mut self, b: &[u8]) -> Result<()> {
        if !self.loading || b.len() > 1450 {
            return Err(error("invalid signon write"));
        }
        if self.signon.last().is_none_or(|v| v.len() + b.len() > 1450) {
            return Err(error("signon message overflow"));
        }
        self.signon
            .last_mut()
            .ok_or_else(|| error("missing signon"))?
            .extend(b);
        Ok(())
    }
}
fn precache(vm: &mut Code, ctx: &mut Context<World>, n: i32) -> Result<()> {
    precache_name(ctx.host, matches!(n, 19 | 76), vm.s(arg(0))?)?;
    vm.set_i(RETURN, vm.i(arg(0))?)
}
fn precache_name(w: &mut World, sound: bool, name: &[u8]) -> Result<()> {
    if !w.loading || name.is_empty() || name.len() >= 64 {
        let name = String::from_utf8_lossy(name);
        return Err(VmError(format!("invalid precache: {name}")));
    }
    let list = if sound { &mut w.sounds } else { &mut w.models };
    if !list.iter().any(|x| x == name) {
        if list.len() >= 256 {
            return Err(error("classic precache overflow"));
        }
        list.push(name.to_vec())
    }
    Ok(())
}
fn coord(x: f32) -> i16 {
    (x * 8.).round() as i32 as i16
}
fn angle(x: f32) -> u8 {
    (f64::from(x) * 256. / 360.).round() as i32 as u8
}
fn baseline(s: &Entity) -> Vec<u8> {
    let mut b = Writer::default();
    b.u8(22);
    b.s16(s.number as i16);
    b.bytes
        .extend([s.model as u8, s.frame as u8, s.colormap, s.skin as u8]);
    for i in 0..3 {
        b.s16(coord(s.origin[i]));
        b.u8(angle(s.angles[i]))
    }
    b.bytes
}
fn entity(v: &impl Game, w: &World, e: i32) -> Result<Entity> {
    let f = &w.f;
    Ok(Entity {
        number: e as usize,
        model: v.ef(e, f.modelindex)? as i32,
        origin: v.ev(e, f.origin)?,
        angles: v.ev(e, f.angles)?,
        frame: v.ef(e, f.frame)? as u16,
        skin: v.ef(e, f.skin)? as i16,
        effects: v.ef(e, f.effects)? as u32,
        colormap: v.ef(e, f.colormap)? as u8,
        ..Entity::default()
    })
}
fn token<'a>(s: &mut &'a str) -> Result<&'a str> {
    loop {
        *s = s.trim_start();
        if s.starts_with("//") {
            *s = s.split_once('\n').map_or("", |p| p.1);
            continue;
        }
        break;
    }
    if let Some(rest) = s.strip_prefix('"') {
        let (word, tail) = rest
            .split_once('"')
            .ok_or_else(|| error("unterminated entity string"))?;
        *s = tail;
        return Ok(word);
    }
    let n = if s.starts_with(['{', '}']) {
        1
    } else {
        s.find(|c: char| c.is_whitespace() || matches!(c, '{' | '}'))
            .unwrap_or(s.len())
    };
    let (word, tail) = s.split_at(n);
    *s = tail;
    Ok(word)
}
fn parse_entity(v: &mut Code, e: i32, s: &mut &str) -> Result<()> {
    loop {
        let key = token(s)?.trim_end();
        if key == "}" {
            return Ok(());
        }
        if key.starts_with('_') {
            token(s)?;
            continue;
        }
        if key.is_empty() {
            return Err(error("missing entity key"));
        }
        let value = token(s)?;
        let (key, value) = match key {
            "angle" => ("angles", format!("0 {value} 0")),
            "light" => ("light_lev", value.to_owned()),
            _ => (key, value.replace("\\n", "\n")),
        };
        let f = v.field(key.as_bytes());
        match v.field_type(key.as_bytes()) {
            Some(b's') => {
                let h = v.new_string(value.into_bytes())?;
                v.set_ei(e, f, h)?
            }
            Some(b'f') => v.set_ef(e, f, value.parse().unwrap_or_default())?,
            Some(b'v') => {
                let mut xs = value.split_whitespace();
                v.set_ev(
                    e,
                    f,
                    std::array::from_fn(|_| {
                        xs.next().and_then(|x| x.parse().ok()).unwrap_or_default()
                    }),
                )?
            }
            Some(b'e') => v.set_ei(e, f, value.parse().map_err(|_| error("bad entity"))?)?,
            Some(b'n') => v.set_ei(e, f, v.function(value.as_bytes()))?,
            Some(b'd') => v.set_ei(e, f, v.field(value.as_bytes()))?,
            _ => {}
        }
    }
}
impl World {
    /// The map before the rules put anything in it, and the text that says what.
    fn open(map: &str, bsp: &[u8]) -> Result<(Self, String)> {
        if map.is_empty()
            || map.len() > 54
            || !map
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        {
            return Err(error("invalid map name"));
        }
        let collision = Collision::load(bsp).map_err(|_| error("bad BSP"))?;
        let mut r = Reader::new(bsp);
        let lump = (|| {
            r.s32().ok()?;
            let off = r.s32().ok()? as usize;
            let len = r.s32().ok()? as usize;
            bsp.get(off..)?.get(..len)
        })();
        let lump = lump
            .filter(|l| l.len() <= 4 << 20)
            .ok_or_else(|| error("bad entities"))?;
        let text = String::from_utf8_lossy(lump);
        let text = text.split('\0').next().unwrap_or_default().to_owned();
        let mut models = vec![vec![], format!("maps/{map}.bsp").into_bytes()];
        if collision.models() > 255 {
            return Err(error("too many models"));
        }
        for i in 1..collision.models() {
            models.push(format!("*{i}").into_bytes())
        }
        let mut serverinfo = br"\hostname\QWNext\maxclients\32\deathmatch\1".to_vec();
        info::set_key(&mut serverinfo, b"map", map.as_bytes());
        let mut w = Self {
            active: [false; 32],
            safe_strafe: 0,
            movevars: [800., 100., 320., 500., 10., 10., 10., 4., 4., 1.],
            told: Default::default(),
            players: Default::default(),
            strafe: Default::default(),
            links: Default::default(),
            unreliable: Default::default(),
            edicts: vec![],
            f: Default::default(),
            g: Default::default(),
            n: Default::default(),
            check: (0, 0., [0.; 3]),
            old_time: 0.,
            frametime: 0.1,
            reliable: Default::default(),
            direct: Default::default(),
            multicast: vec![],
            parms: [[0.; 16]; 32],
            events: vec![],
            next_map: None,
            cvars: Default::default(),
            localinfo: Default::default(),
            files: None,
            commands: vec![],
            args: Default::default(),
            output: None,
            changed: [false; 32],
            frags: [0; 32],
            limits: [[1., 320.]; 32],
            dropped: [false; 32],
            vwep: vec![],
            paused: false,
            paused_for: 0.,
            bots: [None; 32],
            bot_time: (0., 0.),
            map: map.into(),
            checksums: qwcore::fs::map_checksums(bsp).ok_or_else(|| error("bad BSP lump"))?,
            time: 1.,
            collision,
            sight: Sight::load_map(bsp),
            models,
            sounds: vec![vec![]],
            styles: std::array::from_fn(|_| vec![]),
            userinfo: Default::default(),
            serverinfo,
            signon: vec![vec![]],
            baselines: vec![],
            loading: true,
        };
        w.first_cvars();
        Ok((w, text))
    }
    fn look_up(&mut self, v: &impl Game) -> Result<()> {
        self.f = offsets::Fields::new(v);
        self.g = offsets::Globals::new(v);
        self.n = offsets::Functions::new(v);
        if self.g.this < 0 || self.g.other < 0 || self.g.time < 0 || self.g.frametime < 0 {
            return Err(error("missing server globals"));
        }
        Ok(())
    }
}
impl Server<Code> {
    pub fn spawn(map: &str, bsp: &[u8], progs: &[u8]) -> Result<Self> {
        let (mut w, text) = World::open(map, bsp)?;
        let mut s = text.as_str();
        let mut v = Code::new(progs)?;
        if v.field(b"classname") < 0 || v.field(b"origin") < 0 || v.field(b"movetype") < 0 {
            return Err(error("missing server fields"));
        }
        if v.function(b"PutClientInServer") == 0 {
            return Err(error("missing PutClientInServer"));
        }
        v.add_pure_builtins();
        builtins::install(&mut v)?;
        for n in [19, 20, 75, 76] {
            v.builtin(n, precache)?
        }
        w.look_up(&v)?;
        for _ in 0..CLIENTS {
            v.append()?;
        }
        v.world_writable = true;
        v.set_s(v.global(b"mapname"), map.as_bytes().to_vec())?;
        v.set_f(v.global(b"time"), 1.)?;
        let model = v.new_string(w.models[1].clone())?;
        v.set_ei(0, v.field(b"model"), model)?;
        for (key, x) in [("modelindex", 1.), ("solid", 4.), ("movetype", 7.)] {
            v.set_ef(0, v.field(key.as_bytes()), x)?
        }
        physics::call(&mut v, &mut w, 0, 0, Call::Frame(false))?;
        let mut first = true;
        loop {
            match token(&mut s)? {
                "{" => {}
                "" if !first => break,
                _ => return Err(error("expected entity")),
            }
            let e = if first {
                0
            } else {
                area::spawn(&mut v, &mut w)?
            };
            first = false;
            parse_entity(&mut v, e, &mut s)?;
            let class = v.string(v.ei(e, v.field(b"classname"))?)?;
            if e == 0 && class != b"worldspawn" {
                return Err(error("missing worldspawn"));
            }
            let f = v.function(class);
            if e != 0 && (f == 0 || v.ef(e, v.field(b"spawnflags"))? as i32 & 2048 != 0) {
                area::free(&mut v, &mut w, e)?;
                continue;
            }
            v.set_i(w.g.this, e)?;
            v.call(&mut Context::new(&mut w), f, 0)?;
            w.flush_signon()?;
        }
        v.world_writable = false;
        Self::settle(v, w)
    }
}
impl<G: Game> Server<G> {
    /// Two frames for everything to come to rest, and what the players will compare with.
    fn settle(v: G, mut w: World) -> Result<Self> {
        w.loading = false;
        let mut server = Self { vm: v, world: w };
        for _ in 0..2 {
            server.physics(0.1)?;
            server.world.time += 0.1;
        }
        server.world.old_time = server.world.time;
        let Self { vm: v, world: w } = &mut server;
        w.baselines
            .resize(v.edict_count() as usize, Entity::default());
        w.loading = true;
        for e in 0..v.edict_count() {
            if !v.alive(e) {
                continue;
            }
            let mut state = entity(v, w, e)?;
            state.effects = 0;
            state.colormap = 0;
            if (1..=CLIENTS).contains(&e) {
                state.colormap = e as u8;
                state.model = w
                    .models
                    .iter()
                    .position(|x| x == b"progs/player.mdl")
                    .unwrap_or_default() as i32
            } else if state.model == 0 {
                continue;
            }
            w.flush_signon()?;
            w.signon_write(&baseline(&state))?;
            w.baselines[e as usize] = state;
        }
        w.loading = false;
        Ok(server)
    }
    /// A player joins: a fresh body, and the game puts it somewhere.
    pub fn enter(&mut self, e: i32, name: &[u8]) -> Result<()> {
        let i = slot(e)?;
        let Self { vm: v, world: w } = self;
        w.active[i] = true;
        w.dropped[i] = false;
        w.told[i] = Default::default();
        v.revive(w, e)?;
        w.edict(e).ran = 0.;
        v.set_text(e, w.f.netname, name)?;
        v.set_ef(e, w.f.colormap, e as f32)?;
        v.set_ef(e, w.f.gravity, 1.)?;
        v.set_ef(e, w.f.maxspeed, w.movevars[2].trunc())?;
        physics::about(v, w, e, Call::NewParms)?;
        if w.g.parm1 >= 0 {
            for (j, parm) in w.parms[i].iter_mut().enumerate() {
                *parm = v.f(w.g.parm1 + j as i32)?
            }
        }
        physics::about(v, w, e, Call::Connect)?;
        physics::about(v, w, e, Call::PutIn)
    }
    /// What is to go to a player with the next packet and may be lost: sounds, sparks. It is the caller's then.
    pub fn take_datagram(&mut self, e: i32) -> Vec<u8> {
        slot(e).map_or_else(
            |_| vec![],
            |i| std::mem::take(&mut self.world.unreliable[i]),
        )
    }
    /// The same for what must arrive.
    pub fn take_reliable(&mut self, e: i32) -> Mail {
        slot(e).map_or_else(
            |_| Mail::default(),
            |i| std::mem::take(&mut self.world.direct[i]),
        )
    }
    pub fn frame(&mut self, dt: f64) -> Result<()> {
        if !dt.is_finite() || dt < 0. {
            return Err(error("invalid frame time"));
        }
        if !(self.world.time + dt).is_finite() {
            return Err(error("clock overflow"));
        }
        console::run(&mut self.vm, &mut self.world)?;
        if self.world.paused {
            // The clock of the game stands still; the rules hear how long.
            self.world.paused_for += dt;
            let ms = (self.world.paused_for * 1000.) as i32;
            return physics::about(&mut self.vm, &mut self.world, 0, Call::Paused(ms));
        }
        let w = &mut self.world;
        w.time += dt;
        // sv_mintic and sv_maxtic are single numbers, and compared as such.
        let dt = w.time - w.old_time;
        if dt >= f64::from(0.013f32) {
            w.old_time = w.time;
            self.physics(dt.min(f64::from(0.1f32)))?
        }
        if G::BOTS { self.run_bots() } else { Ok(()) }
    }
    fn physics(&mut self, dt: f64) -> Result<()> {
        self.world.frametime = dt;
        physics::run(&mut self.vm, &mut self.world)
    }
}
