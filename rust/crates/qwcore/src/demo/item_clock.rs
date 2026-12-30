//! KTX item timers and pickups, independent of HUD rendering.
use crate::proto::svc::Parser;
use std::collections::VecDeque;
#[derive(Debug, Clone, Copy)]
pub struct ItemKind {
    pub key: &'static str,
    pub name: &'static str,
    pub css: &'static str,
    pub bit: i32,
    pub model: Option<&'static str>,
    pub skin: i16,
    pub dm1: bool,
}
pub const KINDS: [ItemKind; 13] = [
    ItemKind {
        key: "ssg",
        name: "&cf0fssg&r",
        css: "#ff8cff",
        bit: 2,
        model: None,
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "ng",
        name: "&cf0fng&r",
        css: "#ff8cff",
        bit: 4,
        model: None,
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "sng",
        name: "&cf0fsng&r",
        css: "#ff8cff",
        bit: 8,
        model: None,
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "gl",
        name: "&cf0fgl&r",
        css: "#ff8cff",
        bit: 16,
        model: None,
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "rl",
        name: "&cf0frl&r",
        css: "#ff8cff",
        bit: 32,
        model: Some("progs/g_rock2.mdl"),
        skin: 0,
        dm1: true,
    },
    ItemKind {
        key: "lg",
        name: "&cf0flg&r",
        css: "#ff8cff",
        bit: 64,
        model: Some("progs/g_light.mdl"),
        skin: 0,
        dm1: true,
    },
    ItemKind {
        key: "ring",
        name: "&cff0ring&r",
        css: "#ffee44",
        bit: 524288,
        model: Some("progs/invisibl.mdl"),
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "quad",
        name: "&c00fquad&r",
        css: "#6c9cff",
        bit: 4194304,
        model: Some("progs/quaddama.mdl"),
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "pent",
        name: "&cf00pent&r",
        css: "#ff6a5c",
        bit: 1048576,
        model: Some("progs/invulner.mdl"),
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "ga",
        name: "&c0f0ga&r",
        css: "#6cf07c",
        bit: 8192,
        model: Some("progs/armor.mdl"),
        skin: 0,
        dm1: false,
    },
    ItemKind {
        key: "ya",
        name: "&cff0ya&r",
        css: "#ffee44",
        bit: 16384,
        model: Some("progs/armor.mdl"),
        skin: 1,
        dm1: false,
    },
    ItemKind {
        key: "ra",
        name: "&cf00ra&r",
        css: "#ff6a5c",
        bit: 32768,
        model: Some("progs/armor.mdl"),
        skin: 2,
        dm1: false,
    },
    ItemKind {
        key: "mh",
        name: "&c00fmh&r",
        css: "#6c9cff",
        bit: 65536,
        model: Some("maps/b_bh100.bsp"),
        skin: 0,
        dm1: false,
    },
];
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: usize,
    pub entity: i32,
    pub due: f64,
    pub pack: bool,
    pub from: Option<usize>,
    pub at: [f32; 3],
}
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    pub kind: usize,
    pub player: usize,
    pub pack: bool,
    pub when: f64,
    pub at: [f32; 3],
}
#[derive(Default)]
pub struct ItemClock {
    entries: Vec<Entry>,
    pub taken: VecDeque<Taken>,
    pub taken_count: u64,
}
impl ItemClock {
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    fn took(&mut self, kind: usize, player: i32, pack: bool, now: f64, at: [f32; 3]) {
        if !(1..=32).contains(&player) {
            return;
        }
        self.taken.push_back(Taken {
            kind,
            player: (player - 1) as usize,
            pack,
            when: now,
            at,
        });
        if self.taken.len() > 32 {
            self.taken.pop_front();
        }
        self.taken_count += 1;
    }
    pub fn read(&mut self, line: &[u8], parser: &Parser, now: f64) -> bool {
        let Ok(line) = std::str::from_utf8(line) else {
            return false;
        };
        let mut words = line.split_ascii_whitespace();
        if words.next() != Some("//ktx") || !now.is_finite() {
            return false;
        }
        let Some(word) = words.next() else {
            return false;
        };
        // The reference reads this token with %7s; longer words are not timer records.
        if word.len() > 7 {
            return false;
        }
        let Some(entity) = words
            .next()
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|n| *n > 0)
        else {
            return false;
        };
        let a = words.next().and_then(|s| s.parse::<i32>().ok());
        let b = words.next().and_then(|s| s.parse::<i32>().ok());
        let old = self.entries.iter().position(|e| e.entity == entity);
        if word == "expire" || (word == "bp" && a.is_some()) {
            if let Some(i) = old
                && self.entries[i].pack
            {
                let entry = self.entries.remove(i);
                if word == "bp" {
                    let player = a.unwrap_or(0);
                    self.took(
                        entry.kind,
                        player,
                        true,
                        now,
                        parser.players[(player.clamp(1, 32) - 1) as usize].origin,
                    );
                }
            }
            return true;
        }
        if word == "drop"
            && let (Some(weapon), Some(player)) = (a, b)
        {
            if let Some(i) = old {
                self.entries.remove(i);
            }
            if (1..=32).contains(&player)
                && let Some(kind) = KINDS.iter().position(|k| k.bit == weapon)
            {
                self.entries.push(Entry {
                    kind,
                    entity,
                    due: now + 120.0,
                    pack: true,
                    from: Some((player - 1) as usize),
                    at: parser.players[(player - 1) as usize].origin,
                });
            }
            return true;
        }
        if !((word == "took" && a.is_some() && b.is_some()) || (word == "timer" && a.is_some())) {
            return false;
        }
        let index = entity as usize;
        let (model, skin, at) =
            if let Some(e) = parser.baselines.get(index).filter(|e| e.model != 0) {
                (e.model, e.skin, e.origin)
            } else if let Some(e) = parser.replacement.baselines.get(index) {
                (i32::from(e.model), e.skin, e.origin)
            } else {
                return true;
            };
        let Some(name) = usize::try_from(model)
            .ok()
            .and_then(|i| parser.models.get(i))
            .filter(|_| model > 0)
        else {
            return true;
        };
        for (kind, info) in KINDS.iter().enumerate() {
            if info.model.is_none_or(|m| m.as_bytes() != name)
                || info.skin != skin
                || (info.dm1
                    && parser
                        .serverinfo
                        .get(b"deathmatch".as_slice())
                        .is_none_or(|s| s != b"1"))
            {
                continue;
            }
            if word == "took" {
                self.took(kind, b.unwrap_or(0), false, now, at);
            }
            if let Some(i) = old {
                self.entries.remove(i);
            }
            let delay = a.unwrap_or(0);
            if delay > 0 {
                self.entries.push(Entry {
                    kind,
                    entity,
                    due: now + f64::from(delay),
                    pack: false,
                    from: None,
                    at,
                });
            }
            break;
        }
        true
    }
    pub fn due(&self, now: f64, limit: f64) -> Vec<Entry> {
        let mut entries: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.due > now - 1.0 && (e.pack || e.due - now < limit))
            .cloned()
            .collect();
        entries.sort_by(|a, b| a.due.total_cmp(&b.due));
        entries
    }
}
