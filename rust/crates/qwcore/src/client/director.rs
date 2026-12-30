//! Whom to show while watching: what is known of each player now, and who does most.

use crate::client::scene::is_spectator;
use crate::proto::consts::MAX_CLIENTS;
use crate::proto::info;
use crate::proto::svc::Parser;
use crate::proto::text::readable;
use crate::scan::atoi;

/// A cut holds this long, unless the player died or left.
const HOLD: f64 = 4.0;
/// A death is worth seeing.
const MOURN: f64 = 1.5;

const POWERS: i32 = 1 << 22 | 1 << 20;
const GUNS: i32 = 32 | 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Watched {
    pub slot: usize,
    /// `None`: only the frags are known.
    pub health: Option<i32>,
    pub armor: i32,
    pub items: i32,
    pub frags: i32,
    /// Empty without teams.
    pub team: String,
}

/// Those who play, by team and slot, so that a number keeps its player. `eyes`: whose stats the server sends us.
pub fn watched(p: &Parser, eyes: Option<usize>) -> Vec<Watched> {
    let teams = p.serverinfo.get(b"teamplay".as_slice());
    let teams = teams.is_some_and(|v| atoi(v) > 0);
    let here = |&i: &usize| !p.players[i].userinfo.is_empty() && !is_spectator(p, i);
    let of = |slot: usize| {
        let player = &p.players[slot];
        let told = &p.team_info[slot];
        let known = if p.mvd {
            Some(&p.player_stats[slot]).map(|s| [s[0], s[4], s[15]])
        } else if p.now - told.when < 5.0 {
            Some([told.health, told.armor, told.items])
        } else {
            (eyes == Some(slot)).then(|| [p.stats[0], p.stats[4], p.stats[15]])
        };
        let [_, armor, items] = known.unwrap_or_default();
        let team = if teams {
            readable(info::get(&player.userinfo, b"team"))
        } else {
            String::new()
        };
        Watched {
            slot,
            health: known.map(|k| k[0]),
            armor,
            items,
            frags: player.frags,
            team,
        }
    };
    let mut all: Vec<_> = (0..p.players.len()).filter(here).map(of).collect();
    all.sort_by(|a, b| a.team.cmp(&b.team));
    all
}

#[derive(Clone, Copy)]
struct Past {
    /// Health and armour, and frags: `None` before the player was seen.
    was: Option<(i32, i32)>,
    hurt: f64,
    scored: f64,
    damage: i32,
    kills: i32,
    score: f64,
}

const NEVER: f64 = -1e9;

const UNSEEN: Past = Past {
    was: None,
    hurt: NEVER,
    scored: NEVER,
    damage: 0,
    kills: 0,
    score: 0.0,
};

pub struct Director {
    past: [Past; MAX_CLIENTS],
    cut: f64,
    last: f64,
}

impl Default for Director {
    fn default() -> Self {
        Director {
            past: [UNSEEN; MAX_CLIENTS],
            cut: NEVER,
            last: NEVER,
        }
    }
}

impl Director {
    fn rate(&mut self, now: f64, w: &Watched) -> f64 {
        let p = &mut self.past[w.slot];
        let health = w.health.unwrap_or(0).max(0);
        let stack = health.saturating_add(w.armor);
        if let Some((before, frags)) = p.was {
            if stack < before {
                let more = if now - p.hurt < 2.0 { p.damage } else { 0 };
                p.damage = more.saturating_add(before.saturating_sub(stack));
                p.hurt = now;
            }
            if w.frags > frags {
                let more = if now - p.scored < 5.0 { p.kills } else { 0 };
                p.kills = more.saturating_add(w.frags.saturating_sub(frags));
                p.scored = now;
            }
        }
        p.was = Some((stack, w.frags));
        let mut score = f64::from(stack.min(300));
        if w.items & GUNS != 0 {
            score += 80.0;
        }
        score += f64::from((w.items & POWERS).count_ones()) * 200.0;
        if now - p.hurt < 2.0 {
            score += f64::from(p.damage.min(150));
        }
        if now - p.scored < 5.0 {
            score += 60.0 * f64::from(p.kills.min(4));
        }
        p.score = match w.health {
            None => score + 1.0,
            Some(..=0) => 0.0,
            Some(_) => score,
        };
        p.score
    }

    /// Whom to follow at `now`; `None`: nobody plays.
    pub fn pick(&mut self, now: f64, current: Option<usize>, players: &[Watched]) -> Option<usize> {
        if now < self.last {
            *self = Director::default(); // a recording that went back
        }
        self.last = now;
        let (mut best, mut mine) = (None, None);
        for w in players.iter().filter(|w| w.slot < MAX_CLIENTS) {
            let score = self.rate(now, w);
            if current == Some(w.slot) {
                mine = Some(score);
            }
            if best.is_none_or(|(top, _)| score > top) {
                best = Some((score, w.slot));
            }
        }
        let (top, best) = best?;
        let since = now - self.cut;
        let stays = match mine {
            Some(mine) if mine > 0.0 => since < HOLD || top < mine * 1.25 + 20.0,
            Some(_) => since < MOURN,
            None => false,
        };
        if stays || current == Some(best) {
            return current;
        }
        self.cut = now;
        Some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(slot: usize, health: i32, items: i32, frags: i32) -> Watched {
        Watched {
            slot,
            health: Some(health),
            items,
            frags,
            ..Default::default()
        }
    }

    #[test]
    fn cuts() {
        let mut d = Director::default();
        assert_eq!(d.pick(0.0, None, &[]), None);
        let calm = [player(0, 100, 0, 0), player(1, 100, 0, 0)];
        assert_eq!(d.pick(0.0, None, &calm), Some(0));
        let quad = [player(0, 100, 0, 0), player(1, 100, 1 << 22, 0)];
        assert_eq!(d.pick(1.0, Some(0), &quad), Some(0), "too soon");
        assert_eq!(d.pick(4.5, Some(0), &quad), Some(1));
        let dead = [player(0, 100, 0, 0), player(1, 0, 0, 0)];
        assert_eq!(d.pick(5.0, Some(1), &dead), Some(1), "the death is seen");
        assert_eq!(d.pick(6.5, Some(1), &dead), Some(0));
        // who left is not waited for
        assert_eq!(d.pick(6.6, Some(7), &dead), Some(0));
        // back in time: everything anew
        assert_eq!(d.pick(1.0, Some(0), &quad), Some(1));
    }

    #[test]
    fn any_numbers() {
        let mut d = Director::default();
        for n in [i32::MIN, i32::MAX, 0, i32::MAX, i32::MIN] {
            let wild = Watched {
                slot: 3,
                health: Some(n),
                armor: n,
                items: n,
                frags: n,
                ..Default::default()
            };
            assert_eq!(d.pick(1.0, Some(3), &[wild]), Some(3));
        }
    }

    #[test]
    fn what_is_known() {
        let mut p = Parser::new();
        p.serverinfo.insert(b"teamplay".to_vec(), b"2".to_vec());
        for (slot, info) in [
            (0, "\\name\\a\\team\\red"),
            (1, "\\name\\b\\team\\blue"),
            (2, "\\name\\c\\*spectator\\1"),
        ] {
            p.players[slot].userinfo = info.as_bytes().to_vec();
        }
        p.now = 100.0;
        p.stats[0] = 77;
        let all = watched(&p, Some(0));
        let seen: Vec<_> = all.iter().map(|w| (w.slot, w.health)).collect();
        assert_eq!(seen, [(1, None), (0, Some(77))]);
        p.mvd = true;
        p.player_stats[1][0] = 5;
        assert_eq!(watched(&p, None)[0].health, Some(5));
    }
}
