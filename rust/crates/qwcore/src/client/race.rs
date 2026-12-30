//! Speed jump: what a run was made of (where, how fast, which keys, where the mouse looked), kept to be seen again.
//!
//! The server times the run (KTX: `//ktx race start`, `cp` and `end`); the client writes down what its own player did.
//! Nothing here draws or touches the disk.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::script::{from_bytes, leading, to_bytes};
use crate::proto::text::readable;

type Vec3 = [f32; 3];

/// Units under the middle of the player, just over the floor.
const FEET: f32 = 21.0;
/// Of the way are shown so many seconds, or units if that is more.
const AHEAD: f32 = 2.2;
const FAR: f32 = 600.0;
/// Seconds between two steps; one more at every key pressed or let go.
const EVERY: f32 = 0.008;
const LONGEST: f32 = 600.0;
const MOST_STEPS: usize = 200_000;
/// The start is a place to stand on: the ping moves it a little.
const NEAR: f32 = 160.0;

fn distance(a: Vec3, b: Vec3) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    /// `Ztricks: 1st room`.
    pub name: String,
    /// The start, the places to pass, the end.
    pub nodes: Vec<Vec3>,
    /// In seconds.
    pub timeout: i32,
}

/// The words of a line; "between quotes" is one, and `//` or `#` ends the line.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() && !rest.starts_with('#') && !rest.starts_with("//") {
        let (word, after) = match rest.strip_prefix('"') {
            Some(inner) => inner.split_once('"').unwrap_or((inner, "")),
            None => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        out.push(word.to_owned());
        rest = after.trim_start();
    }
    out
}

/// `\360` stands for the character 0360, as in the console of a server.
fn title(text: &str) -> String {
    let bytes = to_bytes(text);
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = bytes.get(i) {
        let digits = bytes
            .get(i + 1..i + 4)
            .filter(|d| c == b'\\' && d.iter().all(|b| (b'0'..=b'7').contains(b)));
        if let Some(d) = digits {
            out.push(
                d.iter()
                    .fold(0_u8, |n, b| n.wrapping_mul(8).wrapping_add(b - b'0')),
            );
            i += 4;
        } else {
            out.push(c);
            i += 1;
        }
    }
    readable(&out)
}

/// `race/routes/MAP.route` of KTX.
pub fn routes(file: &[u8]) -> Vec<Route> {
    let mut out: Vec<(Route, String)> = Vec::new();
    let mut open = false;
    for line in from_bytes(file).lines() {
        let words = words(line);
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        match word(0) {
            "race_route_add_start" if out.len() < 256 => {
                out.push(Default::default());
                open = true;
            }
            "race_route_add_start" | "race_route_add_end" => open = false,
            _ => {}
        }
        let Some((route, about)) = out.last_mut().filter(|_| open) else {
            continue;
        };
        match word(0) {
            "race_add_route_node" if words.len() >= 4 && route.nodes.len() < 256 => {
                route.nodes.push([1, 2, 3].map(|i| leading(word(i)) as f32));
            }
            "race_set_route_name" if words.len() >= 2 => {
                (route.name, *about) = (title(word(1)), title(word(2)));
            }
            "race_set_route_timeout" => route.timeout = leading(word(1)) as i32,
            _ => {}
        }
    }
    // the nine courses of e1m2 are all called "e1m2": what tells them apart goes along, and their times do not mix
    let mut same: HashMap<String, usize> = HashMap::new();
    for (route, _) in &out {
        *same.entry(route.name.clone()).or_default() += 1;
    }
    for (i, (route, about)) in out.iter_mut().enumerate() {
        if same.get(&route.name).is_some_and(|n| *n > 1) {
            let number = (i + 1).to_string();
            let more = if about.is_empty() { &number } else { about };
            route.name = format!("{}: {more}", route.name);
        }
    }
    let whole = out.into_iter().map(|(r, _)| r);
    whole.filter(|r| r.nodes.len() >= 2).collect()
}

pub const FORWARD: u8 = 1;
pub const BACK: u8 = 2;
pub const LEFT: u8 = 4;
pub const RIGHT: u8 = 8;
pub const JUMP: u8 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// Seconds since the start.
    pub t: f32,
    pub at: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub keys: u8,
}

impl Step {
    /// Over the floor, units a second.
    pub fn speed(&self) -> f32 {
        self.velocity[0].hypot(self.velocity[1])
    }

    /// 1 to the right, -1 to the left; both at once push nowhere.
    pub fn side(&self) -> i32 {
        i32::from(self.keys & RIGHT != 0) - i32::from(self.keys & LEFT != 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub t: f32,
    pub speed: f32,
    pub at: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub map: String,
    pub route: String,
    pub player: String,
    /// `20261226200159`, as the server says it, or of this computer.
    pub date: String,
    /// The server's; 0: did not get to the end.
    pub time: f32,
    pub steps: Vec<Step>,
}

/// The short way round.
fn turn(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

impl Run {
    pub fn is_finished(&self) -> bool {
        self.time > 0.0
    }

    pub fn length(&self) -> f32 {
        match self.steps.last() {
            Some(last) if !self.is_finished() => last.t,
            _ => self.time,
        }
    }

    /// Of the last step.
    pub fn end(&self) -> f32 {
        self.steps.last().map_or(0.0, |s| s.t)
    }

    /// In a list: the best time first, then what did not finish, the newest first.
    pub fn order(&self, other: &Run) -> std::cmp::Ordering {
        let done = other.is_finished().cmp(&self.is_finished());
        done.then_with(|| {
            if self.is_finished() {
                self.time.total_cmp(&other.time)
            } else {
                other.date.cmp(&self.date)
            }
        })
    }

    /// Holding the key, the player leaves the floor in the very move that lands, so "on the floor" is never seen. A jump is
    /// what makes the vertical speed leap: 270 at once, which neither gravity nor a ramp does.
    pub fn jumps(&self) -> Vec<Jump> {
        let mut out: Vec<Jump> = Vec::new();
        for pair in self.steps.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let leaps = b.velocity[2] - a.velocity[2] >= 150.0 && b.velocity[2] >= 100.0;
            let again = out.last().is_some_and(|j| b.t - j.t < 0.1);
            if leaps && (a.keys | b.keys) & JUMP != 0 && !again {
                out.push(Jump {
                    t: b.t,
                    speed: b.speed(),
                    at: b.at,
                });
            }
        }
        out
    }

    /// The last step at or before `t`.
    pub fn step_at(&self, t: f32) -> usize {
        self.steps.partition_point(|s| s.t <= t).saturating_sub(1)
    }

    /// Between two steps, for a picture that moves smoothly.
    pub fn at(&self, t: f32) -> Step {
        let i = self.step_at(t);
        let Some(&s) = self.steps.get(i) else {
            return Step::default();
        };
        let Some(n) = self.steps.get(i + 1).filter(|_| t > s.t) else {
            return s;
        };
        let f = ((t - s.t) / (n.t - s.t).max(1e-6)).clamp(0.0, 1.0);
        let mix = |a: Vec3, b: Vec3| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f);
        Step {
            t,
            at: mix(s.at, n.at),
            velocity: mix(s.velocity, n.velocity),
            yaw: s.yaw + turn(s.yaw, n.yaw) * f,
            pitch: s.pitch + (n.pitch - s.pitch) * f,
            keys: s.keys,
        }
    }

    pub fn top_speed(&self) -> f32 {
        self.steps.iter().map(Step::speed).fold(0.0, f32::max)
    }

    /// The yaw of each step, without the leap from 360 to 0.
    pub fn yaws(&self) -> Vec<f32> {
        let mut now = self.steps.first().map_or(0.0, |s| s.yaw);
        let mut last = now;
        let each = self.steps.iter().map(|s| {
            now += turn(last, s.yaw);
            last = s.yaw;
            now
        });
        each.collect()
    }

    /// The file: that of the C++ client.
    pub fn serialize(&self) -> Vec<u8> {
        let clean = |t: &str| t.chars().filter(|c| *c >= ' ').collect::<String>();
        let mut out = format!(
            "qwnext run 1\nmap {}\nroute {}\nplayer {}\ndate {}\ntime {:.3}\nsteps\n",
            clean(&self.map),
            clean(&self.route),
            clean(&self.player),
            clean(&self.date),
            self.time
        );
        for s in &self.steps {
            let ([x, y, z], [a, b, c]) = (s.at, s.velocity);
            _ = writeln!(
                out,
                "{:.3} {x:.1} {y:.1} {z:.1} {a:.0} {b:.0} {c:.0} {:.2} {:.2} {}",
                s.t, s.yaw, s.pitch, s.keys
            );
        }
        out.into_bytes()
    }

    /// `None`: not a run. Of one that somebody damaged, the good part.
    pub fn parse(file: &[u8]) -> Option<Run> {
        let text = String::from_utf8_lossy(file);
        let mut lines = text.lines();
        lines.next().filter(|l| l.starts_with("qwnext run 1"))?;
        let mut r = Run::default();
        for line in lines.by_ref() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            let value = value.chars().take(256).collect::<String>();
            match key {
                "map" => r.map = value,
                "route" => r.route = value,
                "player" => r.player = value,
                "date" => r.date = value,
                "time" => r.time = value.parse().ok()?,
                "steps" => break,
                _ => {}
            }
        }
        for line in lines.take(MOST_STEPS) {
            let numbers: Result<Vec<f32>, _> = line.split_whitespace().map(str::parse).collect();
            let Ok([t, x, y, z, a, b, c, yaw, pitch, keys]) = numbers.as_deref() else {
                break;
            };
            let all = [t, x, y, z, a, b, c, yaw, pitch, keys];
            let late = r.steps.last().is_some_and(|l| *t < l.t);
            if late || all.iter().any(|n| !n.is_finite() || n.abs() > 1e7) {
                break;
            }
            r.steps.push(Step {
                t: *t,
                at: [*x, *y, *z],
                velocity: [*a, *b, *c],
                yaw: *yaw,
                pitch: *pitch,
                keys: *keys as u8 & 31,
            });
        }
        (r.time.is_finite() && r.time >= 0.0 && !r.map.is_empty()).then_some(r)
    }

    /// Nothing of the disk but a date of fourteen digits becomes the name of a file.
    pub fn has_date(&self) -> bool {
        self.date.len() == 14 && self.date.bytes().all(|b| b.is_ascii_digit())
    }
}

/// The route a run went: the one whose start is nearest to where it began; of several, the one that ends nearest.
pub fn route_of<'a>(routes: &'a [Route], run: &Run) -> Option<&'a Route> {
    let (first, last) = (run.steps.first()?.at, run.steps.last()?.at);
    let fits = routes.iter().filter_map(|r| {
        let begin = distance(first, *r.nodes.first()?);
        let end = if run.is_finished() {
            distance(last, *r.nodes.last()?)
        } else {
            0.0
        };
        (begin <= NEAR).then_some((begin + end, r))
    });
    fits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, r)| r)
}

/// The name of a course that somebody laid out: that of the known run between the same two places (the start alone while
/// `run` goes on), else a new one: `dm3`, `dm3 (2)`...
pub fn own_route(known: &[Run], run: &Run, map: &str) -> String {
    let ends = |r: &Run| Some((r.steps.first()?.at, r.steps.last()?.at));
    let mine = ends(run);
    for n in 1.. {
        let name = if n < 2 {
            map.to_owned()
        } else {
            format!("{map} ({n})")
        };
        let mut taken = false;
        for r in known.iter().filter(|r| r.route == name) {
            if let (Some(a), Some(b)) = (ends(r), mine) {
                if distance(a.0, b.0) < NEAR && (!run.is_finished() || distance(a.1, b.1) < NEAR) {
                    return name;
                }
                taken = true;
            }
        }
        if !taken {
            return name;
        }
    }
    map.to_owned()
}

/// Writes down the run of our own player.
#[derive(Debug, Default)]
pub struct Recorder {
    /// When the run that goes on began.
    began: Option<f64>,
    run: Run,
    done: Option<Run>,
}

impl Recorder {
    /// A line that the server put in the console. True: it was one of a race.
    pub fn line(&mut self, text: &str, now: f64) -> bool {
        let Some(what) = text.strip_prefix("//ktx race ") else {
            return false;
        };
        let words: Vec<&str> = what.split_whitespace().collect();
        match words.as_slice() {
            ["start", rest @ ..] => {
                self.stop(); // the server says nothing when a run fails: the next one just starts
                self.began = Some(now);
                self.run.date = rest
                    .get(2)
                    .map_or(String::new(), |d| d.chars().take(31).collect());
            }
            ["end", rest @ ..] if self.began.is_some() => {
                let time = rest.first().and_then(|t| t.parse::<f32>().ok());
                match time.filter(|t| t.is_finite() && *t > 0.0) {
                    Some(time) => {
                        self.began = None;
                        self.run.time = time;
                        self.done = Some(std::mem::take(&mut self.run));
                    }
                    None => self.stop(),
                }
            }
            _ => {}
        }
        true
    }

    /// Left the game: what there is of the run is kept as one that did not finish.
    pub fn stop(&mut self) {
        let run = std::mem::take(&mut self.run);
        // who stood there is not running: the server starts one course after the other by itself
        let first = run.steps.first().map_or([0.0; 3], |s| s.at);
        let went = run.steps.iter().any(|s| distance(s.at, first) > 64.0);
        if self.began.take().is_some() && run.length() >= 1.0 && went {
            self.done = Some(run);
        }
    }

    pub fn frame(&mut self, now: f64, step: Step) {
        let Some(began) = self.began else {
            return;
        };
        let t = (now - began) as f32;
        let first = self.run.steps.first().copied();
        let last = self.run.steps.last().copied();
        // fell or gave up: the server puts the player back at the start
        let back = first.zip(last).is_some_and(|(f, l)| {
            distance(l.at, step.at) > 200.0 && distance(f.at, step.at) < NEAR
        });
        if t > LONGEST || back {
            return self.stop();
        }
        let soon = last.is_some_and(|l| l.keys == step.keys && t - l.t < EVERY || t < l.t);
        if !soon && self.run.steps.len() < MOST_STEPS {
            self.run.steps.push(Step {
                t: t.max(0.0),
                ..step
            });
        }
    }

    pub fn is_running(&self) -> bool {
        self.began.is_some()
    }

    pub fn run(&self) -> &Run {
        &self.run
    }

    /// A run that has just ended, at the finish or not.
    pub fn take(&mut self) -> Option<Run> {
        self.done.take()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub at: Vec3,
    pub t: f32,
    /// Units from the start.
    pub along: f32,
    /// There is a floor under it; over a hole the line stops: that is to be jumped.
    ground: bool,
    pub seen: bool,
}

/// Where to jump.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub at: Vec3,
    pub along: f32,
    pub speed: f32,
    /// Where it goes.
    pub way: [f32; 2],
    /// The key it turned with.
    pub key: &'static str,
    pub seen: bool,
}

/// The way of a good run, on the floor in front of who runs now: a green line, and an arrow where to jump. Only what is near
/// and in sight.
#[derive(Clone, Debug)]
pub struct Guide {
    pub run: Run,
    pub points: Vec<Point>,
    pub marks: Vec<Mark>,
    at: usize,
    looked: f64,
}

impl Guide {
    /// `floor`: how far down the floor is under a place; `None` = none near.
    pub fn new(run: Run, floor: impl Fn(Vec3) -> Option<f32>) -> Guide {
        let land = |at: Vec3| match floor(at) {
            Some(down) => ([at[0], at[1], at[2] - down.max(0.0)], true),
            None => (at, false),
        };
        let mut points: Vec<Point> = Vec::new();
        let mut last: Option<(Vec3, f32)> = None;
        for s in &run.steps {
            let at = [s.at[0], s.at[1], s.at[2] - FEET];
            let along = match last {
                Some((l, _)) if distance(at, l) < 20.0 => continue,
                Some((l, along)) => along + (at[0] - l[0]).hypot(at[1] - l[1]),
                None => 0.0,
            };
            last = Some((at, along));
            let (at, ground) = land(at);
            points.push(Point {
                at,
                t: s.t,
                along,
                ground,
                seen: false,
            });
        }
        let mark = |j: Jump| {
            let (s, after) = (run.at(j.t), run.at(j.t + 0.2));
            let v = s.speed().max(1.0);
            let near = points.partition_point(|p| p.t <= j.t).saturating_sub(1);
            Mark {
                at: land([j.at[0], j.at[1], j.at[2] - FEET]).0,
                along: points.get(near).map_or(0.0, |p| p.along),
                speed: j.speed,
                way: [s.velocity[0] / v, s.velocity[1] / v],
                key: match after.side() {
                    -1 => "A",
                    1 => "D",
                    _ => "",
                },
                seen: false,
            }
        };
        let marks = run.jumps().into_iter().map(mark).collect();
        Guide {
            points,
            marks,
            run,
            at: 0,
            looked: f64::MIN,
        }
    }

    pub fn starts_at(&self, at: Vec3) -> bool {
        self.run
            .steps
            .first()
            .is_some_and(|s| distance(s.at, at) < NEAR)
    }

    pub fn restart(&mut self) {
        self.at = 0;
    }

    /// Which of the points is here.
    pub fn place(&self) -> usize {
        self.at
    }

    /// How far along the way is shown.
    pub fn until(&self) -> f32 {
        let Some(here) = self.points.get(self.at) else {
            return 0.0;
        };
        let ahead = self.points[self.at..].iter().find(|p| p.t > here.t + AHEAD);
        let ahead = ahead.or(self.points.last()).map_or(0.0, |p| p.along);
        ahead.max(here.along + FAR)
    }

    /// `clear`: nothing is between the eyes and that place.
    pub fn follow(&mut self, now: f64, at: Vec3, clear: impl Fn(Vec3) -> bool) {
        let soon = now >= self.looked && now - self.looked < 1.0 / 60.0;
        let Some(here) = self.points.get(self.at).filter(|_| !soon) else {
            return;
        };
        self.looked = now;
        let far = |i: &usize| {
            let p = self.points[*i].at;
            distance([p[0], p[1], p[2] + FEET], at)
        };
        let nearest = |all: std::ops::Range<usize>| all.min_by(|a, b| far(a).total_cmp(&far(b)));
        // the way may cross itself: what comes next counts, and only who is far from it is looked for everywhere
        let soon = self.points.partition_point(|p| p.t < here.t + 1.5);
        let mut best = nearest(self.at.saturating_sub(3)..soon.max(self.at + 1)).unwrap_or(self.at);
        if far(&best) > 400.0 {
            best = nearest(0..self.points.len()).unwrap_or(best);
        }
        self.at = best;
        let (from, end) = (self.points[best].along, self.until());
        for p in self.points[best..].iter_mut().take_while(|p| p.along < end) {
            p.seen = p.ground && clear(p.at);
        }
        let near = self
            .marks
            .iter_mut()
            .filter(|m| m.along > from - 30.0 && m.along < end);
        for m in near {
            m.seen = clear(m.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs forward at 400 and jumps every half second.
    fn run(seconds: f32) -> Run {
        let step = |i: i32| {
            let t = i as f32 * 0.01;
            let air = t.rem_euclid(0.5);
            Step {
                t,
                at: [t * 400.0, 0.0, 24.0 + air * 270.0 - 400.0 * air * air],
                velocity: [400.0, 0.0, 270.0 - 800.0 * air],
                yaw: 359.0 + t,
                pitch: 0.0,
                keys: FORWARD | JUMP | if t > 0.8 { LEFT } else { 0 },
            }
        };
        Run {
            map: "race1".into(),
            route: "race1".into(),
            player: "someone".into(),
            date: "20261226200159".into(),
            time: seconds,
            steps: (0..=(seconds * 100.0) as i32).map(step).collect(),
        }
    }

    #[test]
    fn a_run_comes_back_from_its_file() {
        let r = run(2.0);
        let back = Run::parse(&r.serialize()).unwrap();
        assert_eq!((back.steps.len(), &back.player), (201, &r.player));
        assert!((back.at(1.005).at[0] - 402.0).abs() < 0.2);
        assert_eq!(back.jumps().len(), 4);
        assert!((back.jumps()[0].speed - 400.0).abs() < 1.0 && back.has_date());
        assert_eq!(Run::parse(b"nothing"), None);
        assert_eq!(Run::parse(b"qwnext run 1\nmap x\ntime nan\nsteps\n"), None);
        let bad = Run::parse(b"qwnext run 1\nmap x\nsteps\n1 2\n").unwrap();
        assert!(bad.steps.is_empty() && bad.jumps().is_empty() && bad.top_speed() == 0.0);
        let yaws = Run {
            steps: [350.0, 10.0, 350.0]
                .map(|yaw| Step {
                    yaw,
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        }
        .yaws();
        assert_eq!(yaws, [350.0, 370.0, 350.0]);
    }

    #[test]
    fn courses() {
        let file = b"race_route_add_start\nrace_add_route_node 0 0 24 0 90 // here\nrace_add_route_node 800 0 24\n\
            race_set_route_name \"r\\141ce\" \"short\"\nrace_set_route_timeout 60\nrace_route_add_end\n\
            race_route_add_start\nrace_add_route_node 0 0 24\nrace_add_route_node 5000 0 24\nrace_set_route_name race \"long\"\nrace_route_add_end\n\
            race_route_add_start\nrace_add_route_node 1 1 1\nrace_route_add_end\n";
        let all = routes(file);
        let names: Vec<_> = all.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["race: short", "race: long"]);
        assert_eq!(all[0].timeout, 60);
        assert_eq!(route_of(&all, &run(2.0)).unwrap().name, "race: short");
        let far = Run {
            steps: vec![Step {
                at: [900.0; 3],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(route_of(&all, &far).is_none());
        let known = [run(2.0)];
        assert_eq!(own_route(&known, &run(2.0), "race1"), "race1");
        assert_eq!(own_route(&known, &far, "race1"), "race1 (2)");
    }

    #[test]
    fn writes_a_run_down() {
        let mut r = Recorder::default();
        assert!(!r.line("hello", 0.0));
        assert!(r.line("//ktx race start 0 0 20261226200159", 10.0) && r.is_running());
        for s in run(2.0).steps {
            r.frame(10.0 + f64::from(s.t), s);
        }
        assert!(r.line("//ktx race end 1.987", 12.0));
        let done = r.take().unwrap();
        assert_eq!((done.time, done.date.as_str()), (1.987, "20261226200159"));
        assert!(r.take().is_none() && !r.is_running());
        // put back at the start: it did not finish
        r.line("//ktx race start", 20.0);
        for s in run(2.0).steps {
            r.frame(20.0 + f64::from(s.t), s);
        }
        r.frame(22.1, run(2.0).steps[0]);
        assert!(
            r.take()
                .is_some_and(|r| !r.is_finished() && r.length() > 1.9)
        );
        // who stands is not running
        r.line("//ktx race start", 30.0);
        for i in 0..200 {
            r.frame(30.0 + f64::from(i) * 0.01, Step::default());
        }
        r.stop();
        assert!(r.take().is_none());
    }

    #[test]
    fn the_guide_goes_along() {
        let mut g = Guide::new(run(5.0), |at| (at[0] < 1000.0).then_some(at[2]));
        assert!(g.starts_at([10.0, 0.0, 24.0]) && !g.starts_at([500.0; 3]));
        assert_eq!(g.marks.len(), 10);
        assert_eq!((g.marks[0].key, g.marks[1].key), ("", "A"));
        g.follow(1.0, [400.0, 0.0, 24.0], |_| true);
        let here = g.points[g.place()];
        assert!(
            (here.at[0] - 400.0).abs() < 30.0 && here.at[2] == 0.0,
            "{here:?}"
        );
        assert!((g.until() - here.along - 880.0).abs() < 60.0);
        assert!(here.seen && !g.points.last().unwrap().seen);
        assert!(g.points.iter().all(|p| !p.seen || p.at[0] < 1000.0));
        let mut none = Guide::new(Run::default(), |_| None);
        none.follow(0.0, [0.0; 3], |_| true);
        assert_eq!(none.until(), 0.0);
    }
}
