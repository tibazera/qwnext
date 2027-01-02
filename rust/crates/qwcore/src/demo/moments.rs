//! Timeline aggregation, kept separate from playback and presentation.
use super::item_clock::KINDS;
use std::collections::BTreeMap;
include!("death_patterns.rs");
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Death {
    pub killer: String,
    pub victim: String,
    pub weapon: String,
    pub suicide: bool,
    pub teamkill: bool,
}
pub fn read_obituary(line: &str, names: &[String]) -> Option<Death> {
    for a in names.iter().filter(|s| !s.is_empty()) {
        let Some(rest) = line.strip_prefix(a) else {
            continue;
        };
        for &(kind, before, after, weapon) in LINES {
            let Some(tail) = rest.strip_prefix(before) else {
                continue;
            };
            if matches!(kind, Alone | Suicide | Mate | KillsMate) {
                if !tail.is_empty() {
                    continue;
                }
                return Some(Death {
                    killer: if matches!(kind, KillsMate) {
                        a.clone()
                    } else {
                        String::new()
                    },
                    victim: if matches!(kind, KillsMate) {
                        String::new()
                    } else {
                        a.clone()
                    },
                    weapon: weapon.into(),
                    suicide: matches!(kind, Suicide),
                    teamkill: matches!(kind, Mate | KillsMate),
                });
            }
            for b in names.iter().filter(|s| !s.is_empty()) {
                let Some(end) = tail.strip_prefix(b) else {
                    continue;
                };
                let end = end.strip_suffix('!').unwrap_or(end);
                let possessive =
                    after.starts_with("'s") && end.strip_prefix('\'') == after.get(2..);
                if end != after && !possessive {
                    continue;
                }
                return Some(Death {
                    killer: if matches!(kind, By) {
                        b.clone()
                    } else {
                        a.clone()
                    },
                    victim: if matches!(kind, By) {
                        a.clone()
                    } else {
                        b.clone()
                    },
                    weapon: weapon.into(),
                    ..Death::default()
                });
            }
        }
    }
    None
}
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    pub time: f64,
    pub kind: char,
    pub who: String,
    pub frags: i32,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    pub time: f64,
    pub who: String,
    pub item: usize,
}
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Moments {
    pub taken: Vec<Taken>,
    pub names: Vec<String>,
    pub places: Vec<(u16, [f32; 3])>,
    pub deaths: Vec<(f64, Death)>,
    pub moments: Vec<Moment>,
}
#[derive(Debug, Default, PartialEq)]
pub struct PlayerTally {
    pub took: [usize; 13],
    pub quads: usize,
    pub pents: usize,
    pub rings: usize,
    pub deaths: usize,
    pub frags: usize,
    pub life_frags: usize,
    pub life: f64,
    pub usual_life: f64,
    pub usual_frags: f64,
}
pub fn tally_of(all: &Moments, who: &str, now: f64) -> PlayerTally {
    let mut t = PlayerTally::default();
    for k in &all.taken {
        if k.time <= now
            && k.who == who
            && let Some(count) = t.took.get_mut(k.item)
        {
            *count += 1;
        }
    }
    for m in &all.moments {
        if m.time <= now && m.who == who {
            match m.kind {
                'q' => t.quads += 1,
                'p' => t.pents += 1,
                'r' => t.rings += 1,
                _ => {}
            }
        }
    }
    let mut born = 0.;
    for &(time, ref d) in &all.deaths {
        if time > now {
            break;
        }
        if d.victim == who {
            t.deaths += 1;
            t.life_frags = 0;
            born = time;
        } else if d.killer == who && !d.suicide && !d.teamkill {
            t.frags += 1;
            t.life_frags += 1;
        }
    }
    t.life = (now - born).max(0.);
    if t.deaths != 0 {
        t.usual_life = born / t.deaths as f64;
        t.usual_frags = (t.frags - t.life_frags) as f64 / t.deaths as f64;
    }
    t
}

struct Run {
    who: String,
    from: f64,
    last: f64,
    frags: i32,
}
#[derive(Default)]
pub struct MomentFinder {
    found: Moments,
    had: BTreeMap<String, (i32, i32, i32)>,
    runs: Vec<Run>,
    held: Vec<(String, char, usize)>,
}
impl MomentFinder {
    fn close(&mut self, run: Run) {
        if run.frags >= 3 {
            self.found.moments.push(Moment {
                time: run.from,
                kind: 's',
                who: run.who,
                frags: run.frags,
            });
        }
    }
    pub fn death(&mut self, time: f64, how: Death) {
        self.found.deaths.push((time, how.clone()));
        if how.killer.is_empty() || how.suicide || how.teamkill {
            return;
        }
        let mut power = false;
        for (who, _, index) in &self.held {
            if *who == how.killer {
                self.found.moments[*index].frags += 1;
                power = true;
            }
        }
        if power {
            return;
        }
        let index = if let Some(index) = self.runs.iter().position(|r| r.who == how.killer) {
            index
        } else {
            self.runs.push(Run {
                who: how.killer.clone(),
                from: time,
                last: time,
                frags: 0,
            });
            self.runs.len() - 1
        };
        if time - self.runs[index].last > 5.0 {
            let old = std::mem::replace(
                &mut self.runs[index],
                Run {
                    who: how.killer,
                    from: time,
                    last: time,
                    frags: 0,
                },
            );
            self.close(old);
        }
        self.runs[index].last = time;
        self.runs[index].frags += 1;
    }
    pub fn powerups(&mut self, time: f64, who: &str, items: i32) {
        for (bit, kind) in [(4194304, 'q'), (1048576, 'p'), (524288, 'r')] {
            let old = self
                .held
                .iter()
                .position(|(name, k, _)| name == who && *k == kind);
            if items & bit != 0 && old.is_none() {
                let index = self.found.moments.len();
                self.found.moments.push(Moment {
                    time,
                    kind,
                    who: who.into(),
                    frags: 0,
                });
                self.held.push((who.into(), kind, index));
            } else if items & bit == 0
                && let Some(index) = old
            {
                self.held.remove(index);
            }
        }
    }
    pub fn items(&mut self, time: f64, who: &str, health: i32, armor: i32, items: i32) {
        let old = self.had.entry(who.into()).or_default();
        if old.0 > 0 && health > 0 {
            for (item, kind) in KINDS.iter().enumerate() {
                let worn = matches!(kind.bit, 8192 | 16384 | 32768);
                let taken = if worn {
                    items & kind.bit != 0 && armor > old.1
                } else {
                    matches!(kind.bit, 65536 | 32 | 64) && items & !old.2 & kind.bit != 0
                };
                if taken {
                    self.found.taken.push(Taken {
                        time,
                        who: who.into(),
                        item,
                    });
                }
            }
        }
        *old = (health, armor, items);
    }
    pub fn place(&mut self, who: &str, at: [f32; 3]) {
        let index = if let Some(index) = self.found.names.iter().position(|name| name == who) {
            index
        } else {
            self.found.names.push(who.into());
            self.found.names.len() - 1
        };
        if let Ok(index) = u16::try_from(index) {
            self.found.places.push((index, at));
        }
    }
    pub fn mark(&mut self, time: f64) {
        self.found.moments.push(Moment {
            time,
            kind: 'm',
            who: String::new(),
            frags: 0,
        });
    }
    pub fn finish(mut self) -> Moments {
        for run in std::mem::take(&mut self.runs) {
            self.close(run);
        }
        self.found.moments.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.found
    }
}
