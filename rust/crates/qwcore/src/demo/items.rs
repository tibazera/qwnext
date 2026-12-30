//! What KTX writes in a recording about its items (`//ktx took`, `timer`, `drop`, `bp`, `expire`): when each comes back.

use crate::proto::consts::MAX_CLIENTS;
use crate::proto::svc::Parser;
use crate::scan::Scan;

#[derive(Debug, PartialEq, Eq)]
pub struct ItemKind {
    /// As in `hud_itemsclock_filter`.
    pub key: &'static str,
    /// `IT_...`
    pub bit: i32,
    /// Empty: only known from a backpack.
    model: &'static str,
    skin: i32,
    /// Comes back in deathmatch 1 only.
    dm1: bool,
}

const fn kind(key: &'static str, bit: i32, model: &'static str, skin: i32, dm1: bool) -> ItemKind {
    ItemKind {
        key,
        bit,
        model,
        skin,
        dm1,
    }
}

pub const ITEM_KINDS: [ItemKind; 13] = [
    kind("ssg", 2, "", 0, false),
    kind("ng", 4, "", 0, false),
    kind("sng", 8, "", 0, false),
    kind("gl", 16, "", 0, false),
    kind("rl", 32, "progs/g_rock2.mdl", 0, true),
    kind("lg", 64, "progs/g_light.mdl", 0, true),
    kind("ring", 1 << 19, "progs/invisibl.mdl", 0, false),
    kind("quad", 1 << 22, "progs/quaddama.mdl", 0, false),
    kind("pent", 1 << 20, "progs/invulner.mdl", 0, false),
    kind("ga", 1 << 13, "progs/armor.mdl", 0, false),
    kind("ya", 1 << 14, "progs/armor.mdl", 1, false),
    kind("ra", 1 << 15, "progs/armor.mdl", 2, false),
    kind("mh", 1 << 16, "maps/b_bh100.bsp", 0, false),
];

/// How long a backpack lies there.
const PACK_LIFE: f64 = 120.0;
/// No map has as many: a stream may send any number.
const MAX_ENTRIES: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// In [`ITEM_KINDS`].
    pub kind: usize,
    pub entity: usize,
    /// When the item is there again, or the backpack goes, by the clock of the recording.
    pub due: f64,
    /// The player that dropped it; `None`: it is no backpack.
    pub from: Option<usize>,
    pub at: [f32; 3],
}

#[derive(Default)]
pub struct ItemClock {
    entries: Vec<Entry>,
}

/// The slot of a player as KTX counts them, from 1.
fn slot(number: i32) -> Option<usize> {
    let slot = usize::try_from(number).ok()?.checked_sub(1)?;
    (slot < MAX_CLIENTS).then_some(slot)
}

/// What lies there at the start of the map.
fn kind_of(p: &Parser, entity: usize) -> Option<(usize, [f32; 3])> {
    let usual = p.baselines.get(entity).filter(|b| b.modelindex != 0);
    let usual = usual.map(|b| (b.modelindex, b.skinnum, b.origin));
    let (model, skin, at) = usual.or_else(|| {
        let b = p.rd_baselines.get(entity)?;
        Some((b.modelindex, b.skinnum, b.origin))
    })?;
    let model = usize::try_from(model).ok().filter(|&m| m > 0)?;
    let model = p.models.get(model)?;
    let dm1 = p.serverinfo.get(b"deathmatch".as_slice());
    let dm1 = dm1.is_some_and(|v| v == b"1");
    let found = ITEM_KINDS.iter().position(|k| {
        !k.model.is_empty() && k.model.as_bytes() == model && k.skin == skin && (dm1 || !k.dm1)
    });
    Some((found?, at))
}

impl ItemClock {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// A line that begins with `//ktx `; one of something else changes nothing.
    pub fn read(&mut self, line: &[u8], p: &Parser, now: f64) {
        let mut scan = Scan(line);
        let Some(()) = scan.literal(b"//ktx") else {
            return;
        };
        let word = scan.word(16).unwrap_or_default();
        if word == b"matchstart" {
            return self.clear();
        }
        let mut numbers = [None; 3];
        for number in &mut numbers {
            *number = scan.int();
            if number.is_none() {
                break;
            }
        }
        let [entity, a, b] = numbers;
        let Some(entity) = entity.and_then(|e| usize::try_from(e).ok()) else {
            return;
        };
        if entity == 0 {
            return;
        }
        match (word, a, b) {
            (b"expire", ..) | (b"bp", Some(_), _) => {
                self.entries
                    .retain(|e| e.entity != entity || e.from.is_none());
            }
            (b"drop", Some(weapon), Some(player)) => {
                self.forget(entity);
                let kind = ITEM_KINDS.iter().position(|k| k.bit == weapon);
                if let (Some(kind), Some(from)) = (kind, slot(player)) {
                    self.add(Entry {
                        kind,
                        entity,
                        due: now + PACK_LIFE,
                        from: Some(from),
                        at: p.player_states[from].origin,
                    });
                }
            }
            (b"took", Some(seconds), Some(_)) | (b"timer", Some(seconds), _) => {
                let Some((kind, at)) = kind_of(p, entity) else {
                    return;
                };
                self.forget(entity);
                // 0: a mega health, which counts from when it wears off ("timer")
                if seconds > 0 {
                    self.add(Entry {
                        kind,
                        entity,
                        due: now + f64::from(seconds),
                        from: None,
                        at,
                    });
                }
            }
            _ => {}
        }
    }

    fn forget(&mut self, entity: usize) {
        self.entries.retain(|e| e.entity != entity);
    }

    fn add(&mut self, entry: Entry) {
        if self.entries.len() == MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }

    /// What comes in the next `within` seconds, the soonest first, and every backpack. One that came back stays a second.
    pub fn due(&self, now: f64, within: f64) -> Vec<Entry> {
        let near = |e: &&Entry| e.due > now - 1.0 && (e.from.is_some() || e.due - now < within);
        let mut all: Vec<Entry> = self.entries.iter().filter(near).cloned().collect();
        all.sort_by(|a, b| a.due.total_cmp(&b.due));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> Parser {
        let mut p = Parser::new();
        p.models = ["", "maps/a.bsp", "progs/armor.mdl", "progs/g_rock2.mdl"]
            .map(|m| m.as_bytes().to_vec())
            .to_vec();
        for (entity, model, skin) in [(40, 2, 2), (41, 3, 0), (42, 99, 0), (43, -1, 0)] {
            let b = &mut p.baselines[entity];
            (b.modelindex, b.skinnum, b.origin) = (model, skin, [1.0, 2.0, 3.0]);
        }
        p.player_states[4].origin = [9.0; 3];
        p
    }

    fn seen(c: &ItemClock, now: f64) -> Vec<(&'static str, i64, Option<usize>)> {
        let due = c.due(now, 30.0).into_iter();
        due.map(|e| (ITEM_KINDS[e.kind].key, (e.due - now) as i64, e.from))
            .collect()
    }

    #[test]
    fn items_and_backpacks() {
        let mut p = world();
        let mut c = ItemClock::default();
        c.read(b"//ktx took 40 20 1\n", &p, 10.0);
        assert_eq!(seen(&c, 10.0), [("ra", 20, None)]);
        assert_eq!(c.due(10.0, 5.0), []);
        // weapons come back in deathmatch 1 only
        c.read(b"//ktx took 41 30 1\n", &p, 10.0);
        assert_eq!(c.due(10.0, 99.0).len(), 1);
        p.serverinfo.insert(b"deathmatch".to_vec(), b"1".to_vec());
        c.read(b"//ktx took 41 5 1\n", &p, 10.0);
        assert_eq!(seen(&c, 10.0), [("rl", 5, None), ("ra", 20, None)]);
        c.read(b"//ktx drop 90 64 5\n", &p, 12.0);
        let pack = c.due(12.0, 30.0).pop().unwrap();
        assert_eq!((pack.from, pack.at, pack.due), (Some(4), [9.0; 3], 132.0));
        // back since half a second, and then gone
        assert_eq!(seen(&c, 15.5)[0], ("rl", 0, None));
        assert_eq!(seen(&c, 16.5)[0].0, "ra");
        c.read(b"//ktx bp 90 1\n", &p, 17.0);
        assert_eq!(seen(&c, 17.0), [("ra", 13, None)]);
        c.read(b"//ktx expire 40\n", &p, 17.0); // no backpack
        assert_eq!(seen(&c, 17.0).len(), 1);
        c.read(b"//ktx matchstart\n", &p, 17.0);
        assert_eq!(seen(&c, 17.0), []);
    }

    #[test]
    fn hostile_lines_do_nothing() {
        let p = world();
        let mut c = ItemClock::default();
        for line in [
            "",
            "//ktx",
            "//ktx took",
            "//ktx took 40",
            "//ktx took -1 20 1",
            "//ktx took 0 20 1",
            "//ktx took 99999999999 20 1",
            "//ktx took 42 20 1",
            "//ktx took 43 20 1",
            "//ktx drop 90 32 0",
            "//ktx drop 90 32 33",
            "//ktx drop 90 3 1",
            "//ktx timer x",
        ] {
            c.read(line.as_bytes(), &p, 1.0);
        }
        assert_eq!(c.due(1.0, 1e9), []);
        for n in 1..1000 {
            c.read(format!("//ktx drop {n} 32 1").as_bytes(), &p, 1.0);
        }
        assert_eq!(c.due(1.0, 1.0).len(), MAX_ENTRIES);
    }
}
