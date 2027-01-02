use super::*;
use crate::client::download::{MAX_SIZE, Transfer};
use crate::proto::{
    Reader,
    checksum::block_checksum,
    effects::{self, Temporary},
    protocol::{Extensions, FTE_CSQC, MVD_EZCSQC},
    svc::{GameStream, ProtocolError},
};
use std::any::Any;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    checksum: u32,
    size: usize,
    remote: String,
}
impl Offer {
    pub fn read(p: &Parser) -> Option<Self> {
        let number = |key: &[u8]| {
            let s = std::str::from_utf8(p.serverinfo.get(key)?).ok()?;
            if !s.as_bytes().first()?.is_ascii_digit() {
                return None;
            }
            let (digits, base) =
                if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                    (hex, 16)
                } else if s.starts_with('0') {
                    (s, 8)
                } else {
                    (s, 10)
                };
            if digits.starts_with('+') {
                return None;
            }
            u32::from_str_radix(digits, base).ok()
        };
        let checksum = number(b"*csprogs")?;
        let size = number(b"*csprogssize")? as usize;
        if checksum == 0 || !(1..=MAX_SIZE).contains(&size) {
            return None;
        }
        let remote = p
            .serverinfo
            .get(b"*csprogsname".as_slice())
            .and_then(|v| std::str::from_utf8(v).ok())
            .filter(|s| {
                (5..64).contains(&s.len())
                    && !s.starts_with('.')
                    && !s.contains("..")
                    && s.ends_with(".dat")
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            })
            .unwrap_or("csprogs.dat")
            .to_owned();
        Some(Self {
            checksum,
            size,
            remote,
        })
    }
    pub fn remote(&self) -> &str {
        &self.remote
    }
    pub fn path(&self) -> String {
        format!("csprogsvers/{:x}_{}.dat", self.checksum, self.size)
    }
    pub fn matches(&self, b: &[u8]) -> bool {
        b.len() == self.size && block_checksum(b) == self.checksum
    }
}

#[derive(Default)]
pub struct Signon {
    pub transfer: Transfer,
    pending: Option<(Offer, f64)>,
    done: bool,
    pub error: Option<VmError>,
}
impl Signon {
    pub fn announce(offered: Extensions, csqc: bool, ez: bool, announced: &mut Extensions) {
        if offered.fte & FTE_CSQC == 0 {
            return;
        }
        if ez && offered.mvd1 & MVD_EZCSQC != 0 {
            announced.mvd1 |= MVD_EZCSQC;
            announced.fte |= FTE_CSQC
        } else if csqc {
            announced.fte |= FTE_CSQC
        }
    }
    pub fn unload(&mut self, p: &mut Parser) {
        p.game = None;
        self.transfer.cancel();
        self.pending = None;
        self.done = false;
        self.error = None;
    }
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    pub fn progress(&mut self, now: f64) {
        if let Some((_, when)) = &mut self.pending {
            *when = now
        }
    }
    pub fn timeout(&mut self, now: f64) -> Option<&'static str> {
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, when)| now - when > 20.)
        {
            self.transfer.cancel();
            self.pending = None;
            self.done = true;
            self.error = Some(VmError("csqc: download timeout".into()));
            Some("disablecsqc")
        } else {
            None
        }
    }
    /// Call after skins and again when the one transfer finishes or fails.
    pub fn resolve(&mut self, p: &mut Parser, files: Vfs, cvar: Cvar) -> Option<String> {
        if self.done {
            return None;
        }
        let ext = p.extensions();
        self.done = true;
        if p.mvd || ext.fte & FTE_CSQC == 0 {
            return None;
        }
        let ez = ext.mvd1 & MVD_EZCSQC != 0;
        let mut file = None;
        if !ez {
            let offer = Offer::read(p)?;
            let path = offer.path();
            file = [path.as_str(), offer.remote(), "csprogs.dat"]
                .into_iter()
                .find_map(|name| files.read(name, true, 0).filter(|b| offer.matches(b)));
            if let Some((old, _)) = self.pending.take() {
                if file.is_none()
                    && old == offer
                    && let Some((_, data)) = self.transfer.complete()
                    && offer.matches(data)
                {
                    file = Some(data.to_vec())
                }
                if file.is_none() {
                    self.error = Some(VmError("csqc: no matching module".into()));
                    return Some("disablecsqc".into());
                }
            } else if file.is_none() {
                self.done = false;
                self.pending = Some((offer.clone(), p.now));
                return Some(self.transfer.module(offer));
            }
        }
        let world = p
            .models
            .get(1)
            .and_then(|map| files.read(&String::from_utf8_lossy(map), true, 0))
            .and_then(|map| Collision::load(&map).ok());
        let host = Host::new(Box::default(), files, world, cvar);
        let game = if let Some(data) = file {
            let mut module = match CsqcHost::bind(&data, host) {
                Ok(m) => m,
                Err(e) => {
                    self.error = Some(e);
                    return Some("disablecsqc".into());
                }
            };
            std::mem::swap(p, &mut module.host.parser);
            let result = module.initialize();
            std::mem::swap(p, &mut module.host.parser);
            if let Err(e) = result {
                self.error = Some(e);
                return Some("disablecsqc".into());
            }
            Live::Module(Box::new(module))
        } else {
            Live::Ez(Box::new(EzPredictor::new(host)))
        };
        p.game = Some(Box::new(game));
        Some("enablecsqc".into())
    }
    /// Drain after packet, input and frame callbacks.
    pub fn response(&mut self, p: &mut Parser) -> Option<&'static str> {
        let command = Live::with(p, |live| match live {
            Live::Ez(e) => std::mem::take(&mut e.ready).then_some("ezcsqc_ready 2"),
            Live::Module(m) if m.error().is_some() => {
                self.error = m.error().map(|e| VmError(e.0.clone()));
                Some("disablecsqc")
            }
            _ => None,
        })??;
        if command == "disablecsqc" {
            p.game = None
        }
        Some(command)
    }
}
pub enum Live {
    Module(Box<CsqcHost>),
    Ez(Box<EzPredictor>),
}
impl Live {
    pub fn with<T>(p: &mut Parser, call: impl FnOnce(&mut Live) -> T) -> Option<T> {
        p.with_game(|game| (game as &mut dyn Any).downcast_mut::<Self>().map(call))?
    }
    pub fn host(&mut self) -> &mut Host {
        match self {
            Self::Module(m) => &mut m.host,
            Self::Ez(e) => &mut e.host,
        }
    }
    fn stream(&mut self) -> &mut dyn GameStream {
        match self {
            Self::Module(m) => m.as_mut(),
            Self::Ez(e) => e.as_mut(),
        }
    }
    pub fn packet(&mut self, ack: i32, now: f64) {
        match self {
            Self::Module(m) => m.packet(ack, now),
            Self::Ez(e) => e.packet(ack, now),
        }
    }
    pub fn command(&mut self, q: i32, c: &mut Usercmd, ms: i32, now: f64) {
        match self {
            Self::Module(m) => m.command(q, c, ms, now),
            Self::Ez(e) => e.command(q, *c, ms, now),
        }
    }
    pub fn resent(&mut self, q: i32, c: Usercmd) {
        if let Self::Module(m) = self {
            m.resent(q, c)
        }
    }
    pub fn frame(&mut self, f: Frame, motion: &Motion, moves: &PendingMoves) -> &View {
        match self {
            Self::Module(m) => m.frame(f, motion, moves),
            Self::Ez(e) => e.frame(f, motion, moves),
        }
    }
}
type Wire<T> = std::result::Result<T, ProtocolError>;
impl GameStream for Live {
    fn exchange(&mut self, p: &mut Parser) {
        std::mem::swap(p, &mut self.host().parser)
    }
    fn unload_on_map_change(&self) -> bool {
        true
    }
    fn set_float_coords(&mut self, wide: bool) {
        self.stream().set_float_coords(wide)
    }
    fn update_entity(&mut self, n: u16, r: &mut Reader<'_>) -> Wire<bool> {
        self.stream().update_entity(n, r)
    }
    fn remove_entity(&mut self, n: u16) {
        self.stream().remove_entity(n)
    }
    fn event(&mut self, r: &mut Reader<'_>) -> Wire<bool> {
        self.stream().event(r)
    }
    fn temporary(&mut self, r: &mut Reader<'_>) -> Wire<bool> {
        self.stream().temporary(r)
    }
    fn turned(&mut self, a: Vec3) -> bool {
        self.stream().turned(a)
    }
    fn own_beam(&mut self, b: &Temporary) -> bool {
        self.stream().own_beam(b)
    }
    fn exploded(&mut self, pos: Vec3) -> bool {
        self.stream().exploded(pos)
    }
    fn setup(&mut self, r: &mut Reader<'_>) -> Wire<()> {
        self.stream().setup(r)
    }
    fn heard(&mut self, s: &effects::Sound) -> bool {
        let Some(name) = self.host().parser.sounds.get(s.sound as usize) else {
            return false;
        };
        let sound = Sound {
            entity: s.entity,
            channel: i32::from(s.channel),
            name: name.clone(),
            volume: s.volume,
            attenuation: s.attenuation,
            pos: s.position,
        };
        match self {
            Self::Module(m) => m.heard(&sound),
            Self::Ez(e) => e.heard(&sound),
        }
    }
}
