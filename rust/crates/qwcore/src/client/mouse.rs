//! The mouse between the hand and the view: `m_filter`, and ezQuake's acceleration (`m_accel*` and `m_accel_type` 1 to 7),
//! whose curves are those of Raw Accel.

use super::number::{number_of, prefix};

/// Reads one of the `m_*` variables.
pub type Var<'a> = &'a dyn Fn(&str) -> &'a str;

/// `f64::min` would hide a curve that is not a number, which must end as no acceleration at all.
fn least(r: f64, limit: f64) -> f64 {
    if r.is_nan() { r } else { r.min(limit) }
}

/// `cl_socd`, with both side keys held: 0 they cancel out, 1 the last one pressed wins, 2 always the left, 3 always the
/// right.
pub fn side_of(left: bool, right: bool, right_last: bool, socd: i32) -> i32 {
    if !left || !right || !(1..=3).contains(&socd) {
        return i32::from(right) - i32::from(left);
    }
    if socd == 3 || (socd == 1 && right_last) {
        1
    } else {
        -1
    }
}

/// `m_accel_custom_points` "speed,multiplier;speed,multiplier;...": straight lines between the points.
fn custom_curve(text: &str, speed: f64) -> f64 {
    let mut p: Vec<(f64, f64)> = text
        .split(';')
        .filter_map(|one| {
            let (x, y) = one.split_once(',')?;
            let (x, y) = (x.trim_start().parse().ok()?, prefix(y).parse().ok()?);
            (f64::is_finite(x) && f64::is_finite(y)).then_some((x, y))
        })
        .take(100)
        .collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let (Some(first), Some(last)) = (p.first(), p.last()) else {
        return 1.0;
    };
    if p.len() < 2 {
        return 1.0;
    }
    if speed <= first.0 {
        return first.1;
    }
    let between = p.windows(2).find(|w| speed <= w[1].0 && w[1].0 > w[0].0);
    between.map_or(last.1, |w| {
        w[0].1 + (speed - w[0].0) / (w[1].0 - w[0].0) * (w[1].1 - w[0].1)
    })
}

fn log1p_exp(x: f64) -> f64 {
    if x > 0.0 {
        x + (-x).exp().ln_1p()
    } else {
        x.exp().ln_1p()
    }
}

/// The multiplier of `m_accel_type` at a speed in counts per millisecond, before `m_accel_senscap`.
pub fn mouse_accel(v: f64, var: Var<'_>) -> f64 {
    if v <= 0.0 {
        return 1.0;
    }
    let n = |name: &str| number_of(var(name));
    let old = |now: &str, before: &str| {
        let x = n(now);
        if x > 0.0 { x } else { n(before) }
    };
    let cap_input = n("m_accel_cap_type") == 1.0;
    let legacy = n("m_accel_legacy") != 0.0;
    // on the speed that goes in, or on the multiplier that comes out
    let cap = |limit: f64, curve: &dyn Fn(f64) -> f64| {
        if limit > 0.0 && cap_input {
            curve(v.min(limit))
        } else if limit > 0.0 {
            least(curve(v), limit)
        } else {
            curve(v)
        }
    };
    let r = match n("m_accel_type") as i32 {
        1 => {
            // classic
            let offset = old("m_accel_classic_offset", "m_accel_offset");
            let accel = old("m_accel_classic_accel", "m_accel");
            let power = old("m_accel_classic_exponent", "m_accel_power");
            if accel <= 0.0 {
                return 1.0;
            }
            cap(n("m_accel_classic_cap"), &|x| {
                if x <= offset {
                    1.0
                } else {
                    1.0 + accel.powf(power - 1.0) * (x - offset).powf(power) / x
                }
            })
        }
        2 => cap(n("m_accel_linear_cap"), &|x| {
            1.0 + n("m_accel_linear_accel") * (x - n("m_accel_linear_offset")).max(0.0)
        }),
        3 => {
            // natural: grows fast at first and settles at the limit
            let offset = n("m_accel_natural_offset");
            let (limit, rate) = (n("m_accel_natural_limit") - 1.0, n("m_accel_natural_accel"));
            if v <= offset || limit.abs() < 0.001 || rate.abs() < 1e-9 {
                return 1.0;
            }
            let (accel, past) = (rate / limit.abs(), offset - v);
            let decay = (accel * past).clamp(-700.0, 700.0).exp();
            if legacy {
                limit * (1.0 - (offset - decay * past) / v) + 1.0
            } else {
                (limit * (decay / accel - past) - limit / accel) / v + 1.0
            }
        }
        4 => {
            // jump: one multiplier below a speed, another above it
            let at = n("m_accel_jump_input").max(0.0001);
            let (to, smooth) = (n("m_accel_jump_output"), n("m_accel_jump_smooth"));
            let k = 10.0 / (smooth * at);
            if smooth <= 0.0 {
                if v < at { 1.0 } else { to }
            } else if legacy {
                1.0 + (to - 1.0) / (1.0 + (k * (at - v)).min(700.0).exp())
            } else {
                1.0 + (to - 1.0) * (log1p_exp(k * (v - at)) - log1p_exp(-k * at)) / k / v
            }
        }
        5 => {
            // motivity: slower below the sync speed, faster above it
            let (sync, motivity) = (n("m_accel_sync_speed"), n("m_accel_sync_motivity"));
            let smooth = n("m_accel_sync_smooth");
            if sync <= 0.0 || motivity <= 0.0 || motivity.ln().abs() < 1e-9 {
                return 1.0;
            }
            let lm = motivity.ln();
            let x = n("m_accel_sync_gamma") / lm * (v.ln() - sync.ln());
            let sharp = if smooth > 0.0 { 0.5 / smooth } else { 16.0 };
            if sharp >= 16.0 {
                (x.clamp(-1.0, 1.0) * lm).exp()
            } else {
                let bent = x.abs().powf(sharp).tanh().powf(1.0 / sharp);
                let (low, high) = (n("m_accel_sync_min"), n("m_accel_sync_max"));
                let mut r = (bent.copysign(x) * lm).exp();
                if low > 0.0 && !r.is_nan() {
                    r = r.max(low);
                }
                if high > 0.0 {
                    r = least(r, high);
                }
                r
            }
        }
        6 => {
            // power
            let offset = n("m_accel_power_offset");
            let (power, scale) = (n("m_accel_power_exponent"), n("m_accel_power_scale"));
            cap(n("m_accel_power_cap"), &|x| {
                if offset <= 0.0 {
                    (scale * x).powf(power)
                } else if x <= offset {
                    1.0
                } else {
                    (scale * x).powf(power) + offset * power / (power + 1.0) / x
                }
            })
        }
        7 => custom_curve(var("m_accel_custom_points"), v),
        _ => 1.0,
    };
    if r.is_finite() { r } else { 1.0 }
}

#[derive(Debug, Default)]
pub struct Mouse {
    old: [f32; 2],
    /// Seconds of the frames without a movement since the last one with it.
    idle: f64,
    /// `m_accel_smooth`: the speed so far.
    smooth: f64,
}

impl Mouse {
    /// Once per frame with what the mouse moved since the last one, in counts, and the frame's seconds. Returns the movement
    /// times sensitivity and acceleration; `m_yaw` and `m_pitch` turn it into degrees.
    pub fn step(
        &mut self,
        moved: [f32; 2],
        seconds: f64,
        sensitivity: f32,
        var: Var<'_>,
    ) -> [f32; 2] {
        let n = |name: &str| number_of(var(name));
        let part = n("m_filter").clamp(0.0, 1.0) as f32 / 2.0;
        let [x, y] = [0, 1].map(|i| moved[i] * (1.0 - part) + self.old[i] * part);
        self.old = moved;
        // The game draws more frames than the mouse sends reports. ezQuake divides a report by the frame it fell in, so there
        // the speed grows with the frame rate; here by the time since the report before it (10 ms at most: the mouse was still).
        self.idle += seconds;
        if x == 0.0 && y == 0.0 {
            return [0.0; 2];
        }
        let ms = self.idle.min(seconds.max(0.010)).max(seconds) * 1000.0;
        self.idle = 0.0;
        let (accel, top) = (n("m_accel"), n("m_accel_senscap"));
        let curve = n("m_accel_type") >= 1.0;
        let mut s = f64::from(sensitivity);
        if (accel > 0.0 || curve) && ms > 0.0 {
            let far = if n("m_accel_distance_mode") == 2.0 && curve {
                x.abs().max(y.abs())
            } else {
                x.hypot(y)
            };
            let mut v = f64::from(far) / ms;
            if curve {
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
                s *= mouse_accel(v, var);
            } else {
                v -= n("m_accel_offset");
                if v > 0.0 {
                    let power = n("m_accel_power");
                    s = if power > 1.0 {
                        s + (v * accel).powf(power - 1.0)
                    } else {
                        1.0
                    };
                }
            }
            if top > 0.0 {
                s = s.min(top);
            }
            // an absurd exponent: the view must not turn into something that is not a number, as it does in the C++ client
            if s > f64::from(f32::MAX) / 1e6 {
                s = f64::from(sensitivity);
            }
        }
        [x, y].map(|a| (f64::from(a) * s) as f32)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RateResult {
    /// The rate the mouse is set to, 125 to 8000; 0 = not enough movement yet.
    pub hz: u32,
    /// The most in a tenth of a second.
    pub reached: u32,
    /// Percent of the quick movement that came at 90% of `hz` or more.
    pub full: u32,
    /// Milliseconds, the longest silence within quick movement.
    pub gap: f32,
}

#[derive(Debug)]
struct Window {
    hz: f32,
    gap: f32,
    quick: bool,
}

/// How many reports a second the mouse really delivers, from the time each one arrived. A mouse reports only while it moves,
/// and a slow hand gives it nothing to say in some of its turns: only quick movement tells whether reports are missing.
#[derive(Debug, Default)]
pub struct MouseRate {
    windows: Vec<Window>, // the newest MOST, in no order
    next: usize,
    begin: u64,
    last: u64,
    gap: u64,
    reports: u32,
    moved: f64,
}

impl MouseRate {
    const MOST: usize = 600;

    pub fn add(&mut self, ns: u64, dx: f32, dy: f32) {
        const WINDOW: u64 = 100_000_000;
        const STILL: u64 = 12_000_000; // a pause longer than a report of 125 Hz: the hand stopped
        if self.last == 0 || ns < self.last || ns - self.last > STILL {
            self.start(ns);
            self.last = ns;
            return;
        }
        self.gap = self.gap.max(ns - self.last);
        self.last = ns;
        self.reports += 1;
        self.moved += f64::from(dx.abs() + dy.abs());
        let time = ns - self.begin;
        if time < WINDOW {
            return;
        }
        let w = Window {
            hz: (f64::from(self.reports) * 1e9 / time as f64) as f32,
            gap: self.gap as f32 / 1e6,
            quick: self.moved >= 2.0 * f64::from(self.reports),
        };
        if self.windows.len() < Self::MOST {
            self.windows.push(w);
        } else {
            self.windows[self.next] = w;
            self.next = (self.next + 1) % Self::MOST;
        }
        self.start(ns);
    }

    fn start(&mut self, ns: u64) {
        self.begin = ns;
        self.gap = 0;
        self.reports = 0;
        self.moved = 0.0;
    }

    pub fn result(&self) -> RateResult {
        let quick = || self.windows.iter().filter(|w| w.quick);
        let many = quick().count();
        if many < 5 {
            return RateResult::default();
        }
        let top = quick().fold(0.0f32, |top, w| top.max(w.hz));
        let off = |hz: u32| (f64::from(top) / f64::from(hz)).ln().abs();
        let rates = [125u32, 250, 500, 1000, 2000, 4000, 8000];
        let hz = rates
            .into_iter()
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            .unwrap_or(0);
        let full = quick().filter(|w| w.hz >= 0.9 * hz as f32).count();
        RateResult {
            hz,
            reached: top.round() as u32,
            full: (100 * full / many) as u32,
            gap: quick().fold(0.0, |gap, w| gap.max(w.gap)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn acceleration_follows_the_curves() {
        let v = RefCell::new(HashMap::new());
        let set = |name: &'static str, to: &'static str| v.borrow_mut().insert(name, to);
        let var = |name: &str| v.borrow().get(name).copied().unwrap_or("0");
        let one = |speed: f32| Mouse::default().step([speed, 0.0], 0.001, 3.0, &var)[0];
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(one(10.0), 30.0));
        set("m_accel_type", "2");
        set("m_accel_linear_accel", "0.1");
        set("m_accel_linear_offset", "5");
        assert!(near(one(4.0), 12.0) && near(one(10.0), 45.0));
        // 4000 frames a second and a mouse that reports 1000 times: the same speed as at 1000
        let mut m = Mouse::default();
        for _ in 0..3 {
            assert_eq!(m.step([0.0; 2], 0.00025, 3.0, &var), [0.0; 2]);
        }
        assert!(near(m.step([10.0, 0.0], 0.00025, 3.0, &var)[0], 45.0));
        set("m_accel_linear_cap", "1.2");
        assert!(near(one(10.0), 36.0));
        // too steep to have a value: no acceleration, whatever the cap
        set("m_accel_type", "1");
        set("m_accel_classic_accel", "0.25");
        set("m_accel_classic_exponent", "1e3");
        set("m_accel_classic_cap", "1e3");
        assert!(near(one(10.0), 30.0));
        set("m_accel_type", "0");
        set("m_filter", "1");
        let mut m = Mouse::default();
        assert!(
            [10.0, 0.0, 0.0].map(|x| m.step([x, 0.0], 0.001, 3.0, &var)[0]) == [15.0, 15.0, 0.0]
        );
    }

    #[test]
    fn rate_needs_quick_movement() {
        let mut rate = MouseRate::default();
        let mut at = 1_000_000_000;
        let mut move_on = |rate: &mut MouseRate, many, gap, by| {
            for _ in 0..many {
                at += gap;
                rate.add(at, by, 0.0);
            }
            rate.result()
        };
        let whole = move_on(&mut rate, 8000, 250_000, 5.0);
        assert!(whole.hz == 4000 && whole.full == 100 && whole.gap < 0.3);
        let half = move_on(&mut rate, 4000, 500_000, 5.0);
        assert!(half.hz == 4000 && (45..=55).contains(&half.full));
        let slow = move_on(&mut MouseRate::default(), 8000, 250_000, 1.0);
        assert_eq!(slow, RateResult::default());
    }
}
