//! How the view moves by itself, as in ezQuake's `cl_view.c`: it leans while strafing (`cl_rollangle`), jolts when hurt
//! (`v_kicktime`, `v_kickroll`, `v_kickpitch`) and recoils with the shots (`v_gunkick`). Only what is seen: the aim stays.

use super::config::Config;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    pub pitch: f32,
    pub roll: f32,
    /// Along the view, in units.
    pub forward: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ViewKick {
    roll: f32,
    punch: f32,
    ideal: f32,
    /// Roll and pitch of the last hit, and the seconds left of it.
    hurt: [f32; 2],
    left: f32,
}

impl ViewKick {
    /// `damage`: half of armour plus health, at least 10. `side` and `front`: where it came from, along right and forward.
    pub fn hurt(&mut self, damage: f32, side: f32, front: f32, c: &Config) {
        let all = [
            damage * side * c.number("v_kickroll"),
            damage * front * c.number("v_kickpitch"),
        ];
        if all.iter().all(|n| n.is_finite()) {
            self.hurt = all.map(|n| n.clamp(-90.0, 90.0));
            self.left = c.number("v_kicktime").clamp(0.0, 10.0);
        }
    }

    pub fn shot(&mut self, big: bool) {
        self.ideal = if big { -4.0 } else { -2.0 };
    }

    /// `side`: our speed to the right. `past`: seconds since the last frame.
    pub fn step(&mut self, side: f32, past: f32, c: &Config) -> Lean {
        let most = c.number("cl_rollangle").abs();
        let speed = c.number("cl_rollspeed").max(1.0);
        let want = ((side.abs() / speed).min(1.0) * most)
            .min(45.0)
            .copysign(side);
        let turn = (past * c.number("cl_rollalpha").max(0.0) * most.clamp(2.0, 45.0)).max(0.0);
        self.roll += (want - self.roll).clamp(-turn, turn);
        if self.ideal < self.punch {
            let rate = if self.ideal == -2.0 { 20.0 } else { 40.0 };
            self.punch = (self.punch - rate * past).max(self.ideal);
            if self.punch <= self.ideal {
                self.ideal = 0.0;
            }
        } else {
            self.punch = (self.punch + 20.0 * past).min(0.0);
        }
        let mut out = Lean {
            roll: self.roll,
            ..Default::default()
        };
        let time = c.number("v_kicktime");
        if self.left > 0.0 && time > 0.0 {
            let share = (self.left / time).min(1.0);
            out.roll += share * self.hurt[0];
            out.pitch += share * self.hurt[1];
            self.left -= past;
        }
        if c.is_on("v_gunkick") {
            out.pitch += self.punch * 0.5;
            out.forward = self.punch;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_until_asked() {
        let mut k = ViewKick::default();
        let mut c = Config::default();
        k.shot(true);
        k.hurt(30.0, 1.0, 0.0, &c);
        assert_eq!(k.step(300.0, 0.01, &c), Lean::default());
        for (name, value) in [
            ("cl_rollangle", "2"),
            ("v_kicktime", "0.5"),
            ("v_kickroll", "0.6"),
        ] {
            c.set(name, value);
        }
        c.set("v_gunkick", "1");
        k = ViewKick::default();
        k.hurt(10.0, 1.0, 0.0, &c);
        k.shot(false);
        let first = k.step(300.0, 0.01, &c);
        assert!(first.roll > 6.0 && first.pitch < 0.0, "{first:?}");
        let mut last = first;
        for _ in 0..100 {
            last = k.step(300.0, 0.01, &c);
        }
        assert_eq!((last.roll, last.pitch, last.forward), (2.0, 0.0, 0.0));
    }
}
