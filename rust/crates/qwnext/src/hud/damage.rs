//! `scr_damage_floating` and `scr_damage_hitbeep`: how much we took from whom, on servers that tell it.

use std::collections::VecDeque;

use qwcore::client::config::Config;
use qwcore::proto::svc::Parser;

use crate::ui::{Face, Ui, faded, style};

const TIME: f64 = 1.5;
const MOST: usize = 64;
/// One that is older came with a jump of the recording.
const FRESH: f64 = 0.5;

struct Leap {
    when: f64,
    turn: u64,
    nearness: f32,
    at: [f32; 3],
    text: String,
    color: u32,
}

#[derive(Default)]
pub struct Damage {
    leaps: VecDeque<Leap>,
    seen: u64,
}

/// Up, to one side and down again: aside, up, and how clear it is.
fn leap(age: f32, turn: u64, nearness: f32) -> [f32; 3] {
    let side = [250.0, -250.0, 250.0 / 3.0, -250.0 / 3.0][(turn % 4) as usize];
    let up = 200.0 * nearness * age - 200.0 * age * age;
    let clear = (2.0 - 2.0 * age / TIME as f32).clamp(0.0, 1.0);
    [side * nearness * age, up, clear]
}

impl Damage {
    /// True: somebody was hit since the last frame.
    pub fn hear(&mut self, p: &Parser, c: &Config, now: f64, eye: [f32; 3]) -> bool {
        if p.damage_done_count < self.seen {
            *self = Damage::default();
        }
        let new = (p.damage_done_count - self.seen).min(p.damage_done.len() as u64) as usize;
        self.seen = p.damage_done_count;
        let from = p.damage_done.len() - new;
        let name = if p.spectator {
            "scr_damage_offset_spectator"
        } else {
            "scr_damage_offset_ingame"
        };
        let mut heard = false;
        for (i, d) in p.damage_done.range(from..).enumerate() {
            if p.now - d.when > FRESH {
                continue;
            }
            heard = true;
            if !c.is_on("scr_damage_floating") {
                continue;
            }
            let far: f32 = (0..3).map(|k| (d.at[k] - eye[k]).powi(2)).sum::<f32>().sqrt();
            self.leaps.push_back(Leap {
                when: now,
                turn: self.seen + i as u64,
                nearness: (far / 300.0).clamp(0.1, 1.0),
                at: [d.at[0], d.at[1], d.at[2] + 28.0 + c.number(name)],
                text: d.damage.to_string(),
                color: if d.team {
                    0xff5555ff
                } else if d.splash {
                    0xffff55ff
                } else {
                    0x77ff77ff
                },
            });
        }
        while self.leaps.len() > MOST {
            self.leaps.pop_front();
        }
        self.leaps.retain(|l| (0.0..TIME).contains(&(now - l.when)));
        heard
    }

    /// `place`: from the map to the screen, moved aside by so many units.
    pub fn draw(
        &self,
        ui: &mut Ui,
        c: &Config,
        now: f64,
        place: &dyn Fn([f32; 3], f32) -> Option<[f32; 2]>,
    ) {
        let scale = c.number("scr_damage_scale").clamp(0.25, 8.0);
        for l in &self.leaps {
            let [aside, up, clear] = leap((now - l.when) as f32, l.turn, l.nearness);
            let at = [l.at[0], l.at[1], l.at[2] + up];
            if let Some(at) = place(at, aside) {
                let s = style(Face::Title, 30.0 * scale, faded(l.color, clear));
                let wide = ui.width(s, &l.text);
                ui.text_shadow(s, [at[0] - wide / 2.0, at[1]], &l.text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qwcore::proto::svc::DamageDone;

    #[test]
    fn numbers_leap_and_go() {
        assert_eq!(leap(0.0, 0, 1.0), [0.0, 0.0, 1.0]);
        assert!(leap(1.2, 1, 1.0)[0] < 0.0 && leap(1.2, 1, 1.0)[2] < 1.0);
        let mut c = Config::default();
        c.set("scr_damage_floating", "1");
        let mut p = Parser::default();
        let mut d = Damage::default();
        assert!(!d.hear(&p, &c, 1.0, [0.0; 3]));
        p.add_damage_done(DamageDone {
            damage: 50,
            ..Default::default()
        });
        assert!(d.hear(&p, &c, 1.0, [0.0; 3]));
        assert_eq!(d.leaps.len(), 1);
        assert!(!d.hear(&p, &c, 2.0, [0.0; 3]));
        assert_eq!(d.leaps.len(), 1);
        d.hear(&p, &c, 3.0, [0.0; 3]);
        assert!(d.leaps.is_empty());
    }
}
