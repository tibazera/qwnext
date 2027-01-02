//! A run of the speed jump seen again: through the eyes of who ran it, with the way from above, the keys and the mouse beside.
//! And what helps who runs now: the line of the guide, and the speeds at each jump.

use qwcore::client::minimap::{Liquid, Shape};
use qwcore::client::race::{BACK, FORWARD, Guide, JUMP, Jump, LEFT, RIGHT, Run, Step};

use crate::game::EYES;
use crate::ui::{
    ACCENT, BAD, EDGE, FAINT, Face, GOOD, LINE, PANEL, Rect, SOFT, TEXT, Ui, WHITE, faded, style,
};

/// Keys to the left and to the right, and the one that jumps.
const LEFTWARD: u32 = 0xff9a2eff;
const RIGHTWARD: u32 = 0x40b0ffff;
const LEAP: u32 = 0xf4d854ff;
const FLOOR: u32 = 0x54667c8c;
const DARK: u32 = 0x0c0c10e8;
/// Before a jump, where the replay goes for it.
const BEFORE: f32 = 0.15;
/// Triangles of the floor that are drawn.
const MOST_FLOORS: usize = 6000;

pub struct Replay {
    run: Run,
    /// The record of the course, or the second time when this is the record.
    other: Option<Run>,
    jumps: Vec<Jump>,
    theirs: Vec<Jump>,
    /// Of each step, without the leap from 360 to 0.
    yaws: Vec<f32>,
    /// What can be stood on, near the way.
    floors: Vec<[[f32; 2]; 3]>,
    pub t: f32,
    pub rate: f32,
    pub paused: bool,
}

/// Both at once push nowhere.
fn side_color(step: &Step) -> u32 {
    match step.side() {
        ..0 => LEFTWARD,
        0 => 0xced4deff,
        _ => RIGHTWARD,
    }
}

impl Replay {
    pub fn new(run: Run, other: Option<Run>, map: &Shape) -> Replay {
        // a place every 48 units is enough to say what floor is near
        let mut way: Vec<[f32; 3]> = Vec::new();
        for s in &run.steps {
            let far = |w: &[f32; 3]| (0..3).any(|k| (s.at[k] - w[k]).abs() > 48.0);
            if way.last().is_none_or(far) {
                way.push(s.at);
            }
        }
        let near = |t: &[[f32; 3]; 3]| {
            let edge = |k: usize, f: fn(f32, f32) -> f32| f(f(t[0][k], t[1][k]), t[2][k]);
            let (low, high) = (|k| edge(k, f32::min), |k| edge(k, f32::max));
            way.iter().any(|w| {
                (0..2).all(|k| w[k] > low(k) - 300.0 && w[k] < high(k) + 300.0)
                    && w[2] - 24.0 > low(2) - 8.0
                    && w[2] - 24.0 < high(2) + 72.0
            })
        };
        let floors = map.triangles.iter().filter(|t| {
            t.liquid == Liquid::None && t.normal[2].abs() >= 0.7 && near(&t.at)
        });
        let floors = floors.map(|t| t.at.map(|p| [p[0], p[1]]));
        Replay {
            jumps: run.jumps(),
            theirs: other.as_ref().map(Run::jumps).unwrap_or_default(),
            yaws: run.yaws(),
            floors: floors.take(MOST_FLOORS).collect(),
            run,
            other,
            t: 0.0,
            rate: 1.0,
            paused: false,
        }
    }

    pub fn advance(&mut self, seconds: f32) {
        if !self.paused {
            self.t = (self.t + seconds * self.rate).min(self.run.end());
            self.paused = self.t >= self.run.end();
        }
    }

    fn seek(&mut self, to: f32) {
        self.t = to.clamp(0.0, self.run.end());
    }

    /// To the next take-off, or to the one before.
    fn skip(&mut self, ahead: bool) {
        let mut all = self.jumps.iter().map(|j| j.t - BEFORE);
        let to = if ahead {
            all.find(|&t| t > self.t + 0.01).unwrap_or(self.run.end())
        } else {
            all.rfind(|&t| t < self.t - 0.25).unwrap_or(0.0)
        };
        self.seek(to);
    }

    pub fn key(&mut self, name: &str, repeat: bool) {
        match name {
            "space" if repeat => {}
            "space" if self.t >= self.run.end() => (self.t, self.paused) = (0.0, false),
            "space" => self.paused = !self.paused,
            "leftarrow" => self.seek(self.t - 0.25),
            "rightarrow" => self.seek(self.t + 0.25),
            "uparrow" => self.skip(true),
            "downarrow" => self.skip(false),
            "1" => self.rate = 1.0,
            "2" => self.rate = 0.5,
            "3" => self.rate = 0.25,
            "r" => (self.t, self.paused) = (0.0, false),
            _ => {}
        }
    }

    /// Place and direction.
    pub fn eyes(&self) -> ([f32; 3], [f32; 3]) {
        let s = self.run.at(self.t);
        ([s.at[0], s.at[1], s.at[2] + EYES], [s.pitch, s.yaw, 0.0])
    }

    /// The other one is the record, and not a time after it.
    fn against_record(&self) -> bool {
        let other = self.other.as_ref();
        other.is_some_and(|o| !self.run.is_finished() || o.time <= self.run.time)
    }

    pub fn draw(&self, ui: &mut Ui) {
        let [w, h] = ui.size;
        let wide = (w * 0.3).round();
        let high = (h / 3.0).round();
        let x = w - wide;
        ui.fill([x - 2.0, 0.0, 2.0, h], ACCENT);
        for i in 0..3 {
            let at = [x, high * i as f32, wide, high];
            ui.fill(at, 0x0d1115ff);
            ui.clip(at);
            match i {
                0 => self.above(ui, at),
                1 => self.keys(ui, at),
                _ => self.mouse(ui, at),
            }
            ui.unclip();
            ui.fill([x, high * i as f32, wide, 1.0], EDGE);
        }
        self.bar(ui, [0.0, h - 74.0, x - 2.0, 74.0]);
        let theirs = self.other.as_ref().map(|_| {
            let whose = if self.against_record() {
                "record"
            } else {
                "second time"
            };
            (self.theirs.as_slice(), whose)
        });
        let rows = self.jumps.len().min(12);
        draw_speeds(ui, [x - 20.0, 18.0], &self.jumps, theirs, self.t, rows);
        if self.paused {
            let s = style(Face::Title, 44.0, WHITE);
            let text = ui.t("Paused").to_uppercase();
            ui.text_center(s, [x / 2.0, h * 0.3], &text);
        }
    }

    fn bar(&self, ui: &mut Ui, [x, y, w, h]: Rect) {
        ui.fill([x, y, w, h], DARK);
        let run = &self.run;
        let end = if run.is_finished() {
            String::new()
        } else {
            format!(" {}", ui.t("did not finish"))
        };
        let s = style(Face::Title, 22.0, WHITE);
        let pen = ui.text(s, [x + 18.0, y + 22.0], &run.route.to_uppercase());
        let line = format!(
            "{}   {:.2} / {:.3}{end}   {}x",
            run.player,
            self.t,
            run.length(),
            self.rate
        );
        ui.text(
            style(Face::Mono, 15.0, TEXT),
            [pen + 20.0, y + 23.0],
            &line,
        );
        let help = ui.t("Space pause   Left Right 0.25 s   Up Down jump   1 2 3 speed   R again   Esc leave");
        ui.text(style(Face::Text, 13.0, SOFT), [x + 18.0, y + 49.0], help);
        let whole = run.end().max(0.01);
        ui.fill([x, y + h - 5.0, w, 5.0], EDGE);
        ui.fill([x, y + h - 5.0, w * self.t / whole, 5.0], ACCENT);
        for j in &self.jumps {
            ui.fill([x + w * j.t / whole, y + h - 5.0, 2.0, 5.0], TEXT);
        }
    }

    fn above(&self, ui: &mut Ui, [x, y, w, h]: Rect) {
        let now = self.run.at(self.t);
        let scale = h / 700.0; // units from top to bottom
        let at = |p: [f32; 2]| {
            [
                x + w / 2.0 + (p[0] - now.at[0]) * scale,
                y + h / 2.0 - (p[1] - now.at[1]) * scale,
            ]
        };
        for f in &self.floors {
            let f = f.map(at);
            let inside = f.iter().any(|p| p[1] > y - h && p[1] < y + 2.0 * h);
            if inside {
                ui.triangle(f, [FLOOR; 3]);
            }
        }
        let way = |ui: &mut Ui, run: &Run, until: f32, wide: f32, color: &dyn Fn(&Step) -> u32| {
            let mut last: Option<&Step> = None;
            for step in run.steps.iter().take_while(|s| s.t <= until) {
                let Some(from) = last else {
                    last = Some(step);
                    continue;
                };
                let far = (step.at[0] - from.at[0]).hypot(step.at[1] - from.at[1]);
                if far >= 6.0 || step.keys != from.keys {
                    let (a, b) = ([from.at[0], from.at[1]], [step.at[0], step.at[1]]);
                    ui.line(at(a), at(b), wide, color(from));
                    last = Some(step);
                }
            }
        };
        way(ui, &self.run, f32::MAX, 2.0, &|_| 0xced4de48);
        if let Some(other) = &self.other {
            way(ui, other, f32::MAX, 2.0, &|_| faded(GOOD, 0.4));
        }
        way(ui, &self.run, self.t, 4.0, &side_color);
        for j in &self.jumps {
            let share = if j.t <= self.t { 1.0 } else { 0.35 };
            ui.ring(at([j.at[0], j.at[1]]), 7.0, 2.0, faded(TEXT, share));
        }
        if let Some(other) = &self.other {
            let s = other.at(self.t);
            ui.dot(at([s.at[0], s.at[1]]), 5.0, GOOD);
        }
        let me = at([now.at[0], now.at[1]]);
        let yaw = now.yaw.to_radians();
        let ray = |by: f32| {
            let (s, c) = (yaw + by).sin_cos();
            [me[0] + c * 90.0, me[1] - s * 90.0]
        };
        let clear = TEXT & !0xff | 0x10;
        ui.triangle([me, ray(-0.3), ray(0.3)], [0xedededa0, clear, clear]);
        let speed = now.speed();
        if speed > 20.0 {
            let go = [now.velocity[0] / speed, -now.velocity[1] / speed];
            ui.arrow(me, go, 100.0, 3.5, GOOD);
        }
        let one = |bit| f32::from(u8::from(now.keys & bit != 0));
        let ahead = one(FORWARD) - one(BACK);
        let side = one(RIGHT) - one(LEFT);
        let (s, c) = yaw.sin_cos();
        let push = [c * ahead + s * side, -(s * ahead - c * side)];
        let long = push[0].hypot(push[1]);
        if long > 0.0 {
            let push = push.map(|n| n / long);
            ui.arrow(me, push, 74.0, 5.0, side_color(&now));
        }
        ui.dot(me, 7.0, WHITE);
        self.head(ui, [x, y, w, h], "From above");
        let big = style(Face::Title, 30.0, WHITE);
        ui.text_right(big, [x + w - 14.0, y + 22.0], &format!("{speed:.0}"));
        let mut words = vec![
            ("movement", GOOD),
            ("jump", TEXT),
            ("A push", LEFTWARD),
            ("D push", RIGHTWARD),
        ];
        if self.other.is_some() {
            let record = self.against_record();
            let line = if record { "record" } else { "second time" };
            words.push((line, faded(GOOD, 0.6)));
        }
        self.legend(ui, [x, y, w, h], &words);
    }

    fn head(&self, ui: &mut Ui, [x, y, _, _]: Rect, title: &str) {
        ui.section([x + 14.0, y + 21.0], title);
    }

    fn legend(&self, ui: &mut Ui, [x, y, w, h]: Rect, words: &[(&str, u32)]) {
        ui.fill([x, y + h - 26.0, w, 26.0], 0x0d1115d8);
        let mut pen = x + 14.0;
        for (word, color) in words {
            ui.fill([pen, y + h - 17.0, 8.0, 8.0], *color);
            let word = ui.t(word);
            let s = style(Face::Text, 12.0, SOFT);
            pen = ui.text(s, [pen + 13.0, y + h - 13.0], word) + 16.0;
        }
    }

    fn keys(&self, ui: &mut Ui, [x, y, w, h]: Rect) {
        const PAST: f32 = 1.8;
        const NEXT: f32 = 0.7;
        self.head(ui, [x, y, w, h], "Keys");
        let now = self.run.at(self.t).keys;
        let (key, gap) = (46.0, 5.0);
        let left = x + (w - (3.0 * key + 2.0 * gap + 24.0 + 130.0)) / 2.0;
        let top = y + 38.0;
        let free = 0xced4deff;
        let jump = ui.t("Jump").to_uppercase();
        let caps = [
            (1.0, 0.0, key, "W", FORWARD, free),
            (0.0, 1.0, key, "A", LEFT, LEFTWARD),
            (1.0, 1.0, key, "S", BACK, free),
            (2.0, 1.0, key, "D", RIGHT, RIGHTWARD),
            (3.47, 1.0, 130.0, jump.as_str(), JUMP, LEAP),
        ];
        for (column, row, wide, name, bit, color) in caps {
            let at = [
                left + column * (key + gap),
                top + row * (key + gap),
                wide,
                key,
            ];
            let down = now & bit != 0;
            let (fill, letter) = if down {
                (color, 0x0c0e12ff)
            } else {
                (PANEL, FAINT)
            };
            ui.panel(at, 6.0, fill, if down { color } else { EDGE });
            let s = style(Face::Title, 20.0, letter);
            ui.text_center(s, [at[0] + wide / 2.0, at[1] + key / 2.0], name);
        }
        // what was pressed, and what comes: a red line is now
        let from = top + 2.0 * key + gap + 18.0;
        let row = (y + h - 14.0 - from) / 4.0;
        let (x0, long) = (x + 74.0, w - 74.0 - 14.0);
        let across = |t: f32| x0 + (t - self.t + PAST) / (PAST + NEXT) * long;
        let rows = [
            ("W", FORWARD, free),
            ("A", LEFT, LEFTWARD),
            ("D", RIGHT, RIGHTWARD),
            (jump.as_str(), JUMP, LEAP),
        ];
        let steps = &self.run.steps;
        for (i, (name, bit, color)) in rows.into_iter().enumerate() {
            let (y, high) = (from + i as f32 * row, row * 0.78);
            let s = style(Face::Label, 14.0, FAINT);
            ui.text_right(s, [x0 - 10.0, y + high / 2.0], name);
            ui.fill([x0, y, long, high], PANEL);
            let mut at = self.run.step_at(self.t - PAST);
            while at < steps.len() && steps[at].t < self.t + NEXT {
                let ends = steps[at..].iter().position(|s| s.keys & bit == 0);
                let ends = ends.map_or(steps.len(), |n| at + n);
                if ends > at {
                    let begin = steps[at].t.max(self.t - PAST);
                    let end = steps.get(ends).map_or(self.run.end(), |s| s.t);
                    let end = end.min(self.t + NEXT);
                    let middle = end.clamp(begin, self.t.max(begin));
                    let (a, b, c) = (across(begin), across(middle), across(end));
                    ui.fill([a, y, b - a, high], color);
                    ui.fill([b, y, c - b, high], faded(color, 0.45));
                }
                at = ends.max(at) + 1;
            }
        }
        for j in &self.jumps {
            if j.t > self.t - PAST && j.t < self.t + NEXT {
                ui.fill([across(j.t), from - 4.0, 2.0, 4.0 * row], faded(TEXT, 0.7));
            }
        }
        ui.fill([across(self.t) - 1.5, from - 8.0, 3.0, 4.0 * row + 4.0], ACCENT);
    }

    fn yaw_at(&self, t: f32) -> f32 {
        let i = self.run.step_at(t);
        let next = (i + 1).min(self.yaws.len().saturating_sub(1));
        let (Some(a), Some(b)) = (self.run.steps.get(i), self.run.steps.get(next)) else {
            return 0.0;
        };
        let span = b.t - a.t;
        let part = if span > 0.0 {
            ((t - a.t) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.yaws[i] + (self.yaws[next] - self.yaws[i]) * part
    }

    fn mouse(&self, ui: &mut Ui, [x, y, w, h]: Rect) {
        const SAMPLES: usize = 32;
        const TRAIL: f32 = 1.6;
        let cell = w / 8.0;
        let scale = cell / 15.0; // 15 degrees a square
        // the middle is the mean of the second around now: it follows without shaking
        let (mut yaw, mut pitch) = (0.0, 0.0);
        for i in 0..SAMPLES {
            let t = self.t + (i as f32 + 0.5) / SAMPLES as f32 - 0.5;
            let t = t.clamp(0.0, self.run.end());
            yaw += self.yaw_at(t) / SAMPLES as f32;
            pitch += self.run.at(t).pitch / SAMPLES as f32;
        }
        let place = |a: f32, b: f32| {
            [
                x + w / 2.0 - (a - yaw) * scale,
                y + h / 2.0 + (b - pitch) * scale,
            ]
        };
        let [ox, oy] = place(0.0, 0.0);
        let mut line = x + (ox - x).rem_euclid(cell);
        while line < x + w {
            ui.fill([line, y, 1.0, h], LINE);
            line += cell;
        }
        let mut line = y + (oy - y).rem_euclid(cell);
        while line < y + h {
            ui.fill([x, line, w, 1.0], LINE);
            line += cell;
        }
        let first = self.run.step_at(self.t - TRAIL);
        let steps = self.run.steps.iter().zip(&self.yaws).skip(first);
        let mut last: Option<([f32; 2], &Step)> = None;
        for (step, yaw) in steps.take_while(|(s, _)| s.t < self.t) {
            let at = place(*yaw, step.pitch);
            if let Some((from, before)) = last {
                let near = (at[0] - from[0]).hypot(at[1] - from[1]) < 2.0;
                if near && before.keys == step.keys {
                    continue;
                }
                let share = 1.0 - (self.t - before.t) / TRAIL * 0.8;
                ui.line(from, at, 4.0, faded(side_color(before), share));
            }
            last = Some((at, step));
        }
        for j in &self.jumps {
            if j.t <= self.t && j.t > self.t - TRAIL {
                let at = place(self.yaw_at(j.t), self.run.at(j.t).pitch);
                ui.ring(at, 7.0, 2.0, TEXT);
            }
        }
        let here = place(self.yaw_at(self.t), self.run.at(self.t).pitch);
        if let Some((from, before)) = last {
            ui.line(from, here, 4.0, side_color(before));
        }
        ui.dot(here, 7.0, WHITE);
        self.head(ui, [x, y, w, h], "Mouse");
        let before = (self.t - 0.05).max(0.0);
        let after = (self.t + 0.05).min(self.run.end());
        if after > before {
            let turn = (self.yaw_at(after) - self.yaw_at(before)).abs() / (after - before);
            let text = format!("{turn:.0} {}", ui.t("degrees a second"));
            let s = style(Face::Text, 13.0, SOFT);
            ui.text_right(s, [x + w - 14.0, y + 21.0], &text);
        }
        let words = [
            ("A held", LEFTWARD),
            ("D held", RIGHTWARD),
            ("no side key", 0xced4deff),
            ("grid: 15 degrees", LINE),
        ];
        self.legend(ui, [x, y, w, h], &words);
    }
}

/// The speed at each jump up to `t`, one under the other, against those of another. `at`: the top right.
pub fn draw_speeds(
    ui: &mut Ui,
    [right, top]: [f32; 2],
    jumps: &[Jump],
    theirs: Option<(&[Jump], &str)>,
    t: f32,
    rows: usize,
) {
    if rows == 0 || jumps.is_empty() {
        return;
    }
    let done = jumps.partition_point(|j| j.t <= t);
    let last = jumps.len().max(rows);
    let first = done.saturating_sub(rows).min(last - rows);
    let wide = if theirs.is_some() { 330.0 } else { 220.0 };
    let (x, row) = (right - wide, 25.0);
    let high = rows as f32 * row + 40.0;
    ui.panel([x, top, wide, high], 8.0, DARK, LINE);
    ui.section([x + 12.0, top + 18.0], "Speed at each jump");
    if let Some((_, whose)) = theirs {
        let whose = ui.t(whose);
        let s = style(Face::Text, 13.0, FAINT);
        ui.text_right(s, [right - 12.0, top + 18.0], whose);
    }
    let s = style(Face::Mono, 14.0, TEXT);
    let shade = |by: f32| if by >= 0.0 { GOOD } else { BAD };
    for k in 0..rows {
        let i = first + k;
        let y = top + 46.0 + k as f32 * row;
        ui.text(s.color(FAINT), [x + 12.0, y], &(i + 1).to_string());
        let Some(jump) = jumps.get(i).filter(|_| i < done) else {
            continue;
        };
        let speed = jump.speed;
        ui.text_right(s, [x + 90.0, y], &format!("{speed:.0}"));
        if i > 0 {
            let gain = speed - jumps[i - 1].speed;
            let text = format!("{gain:+.0}");
            ui.text_right(s.color(shade(gain)), [x + 156.0, y], &text);
        }
        if let Some(other) = theirs.and_then(|(all, _)| all.get(i)) {
            let by = speed - other.speed;
            let text = format!("{:.0} ({by:+.0})", other.speed);
            ui.text_right(s.color(shade(by)), [right - 12.0, y], &text);
        }
    }
}

type Project<'a> = &'a dyn Fn([f32; 3]) -> Option<[f32; 3]>;

/// The green line of a good run, and its arrows where to jump.
pub fn draw_guide(ui: &mut Ui, guide: &Guide, project: Project<'_>) {
    let points = &guide.points;
    let Some(here) = points.get(guide.place()) else {
        return;
    };
    let put = |at: [f32; 3]| {
        let [x, y, deep] = project(at)?;
        (deep > 12.0).then_some([x, y])
    };
    let (from, end) = (here.along, guide.until());
    let left = |along: f32| ((end - along) / 200.0).clamp(0.0, 1.0); // it fades far away
    let near = points[guide.place()..].windows(2);
    for pair in near.take_while(|p| p[1].along < end) {
        let [a, b] = [pair[0], pair[1]];
        let (x, y) = (b.at[0] - a.at[0], b.at[1] - a.at[1]);
        let long = x.hypot(y);
        // a teleport, or an edge
        let whole = (1.0..200.0).contains(&long) && (a.at[2] - b.at[2]).abs() <= 40.0;
        if !(a.seen && b.seen && whole) {
            continue;
        }
        let (nx, ny) = (-y / long * 2.0, x / long * 2.0);
        let beside = |p: [f32; 3], s: f32| put([p[0] + nx * s, p[1] + ny * s, p[2]]);
        let corners = [
            beside(a.at, -1.0),
            beside(a.at, 1.0),
            beside(b.at, 1.0),
            beside(b.at, -1.0),
        ];
        let [Some(p), Some(q), Some(r), Some(s)] = corners else {
            continue;
        };
        let starts = ((b.along - from) / 50.0).clamp(0.0, 1.0);
        let color = faded(GOOD, 0.6 * left(b.along) * starts);
        ui.triangle([p, q, r], [color; 3]);
        ui.triangle([p, r, s], [color; 3]);
    }
    let marks = guide.marks.iter();
    let marks = marks.filter(|m| m.along >= from - 8.0 && m.along <= end);
    for (i, mark) in marks.enumerate().filter(|(_, m)| m.seen) {
        let [x, y] = mark.way;
        let at = |ahead: f32, side: f32| {
            put([
                mark.at[0] + x * ahead - y * side,
                mark.at[1] + y * ahead + x * side,
                mark.at[2] + 1.0,
            ])
        };
        let corners = (at(30.0, 0.0), at(-18.0, 22.0), at(-18.0, -22.0), at(-6.0, 0.0));
        let (Some(tip), Some(l), Some(r), Some(notch)) = corners else {
            continue;
        };
        let share = left(mark.along);
        let color = if i == 0 {
            faded(GOOD, share * 0.85)
        } else {
            faded(TEXT, share * 0.45)
        };
        ui.triangle([tip, l, notch], [color; 3]);
        ui.triangle([tip, notch, r], [color; 3]);
        if let Some(word) = put([mark.at[0], mark.at[1], mark.at[2] + 34.0]) {
            let s = style(Face::Title, 26.0, faded(WHITE, share));
            let text = format!("{:.0} {}", mark.speed, mark.key);
            let from = word[0] - ui.width(s, text.trim_end()) / 2.0;
            ui.text_shadow(s, [from, word[1]], text.trim_end());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay() -> Replay {
        let step = |i: i32| {
            let t = i as f32 * 0.01;
            let air = t.rem_euclid(0.5);
            Step {
                t,
                at: [t * 400.0, 0.0, 24.0 + air * 270.0 - 400.0 * air * air],
                velocity: [400.0, 0.0, 270.0 - 800.0 * air],
                yaw: 359.0 + t,
                keys: FORWARD | JUMP,
                ..Default::default()
            }
        };
        let run = Run {
            time: 2.0,
            steps: (0..=200).map(step).collect(),
            ..Default::default()
        };
        Replay::new(run, None, &Shape::default())
    }

    #[test]
    fn the_keys_of_a_replay() {
        let mut r = replay();
        r.advance(0.6);
        assert_eq!(r.t, 0.6);
        r.key("uparrow", false);
        assert!((r.t - (r.jumps[1].t - BEFORE)).abs() < 0.02 || r.t > 0.6);
        r.key("space", false);
        r.advance(1.0);
        assert!(r.paused && r.t < 1.1);
        r.key("3", false);
        r.key("space", true);
        r.key("space", false);
        let from = r.t;
        r.advance(0.4);
        assert!((r.t - from - 0.1).abs() < 0.001);
        r.advance(100.0);
        assert!(r.paused && r.t == r.run.end());
        r.key("space", false);
        assert!(r.t == 0.0 && !r.paused);
        r.key("downarrow", false);
        assert_eq!(r.eyes().0, [0.0, 0.0, 24.0 + EYES]);
        assert!(Replay::new(Run::default(), None, &Shape::default()).yaw_at(1.0) == 0.0);
    }
}
