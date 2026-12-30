//! The mouse between the hand and the view: `m_filter`, and ezQuake's acceleration (`m_accel*`, `m_accel_type` 1 to 7), after
//! its `cl_mouseaccel.c`. Also `cl_safestrafe`.

use super::config::Config;

/// A strafe starts only after so many moves without one, as MVDSV counts them (`SV_ApplySafestrafe`). The server cuts the
/// others; cutting them here too keeps the prediction right.
#[derive(Clone, Copy, Debug, Default)]
pub struct SafeStrafe {
    still: i32,
    way: i32,
}

impl SafeStrafe {
    pub fn next(&mut self, side: i32, least: i32) -> i32 {
        let to = side.signum();
        if to != 0 && (least <= 0 || to == self.way || self.way == 0 && self.still >= least) {
            self.way = to;
            return side;
        }
        if self.way != 0 {
            self.still = 0;
        }
        self.way = 0;
        self.still += 1;
        0
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    old: [f32; 2],
    /// Seconds of the frames without a movement since the last one with it.
    idle: f64,
    /// `m_accel_smooth`: the speed so far.
    smooth: f64,
}

/// `speed,multiplier;speed,multiplier;...`: straight lines between the points.
fn custom(text: &str, speed: f64) -> f64 {
    let point = |one: &str| {
        let (x, y) = one.split_once(',')?;
        Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?))
    };
    let mut all: Vec<_> = text.split(';').filter_map(point).take(100).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ([first, ..], [.., last]) = (&all[..], &all[..]) else {
        return 1.0;
    };
    if all.len() < 2 {
        return 1.0;
    }
    if speed <= first.0 {
        return first.1;
    }
    let between = all
        .windows(2)
        .find(|w| speed <= w[1].0 && w[1].0 > w[0].0)
        .map(|w| w[0].1 + (speed - w[0].0) / (w[1].0 - w[0].0) * (w[1].1 - w[0].1));
    between.unwrap_or(last.1)
}

fn log1p_exp(x: f64) -> f64 {
    if x > 0.0 {
        x + (-x).exp().ln_1p()
    } else {
        x.exp().ln_1p()
    }
}

/// The multiplier of `m_accel_type` at a speed in counts per millisecond, before `m_accel_senscap`.
pub fn curve(v: f64, c: &Config) -> f64 {
    let n = |name: &str| f64::from(c.number(name));
    let old = |now: &str, before: &str| match n(now) {
        x if x > 0.0 => x,
        _ => n(before),
    };
    let legacy = c.is_on("m_accel_legacy");
    // on the speed that goes in, or on the multiplier that comes out
    let cap = |limit: f64, f: &dyn Fn(f64) -> f64| match limit > 0.0 {
        true if n("m_accel_cap_type") == 1.0 => f(v.min(limit)),
        true => f(v).min(limit),
        false => f(v),
    };
    if v <= 0.0 {
        return 1.0;
    }
    let r = match c.int("m_accel_type") {
        1 => {
            let offset = old("m_accel_classic_offset", "m_accel_offset");
            let accel = old("m_accel_classic_accel", "m_accel");
            let power = old("m_accel_classic_exponent", "m_accel_power");
            if accel > 0.0 {
                cap(n("m_accel_classic_cap"), &|x| {
                    if x <= offset {
                        1.0
                    } else {
                        1.0 + accel.powf(power - 1.0) * (x - offset).powf(power) / x
                    }
                })
            } else {
                1.0
            }
        }
        2 => cap(n("m_accel_linear_cap"), &|x| {
            1.0 + n("m_accel_linear_accel") * (x - n("m_accel_linear_offset")).max(0.0)
        }),
        // grows fast at first and settles at the limit
        3 => {
            let offset = n("m_accel_natural_offset");
            let limit = n("m_accel_natural_limit") - 1.0;
            let rate = n("m_accel_natural_accel");
            if v <= offset || limit.abs() < 0.001 || rate.abs() < 1e-9 {
                1.0
            } else {
                let accel = rate / limit.abs();
                let past = offset - v;
                let decay = (accel * past).clamp(-700.0, 700.0).exp();
                if legacy {
                    limit * (1.0 - (offset - decay * past) / v) + 1.0
                } else {
                    (limit * (decay / accel - past) - limit / accel) / v + 1.0
                }
            }
        }
        // one multiplier below a speed, another above it
        4 => {
            let at = n("m_accel_jump_input").max(0.0001);
            let to = n("m_accel_jump_output");
            let smooth = n("m_accel_jump_smooth");
            let k = 10.0 / (smooth * at);
            if smooth <= 0.0 {
                if v < at { 1.0 } else { to }
            } else if legacy {
                1.0 + (to - 1.0) / (1.0 + (k * (at - v)).min(700.0).exp())
            } else {
                1.0 + (to - 1.0) * (log1p_exp(k * (v - at)) - log1p_exp(-k * at)) / k / v
            }
        }
        // slower below the sync speed, faster above it
        5 => {
            let sync = n("m_accel_sync_speed");
            let motivity = n("m_accel_sync_motivity");
            let smooth = n("m_accel_sync_smooth");
            let lm = motivity.max(1e-300).ln();
            if sync <= 0.0 || motivity <= 0.0 || lm.abs() < 1e-9 {
                1.0
            } else {
                let x = n("m_accel_sync_gamma") / lm * (v.ln() - sync.ln());
                let sharp = if smooth > 0.0 { 0.5 / smooth } else { 16.0 };
                if sharp >= 16.0 {
                    (x.clamp(-1.0, 1.0) * lm).exp()
                } else {
                    let r = x.abs().powf(sharp).tanh().powf(1.0 / sharp);
                    let mut r = (r.copysign(x) * lm).exp();
                    let (low, high) = (n("m_accel_sync_min"), n("m_accel_sync_max"));
                    if low > 0.0 {
                        r = r.max(low);
                    }
                    if high > 0.0 {
                        r = r.min(high);
                    }
                    r
                }
            }
        }
        6 => {
            let offset = n("m_accel_power_offset");
            let power = n("m_accel_power_exponent");
            let scale = n("m_accel_power_scale");
            cap(n("m_accel_power_cap"), &|x| {
                if offset > 0.0 && x <= offset {
                    return 1.0;
                }
                let more = if offset > 0.0 {
                    offset * power / (power + 1.0) / x
                } else {
                    0.0
                };
                (scale * x).powf(power) + more
            })
        }
        7 => custom(c.text("m_accel_custom_points"), v),
        _ => 1.0,
    };
    if r.is_finite() { r } else { 1.0 }
}

impl Hand {
    /// Once a frame with what the mouse moved since the last one, in counts, and the seconds of the frame. The answer has
    /// the sensitivity and the acceleration in it; `m_yaw` and `m_pitch` turn it into degrees.
    pub fn step(&mut self, moved: [f32; 2], seconds: f64, c: &Config) -> [f32; 2] {
        let n = |name: &str| f64::from(c.number(name));
        let sensitivity = n("sensitivity");
        let part = c.number("m_filter").clamp(0.0, 1.0) / 2.0;
        let old = std::mem::replace(&mut self.old, moved);
        let [x, y] = [0, 1].map(|i| moved[i] * (1.0 - part) + old[i] * part);
        // The game draws more frames than the mouse sends reports. ezQuake divides a report by the frame it fell in, so there
        // the speed grows with the frame rate; here by the time since the one before it, 10 ms at most.
        self.idle += seconds;
        if x == 0.0 && y == 0.0 {
            return [0.0; 2];
        }
        let ms = self.idle.clamp(seconds, seconds.max(0.010)) * 1000.0;
        self.idle = 0.0;
        let kind = c.int("m_accel_type");
        let accel = n("m_accel");
        let mut s = sensitivity;
        if (accel > 0.0 || kind >= 1) && ms > 0.0 {
            let far = if c.int("m_accel_distance_mode") == 2 && kind >= 1 {
                x.abs().max(y.abs())
            } else {
                x.hypot(y)
            };
            let mut v = f64::from(far) / ms;
            if kind >= 1 {
                let half = n("m_accel_smooth_halflife");
                let blend = if half > 0.0 {
                    1.0 - (-ms / half).exp2()
                } else {
                    n("m_accel_smooth")
                };
                if blend > 0.0 {
                    self.smooth += (v - self.smooth) * blend.min(1.0);
                    v = self.smooth;
                }
                s *= curve(v, c);
            } else if v > n("m_accel_offset") {
                v -= n("m_accel_offset");
                let power = n("m_accel_power");
                s = if power > 1.0 {
                    s + (v * accel).powf(power - 1.0)
                } else {
                    1.0
                };
            }
            let top = n("m_accel_senscap");
            if top > 0.0 {
                s = s.min(top);
            }
        }
        [x * s as f32, y * s as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> Config {
        let mut c = Config::default();
        for (name, value) in pairs {
            assert!(c.get(name).is_some(), "{name}");
            c.set(name, value);
        }
        c
    }

    #[test]
    fn plain_and_filtered() {
        let mut hand = Hand::default();
        let c = with(&[("sensitivity", "2")]);
        assert_eq!(hand.step([3.0, -1.0], 0.002, &c), [6.0, -2.0]);
        assert_eq!(hand.step([0.0, 0.0], 0.002, &c), [0.0, 0.0]);
        let c = with(&[("sensitivity", "2"), ("m_filter", "1")]);
        let mut hand = Hand::default();
        assert_eq!(hand.step([4.0, 0.0], 0.002, &c), [4.0, 0.0]);
        assert_eq!(hand.step([0.0, 0.0], 0.002, &c), [4.0, 0.0]);
    }

    #[test]
    fn curves() {
        let c = with(&[("m_accel_type", "2"), ("m_accel_linear_accel", "0.1")]);
        assert!((curve(10.0, &c) - 2.0).abs() < 1e-6);
        let c = with(&[
            ("m_accel_type", "4"),
            ("m_accel_jump_input", "5"),
            ("m_accel_jump_smooth", "0"),
        ]);
        assert_eq!((curve(4.0, &c), curve(6.0, &c)), (1.0, 2.0));
        let c = with(&[
            ("m_accel_type", "7"),
            ("m_accel_custom_points", "0,1;10,2;x"),
        ]);
        assert!((curve(5.0, &c) - 1.5).abs() < 1e-9);
        assert_eq!(curve(50.0, &c), 2.0);
        // whatever the numbers are, the answer is one
        for kind in 0..9 {
            for value in ["0", "-1", "1e30", "0.5"] {
                let mut c = with(&[("m_accel_type", &kind.to_string()), ("m_accel", value)]);
                for (name, _) in super::super::defaults::VARIABLES {
                    if name.starts_with("m_accel_") && *name != "m_accel_type" {
                        c.set(name, value);
                    }
                }
                for v in [0.0, 0.001, 1.0, 500.0] {
                    assert!(curve(v, &c).is_finite());
                }
            }
        }
    }

    #[test]
    fn a_strafe_waits() {
        let mut s = SafeStrafe::default();
        assert_eq!(s.next(400, 0), 400);
        assert_eq!(s.next(-400, 3), 0);
        assert_eq!(s.next(-400, 3), 0);
        assert_eq!(s.next(-400, 3), 0);
        assert_eq!(s.next(-400, 3), -400);
    }
}
