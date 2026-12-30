//! What is worth seeing in a recording, found by playing it once from start to end beside the one on the screen.

use std::sync::atomic::{AtomicBool, Ordering};

use super::DemoPlayer;
use super::items::ITEM_KINDS;
use crate::client::obituary::{self, Obituary};
use crate::client::script::plain;
use crate::proto::info;
use crate::proto::text::readable;

/// From one frag to the next of the same run.
const GAP: f64 = 5.0;
/// Frags that make a run worth a mention.
const RUN: u32 = 3;
const STEP: f64 = 0.25;
/// Of each list: a hostile file may hold more.
const MOST: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Quad,
    Pent,
    Ring,
    /// Frags in a row.
    Run,
    /// Marked in the recording.
    Mark,
}

impl What {
    /// The letter of the C++ client.
    pub fn letter(self) -> char {
        match self {
            What::Quad => 'q',
            What::Pent => 'p',
            What::Ring => 'r',
            What::Run => 's',
            What::Mark => 'm',
        }
    }
}

const POWERS: [(i32, What); 3] = [
    (1 << 22, What::Quad),
    (1 << 20, What::Pent),
    (1 << 19, What::Ring),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// When it begins, by the clock of the recording.
    pub time: f64,
    pub what: What,
    /// Empty for a mark.
    pub who: String,
    /// Made during it.
    pub frags: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Death {
    pub time: f64,
    pub how: Obituary,
}

/// An armour, a mega health, or a rocket launcher or lightning gun that they did not have.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub time: f64,
    pub who: String,
    /// In [`ITEM_KINDS`].
    pub item: usize,
}

/// Each list by time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moments {
    pub moments: Vec<Moment>,
    pub deaths: Vec<Death>,
    pub taken: Vec<Taken>,
}

struct Run {
    who: String,
    from: f64,
    last: f64,
    frags: u32,
}

#[derive(Default)]
struct Had {
    who: String,
    health: i32,
    armor: i32,
    items: i32,
}

/// Puts frags and powerups together.
#[derive(Default)]
struct Finder {
    found: Moments,
    runs: Vec<Run>,
    /// A powerup that is worn now, and its place in `found`.
    held: Vec<(String, What, usize)>,
    had: Vec<Had>,
}

impl Finder {
    fn add(&mut self, moment: Moment) -> bool {
        let fits = self.found.moments.len() < MOST;
        if fits {
            self.found.moments.push(moment);
        }
        fits
    }

    fn close(&mut self, run: Run) {
        if run.frags >= RUN {
            self.add(Moment {
                time: run.from,
                what: What::Run,
                who: run.who,
                frags: run.frags,
            });
        }
    }

    fn death(&mut self, time: f64, how: Obituary) {
        let counts = !how.killer.is_empty() && !how.suicide && !how.teamkill;
        let killer = how.killer.clone();
        if self.found.deaths.len() < MOST {
            self.found.deaths.push(Death { time, how });
        }
        if !counts {
            return;
        }
        let mut told = false; // by the powerup
        for (_, _, at) in self.held.iter().filter(|h| h.0 == killer) {
            self.found.moments[*at].frags += 1;
            told = true;
        }
        if told {
            return;
        }
        let new = Run {
            who: killer,
            from: time,
            last: time,
            frags: 1,
        };
        match self.runs.iter_mut().find(|r| r.who == new.who) {
            Some(run) if time - run.last > GAP => {
                let over = std::mem::replace(run, new);
                self.close(over);
            }
            Some(run) => {
                run.last = time;
                run.frags += 1;
            }
            None => self.runs.push(new),
        }
    }

    fn mark(&mut self, time: f64) {
        self.add(Moment {
            time,
            what: What::Mark,
            who: String::new(),
            frags: 0,
        });
    }

    /// The items of a player, 0 when dead.
    fn powers(&mut self, time: f64, who: &str, items: i32) {
        for (bit, what) in POWERS {
            let held = self.held.iter().position(|h| h.0 == who && h.1 == what);
            match (items & bit != 0, held) {
                (true, None) => {
                    let at = self.found.moments.len();
                    let added = self.add(Moment {
                        time,
                        what,
                        who: who.to_owned(),
                        frags: 0,
                    });
                    if added {
                        self.held.push((who.to_owned(), what, at));
                    }
                }
                (false, Some(at)) => _ = self.held.remove(at),
                _ => {}
            }
        }
    }

    fn items(&mut self, time: f64, who: &str, [health, armor, items]: [i32; 3]) {
        let at = self.had.iter().position(|h| h.who == who);
        let at = at.unwrap_or_else(|| {
            self.had.push(Had {
                who: who.to_owned(),
                ..Default::default()
            });
            self.had.len() - 1
        });
        let had = &mut self.had[at];
        // what they are born with is not taken
        if had.health > 0 && health > 0 {
            for (item, kind) in ITEM_KINDS.iter().enumerate() {
                let new = match kind.key {
                    "ga" | "ya" | "ra" => items & kind.bit != 0 && armor > had.armor,
                    "mh" | "rl" | "lg" => items & !had.items & kind.bit != 0,
                    _ => false,
                };
                if new && self.found.taken.len() < MOST {
                    let who = who.to_owned();
                    self.found.taken.push(Taken { time, who, item });
                }
            }
        }
        (had.health, had.armor, had.items) = (health, armor, items);
    }

    fn finish(mut self) -> Moments {
        for run in std::mem::take(&mut self.runs) {
            self.close(run);
        }
        self.found.moments.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.found
    }
}

/// Plays all of it: seconds of work for a long match, so in a thread of its own. `None`: told to stop.
pub fn find(demo: &mut DemoPlayer, stop: &AtomicBool) -> Option<Moments> {
    let mut finder = Finder::default();
    let mut marks = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if demo.advance(STEP).is_err() {
            break; // what was found before the damage stays
        }
        let time = demo.time();
        let prints = demo.take_prints();
        let p = demo.parser();
        let names = p.players.iter().map(|q| match q.userinfo.is_empty() {
            true => String::new(),
            false => readable(info::get(&q.userinfo, b"name")),
        });
        let names: Vec<String> = names.collect();
        for print in prints.iter().filter(|print| print.level != 3) {
            if let Some(how) = obituary::read(&plain(&print.text), &names) {
                finder.death(time, how);
            }
        }
        for (slot, name) in names.iter().enumerate() {
            // the recording of a player tells only of that one
            let known = p.mvd || !p.spectator && slot == p.playernum;
            if name.is_empty() || !known {
                continue;
            }
            let s = if p.mvd {
                &p.player_stats[slot]
            } else {
                &p.stats
            };
            finder.powers(time, name, if s[0] > 0 { s[15] } else { 0 });
            finder.items(time, name, [s[0], s[4], s[15]]);
        }
        let marked = demo.marks();
        for _ in marks..marked {
            finder.mark(time);
        }
        marks = marked;
        if demo.is_finished() {
            break;
        }
    }
    Some(finder.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frag(f: &mut Finder, time: f64, killer: &str) {
        f.death(
            time,
            Obituary {
                killer: killer.to_owned(),
                victim: "x".to_owned(),
                weapon: "rl",
                ..Default::default()
            },
        );
    }

    #[test]
    fn runs_and_powerups() {
        let mut f = Finder::default();
        for time in [1.0, 4.0, 8.0, 14.0, 15.0] {
            frag(&mut f, time, "ana");
        }
        f.powers(10.0, "bob", 1 << 22);
        f.powers(11.0, "bob", 1 << 22);
        frag(&mut f, 12.0, "bob");
        f.powers(30.0, "bob", 0);
        f.mark(20.0);
        let found = f.finish();
        let seen: Vec<_> = found.moments.iter().map(|m| (m.what, m.frags)).collect();
        assert_eq!(
            seen,
            [(What::Run, 3), (What::Quad, 1), (What::Mark, 0)],
            "three in a row, then only two"
        );
        assert_eq!(found.deaths.len(), 6);
    }

    #[test]
    fn what_was_taken() {
        let mut f = Finder::default();
        f.items(0.0, "ana", [100, 0, 32]); // born with it
        f.items(1.0, "ana", [100, 200, 32 | 1 << 15]);
        f.items(2.0, "ana", [100, 150, 32 | 1 << 15]);
        f.items(3.0, "ana", [0, 0, 0]);
        f.items(4.0, "ana", [100, 0, 64]);
        f.items(5.0, "ana", [200, 0, 64 | 1 << 16]);
        let taken = f.finish().taken;
        let seen: Vec<_> = taken.iter().map(|t| ITEM_KINDS[t.item].key).collect();
        assert_eq!(seen, ["ra", "mh"]);
    }
}
