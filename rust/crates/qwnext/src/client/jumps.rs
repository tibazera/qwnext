//! Speed jump: the runs and their times, the way of the best one on the floor, the speeds at each jump, and the command that
//! puts the player on a course. The runs are in `qwnext/races/MAP/DATE.run`, the courses in the files of the server.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use qwcore::client::race::{Guide, Jump, Recorder, Route, Run, own_route, route_of, routes};
use qwcore::client::script::number_text;
use qwcore::fs::{Vfs, is_safe};

use super::Client;
use crate::localtime;
use crate::raceview::Replay;

/// Where the courses of the server may be.
const COURSES: [&str; 2] = [
    "qwnext-ktx/race/routes",
    "qwnext/server/qwnext-ktx/race/routes",
];
const RUNS: &str = "qwnext/races";
/// Maps made for this, in the order that they are shown.
const MADE: [&str; 15] = [
    "ztricks",
    "zjumps",
    "slide",
    "race",
    "hoppa",
    "escape",
    "speedrush",
    "rawspeed",
    "rampcity",
    "dungeonsurf",
    "subslide",
    "slstart",
    "2bfree",
    "shifter",
    "rj3",
];
/// Files read of one map, and bytes of one file.
const MOST_RUNS: usize = 2000;
const LARGEST: u64 = 4 << 20;
/// Runs of a course that did not finish, kept.
const UNFINISHED: usize = 5;

fn is_map(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_+[]()!".contains(c);
    (1..=60).contains(&name.len()) && name.chars().all(fits)
}

fn small_file(path: &Path) -> Option<Vec<u8>> {
    let about = std::fs::metadata(path).ok()?;
    let fits = about.is_file() && about.len() <= LARGEST;
    fits.then(|| std::fs::read(path).ok())?
}

/// The best time first.
pub fn runs_of(base: &Path, map: &str) -> Vec<Run> {
    if !is_map(map) {
        return Vec::new();
    }
    let files = std::fs::read_dir(base.join(RUNS).join(map));
    let files = files.into_iter().flatten().flatten().map(|f| f.path());
    let files = files.filter(|f| f.extension().is_some_and(|e| e == "run"));
    let runs = files.take(MOST_RUNS).filter_map(|f| small_file(&f));
    let mut runs: Vec<Run> = runs.filter_map(|f| Run::parse(&f)).collect();
    runs.sort_by(Run::order);
    runs
}

pub fn routes_of(base: &Path, map: &str) -> Vec<Route> {
    if !is_map(map) {
        return Vec::new();
    }
    let file = |f: &&str| small_file(&base.join(f).join(format!("{map}.route")));
    let file = COURSES.iter().find_map(|f| file(&f));
    file.map(|f| routes(&f)).unwrap_or_default()
}

/// A course on the page of the speed jump.
#[derive(Clone, Debug, Default)]
pub struct Course {
    pub map: String,
    pub name: String,
    /// Its number for `speedjump`; 0: one of another server.
    pub number: usize,
    pub missing: bool,
    /// The best first.
    pub runs: Vec<Run>,
}

/// All the courses that are known here: first where there are times, then the maps made for this, then those of matches, then
/// what is missing.
pub fn courses(base: &Path) -> Vec<Course> {
    let mut maps: BTreeMap<String, Vec<Run>> = BTreeMap::new();
    let names = |folder: PathBuf| {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        files.map(|f| f.path())
    };
    let stem = |f: &Path| f.file_stem().map(|s| s.to_string_lossy().into_owned());
    for folder in COURSES {
        let files = names(base.join(folder)).filter(|f| f.extension().is_some_and(|e| e == "route"));
        for map in files.filter_map(|f| stem(&f)).filter(|m| is_map(m)) {
            maps.insert(map, Vec::new());
        }
    }
    for map in names(base.join(RUNS)).filter(|f| f.is_dir()) {
        if let Some(map) = stem(&map).filter(|m| is_map(m)) {
            let runs = runs_of(base, &map);
            maps.insert(map, runs);
        }
    }
    let files = Vfs::new(base, b"");
    let mut all = Vec::new();
    for (map, mut runs) in maps {
        let missing = files.read(format!("maps/{map}.bsp")).is_none();
        let known = routes_of(base, &map);
        let mut names: Vec<(String, usize)> = Vec::new();
        for (i, route) in known.iter().enumerate() {
            names.push((route.name.clone(), i + 1));
        }
        for run in &runs {
            if !names.iter().any(|(n, _)| *n == run.route) {
                names.push((run.route.clone(), 0));
            }
        }
        for (name, number) in names {
            let (own, rest) = runs.into_iter().partition(|r| r.route == name);
            runs = rest;
            all.push(Course {
                map: map.clone(),
                name,
                number,
                missing,
                runs: own,
            });
        }
    }
    all.sort_by_key(|c| {
        let made = MADE.iter().position(|m| c.map.starts_with(m));
        if c.missing {
            (3, 0)
        } else if !c.runs.is_empty() {
            (0, 0)
        } else {
            (if made.is_some() { 1 } else { 2 }, made.unwrap_or(0))
        }
    });
    all
}

/// The way to a course: one step at a time, each after the answer to the last.
#[derive(Default)]
struct Going {
    map: String,
    route: i32,
    /// The course that the server is on; below 0: not in race mode.
    now: i32,
    tries: u32,
    next: f64,
}

#[derive(Default)]
struct Live {
    jumps: Vec<Jump>,
    best: Vec<Jump>,
    /// The best was looked for.
    known: bool,
    next: f64,
    until: f64,
}

#[derive(Default)]
pub struct Jumps {
    recorder: Recorder,
    /// The map of the run that goes on.
    map: String,
    live: Live,
    going: Going,
    /// We stand at the start of a course.
    lined: bool,
    pub guide: Option<Guide>,
    /// The course of the guide, or the one that was looked for.
    guide_name: String,
    guide_known: bool,
    guide_coming: Option<Receiver<Option<Run>>>,
    watch: Option<(String, String)>,
    pub replay: Option<Replay>,
    /// The course that the page shows.
    pub pick: Option<(String, String)>,
    /// Goes up when a run was written.
    pub changes: u32,
}

/// A run by its date, or by its place in the list.
fn named(runs: Vec<Run>, which: &str) -> Option<Run> {
    let place = which.parse::<usize>().ok().filter(|_| which.len() < 6);
    let mut all = runs.into_iter().enumerate();
    all.find(|(i, r)| Some(i + 1) == place || r.date == which)
        .map(|(_, r)| r)
}

/// What the end of a run says.
fn verdict(run: &Run, best: Option<f32>) -> String {
    let time = run.time;
    match best {
        _ if !run.is_finished() => format!("{:.1} s, did not finish", run.length()),
        None => format!("{time:.3}, the first time here"),
        Some(best) if time < best => format!("{time:.3}, your new record by {:.3}", best - time),
        Some(best) => format!("{time:.3}, behind your record by {:.3}", time - best),
    }
}

impl Client {
    fn map_here(&self) -> String {
        let game = self.game.as_ref().filter(|g| g.is_shown());
        game.map_or(String::new(), |g| g.map_name())
    }

    /// `races`, `race_watch`, `race_pick` and `speedjump`.
    pub(super) fn jump_command(&mut self, words: &[String]) {
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        let base = self.setup.base.clone();
        let map = if word(1).is_empty() {
            self.map_here()
        } else {
            word(1).to_owned()
        };
        match word(0).to_ascii_lowercase().as_str() {
            "race_pick" => {
                if words.len() == 3 {
                    self.jumps.pick = Some((map, word(2).to_owned()));
                }
            }
            "races" => {
                if !is_map(&map) {
                    return self.shell.console.print("usage: races MAP");
                }
                let runs = runs_of(&base, &map);
                for (i, r) in runs.iter().enumerate() {
                    let line = format!(
                        "{:3} {:9.3}{}  top speed {:4.0}  {} jumps  {}",
                        i + 1,
                        r.length(),
                        if r.is_finished() {
                            ""
                        } else {
                            " (not finished)"
                        },
                        r.top_speed(),
                        r.jumps().len(),
                        r.route
                    );
                    self.shell.console.print(&line);
                }
                if runs.is_empty() {
                    let line = format!("no times on {map} yet");
                    self.shell.console.print(&line);
                }
            }
            "race_watch" => {
                if word(1) == "off" {
                    return self.leave_replay();
                }
                let which = if word(2).is_empty() { "1" } else { word(2) };
                if named(runs_of(&base, &map), which).is_none() {
                    let line = "usage: race_watch MAP [PLACE]; races MAP lists them";
                    return self.shell.console.print(line);
                }
                if self.map_here() != map {
                    self.shell.add(&format!("map {map}"));
                }
                self.jumps.watch = Some((map, which.to_owned()));
                self.menu.close();
                self.writes = None;
            }
            _ => self.go_to_course(&map, word(2).parse().unwrap_or(1)),
        }
    }

    fn go_to_course(&mut self, map: &str, route: usize) {
        let known = routes_of(&self.setup.base, map);
        if route < 1 || route > known.len() {
            let line = if known.is_empty() {
                "usage: speedjump MAP [COURSE]".to_owned()
            } else {
                format!("{map} has these courses:")
            };
            self.shell.console.print(&line);
            for (i, r) in known.iter().enumerate() {
                let line = format!("  {}  {}", i + 1, r.name);
                self.shell.console.print(&line);
            }
            return;
        }
        let here = self.map_here() == map && self.game.as_ref().is_some_and(|g| g.plays());
        let going = &mut self.jumps.going;
        if !here {
            self.shell.add(&format!("map {map}"));
            going.now = 0;
        } else if going.now != route as i32 {
            // the course only changes with nobody in the line-up
            self.shell.add("race_break");
        }
        going.map = map.to_owned();
        going.route = route as i32;
        going.tries = 0;
        going.next = 0.0;
        self.jumps.replay = None;
        self.menu.close();
        self.writes = None;
    }

    pub(super) fn leave_replay(&mut self) {
        if self.jumps.replay.take().is_some() && self.jumps.lined {
            self.shell.add("race_ready");
        }
        self.jumps.watch = None;
        if let Some(game) = &mut self.game {
            game.look_from(None);
        }
    }

    /// A key while a run is seen again. False: it is not one of its.
    pub(super) fn replay_key(&mut self, name: &str, repeat: bool) -> bool {
        let Some(replay) = &mut self.jumps.replay else {
            return false;
        };
        match name {
            "escape" => self.leave_replay(),
            _ => replay.key(name, repeat),
        }
        true
    }

    /// After the game moved.
    pub(super) fn jump_frame(&mut self, past: f32) {
        let now = self.now();
        let Some(game) = &mut self.game else {
            self.jumps.recorder.stop();
            if let Some(run) = self.jumps.recorder.take() {
                self.run_ends(run, now);
            }
            let (pick, changes) = (self.jumps.pick.take(), self.jumps.changes);
            let (watch, going) = (
                self.jumps.watch.take(),
                std::mem::take(&mut self.jumps.going),
            );
            self.jumps = Jumps {
                pick,
                changes,
                watch,
                going,
                ..Default::default()
            };
            return;
        };
        let (plays, map) = (game.plays(), game.map_name());
        let step = game.step(&self.shell.play);
        let lines = game.session().map(|s| s.take_race_lines());
        for line in lines.unwrap_or_default() {
            self.jumps.recorder.line(&line, now);
        }
        if self.jumps.recorder.is_running() && self.jumps.recorder.run().steps.len() < 3 {
            self.jumps.map.clone_from(&map);
        }
        if plays {
            self.jumps.recorder.frame(now, step);
        }
        if let Some(course) = self.hud.feed.course.take() {
            self.jumps.going.now = course;
        }
        self.approach(plays, &map, now);
        self.keep_speeds(&map, now);
        if let Some(run) = self.jumps.recorder.take() {
            self.run_ends(run, now);
        }
        self.start_replay(&map);
        self.follow_guide(plays, &map, step.at, now);
        if let Some(replay) = &mut self.jumps.replay {
            if !self.menu.is_open() && self.writes.is_none() {
                replay.advance(past);
            }
            let eyes = replay.eyes();
            if let Some(game) = &mut self.game {
                game.look_from(Some(eyes));
            }
        }
    }

    /// Race mode, then the course, then the line-up.
    fn approach(&mut self, plays: bool, map: &str, now: f64) {
        let ready = self.shell.server_aliases.contains_key("race_ready");
        let going = &mut self.jumps.going;
        if going.map.is_empty() || !plays || going.map != map || now < going.next || !ready {
            return;
        }
        going.next = now + 0.4;
        going.tries += 1;
        if going.tries > 40 {
            going.map.clear();
            let line = "speedjump: the server does not start the course";
            return self.shell.console.print(line);
        }
        let line = if going.now < 0 {
            going.next = now + 1.5; // it loads the map again
            going.now = 0;
            "botcmd disable; race"
        } else if going.now == 0 {
            "race_show_route"
        } else if going.now != going.route {
            "race_route_switch"
        } else {
            let known = routes_of(&self.setup.base, map);
            let route = known.get(going.route as usize - 1);
            let name = route.map_or(String::new(), |r| r.name.clone());
            going.map.clear();
            self.jumps.lined = true;
            self.jumps.guide = None;
            self.jumps.guide_name.clone_from(&name);
            self.find_guide(map, name, None);
            "race_ready"
        };
        self.shell.add(line);
    }

    /// The best run of a course, read beside the frames. Without a name: of the course that starts here.
    fn find_guide(&mut self, map: &str, name: String, at: Option<[f32; 3]>) {
        if self.jumps.guide_coming.is_some() || !self.shell.config.is_on("race_guide") {
            return;
        }
        self.jumps.guide_known = true;
        let (send, coming) = channel();
        self.jumps.guide_coming = Some(coming);
        let (base, map) = (self.setup.base.clone(), map.to_owned());
        std::thread::spawn(move || {
            let runs = runs_of(&base, &map);
            let mut here = Run::default();
            here.steps.push(qwcore::client::race::Step {
                at: at.unwrap_or_default(),
                ..Default::default()
            });
            let name = if name.is_empty() {
                let known = routes_of(&base, &map);
                let known = route_of(&known, &here).map(|r| r.name.clone());
                known.unwrap_or_else(|| own_route(&runs, &here, &map))
            } else {
                name
            };
            let best = runs
                .into_iter()
                .find(|r| r.is_finished() && r.route == name);
            send.send(best)
        });
    }

    fn follow_guide(&mut self, plays: bool, map: &str, at: [f32; 3], now: f64) {
        let coming = self.jumps.guide_coming.as_ref();
        if let Some(run) = coming.and_then(|c| c.try_recv().ok()) {
            self.jumps.guide_coming = None;
            if let Some((run, game)) = run.filter(|r| r.map == map).zip(self.game.as_ref()) {
                let who = format!("{}: {}, {:.3}", self.ui.t("Green line"), run.player, run.time);
                self.hud.say(&who, game.clock());
                self.jumps.guide = Some(Guide::new(run, |at| game.floor(at)));
            }
        }
        let running = self.jumps.recorder.is_running();
        if !plays || !(self.jumps.lined || running) || !self.shell.config.is_on("race_guide") {
            return;
        }
        if running && self.jumps.recorder.run().steps.len() < 3 {
            if self.jumps.guide.as_ref().is_some_and(|g| !g.starts_at(at)) {
                self.jumps.guide = None;
                self.jumps.guide_known = false;
                self.jumps.guide_name.clear();
            }
            match &mut self.jumps.guide {
                Some(guide) => guide.restart(),
                None if !self.jumps.guide_known => {
                    let name = self.jumps.guide_name.clone();
                    self.find_guide(map, name, Some(at));
                }
                None => {}
            }
        }
        if !running && self.jumps.guide_coming.is_none() && self.jumps.guide.is_none() {
            self.jumps.guide_known = false;
        }
        if let Some((guide, game)) = self.jumps.guide.as_mut().zip(self.game.as_ref()) {
            guide.follow(now, at, |p| game.is_clear(p));
        }
    }

    /// The speed at each jump, against those of the record.
    fn keep_speeds(&mut self, map: &str, now: f64) {
        let run = self.jumps.recorder.run();
        let live = &mut self.jumps.live;
        let wanted = self.shell.config.is_on("race_speeds");
        if !self.jumps.recorder.is_running() || !wanted || now < live.next {
            return;
        }
        if run.steps.len() < 3 {
            *live = Live::default();
        }
        live.next = now + 0.05;
        live.until = now + 6.0; // it stays a little after the end
        live.jumps = run.jumps();
        // at the first jump: reading the files is not for the start
        if !live.known && !live.jumps.is_empty() {
            live.known = true;
            let base = &self.setup.base;
            let known = runs_of(base, map);
            let routes = routes_of(base, map);
            let route = route_of(&routes, run).map(|r| r.name.clone());
            let route = route.unwrap_or_else(|| own_route(&known, run, map));
            let best = known.iter().find(|r| r.is_finished() && r.route == route);
            live.best = best.map(Run::jumps).unwrap_or_default();
        }
    }

    fn run_ends(&mut self, mut run: Run, now: f64) {
        if run.steps.len() < 2 || !self.shell.config.is_on("race_save") {
            return;
        }
        let base = self.setup.base.clone();
        run.map.clone_from(&self.jumps.map);
        self.shell.config.text("name").clone_into(&mut run.player);
        if !is_map(&run.map) || !is_safe(run.map.as_bytes()) {
            return;
        }
        let known = runs_of(&base, &run.map);
        let routes = routes_of(&base, &run.map);
        let route = route_of(&routes, &run).map(|r| r.name.clone());
        run.route = route.unwrap_or_else(|| own_route(&known, &run, &run.map));
        if !run.has_date() {
            let [y, mo, d, h, mi, s] = localtime::now();
            run.date = format!("{y:04}{mo:02}{d:02}{h:02}{mi:02}{s:02}");
        }
        let same = |r: &&Run| r.route == run.route;
        let best = known.iter().filter(same).find(|r| r.is_finished());
        let best = best.map(|r| r.time);
        let line = format!("{}: {}", run.route, verdict(&run, best));
        self.shell.console.print(&line);
        let speeds: Vec<_> = run.jumps().iter().map(|j| j.speed.round()).collect();
        if !speeds.is_empty() {
            let speeds = speeds.iter().map(|&s| number_text(s.into()));
            let speeds: Vec<_> = speeds.collect();
            let line = format!("speed at each jump: {}", speeds.join(" "));
            self.shell.console.print(&line);
        }
        let folder = base.join(RUNS).join(&run.map);
        let file = folder.join(format!("{}.run", run.date));
        let written = std::fs::create_dir_all(&folder);
        if let Err(e) = written.and_then(|()| std::fs::write(&file, run.serialize())) {
            let line = format!("{}: {e}", file.display());
            return self.shell.console.print(&line);
        }
        // of those that did not finish, the last ones stay
        let old = known.iter().filter(same).filter(|r| !r.is_finished());
        let mut old: Vec<&Run> = old.filter(|r| r.has_date() && r.date != run.date).collect();
        old.sort_by(|a, b| b.date.cmp(&a.date));
        let keep = UNFINISHED - usize::from(!run.is_finished());
        for run in old.into_iter().skip(keep) {
            // one that stays is only one more in the list
            _ = std::fs::remove_file(folder.join(format!("{}.run", run.date)));
        }
        if run.is_finished() && best.is_none_or(|b| run.time < b) {
            // the next try follows this one
            self.jumps.guide = None;
            self.jumps.guide_known = false;
            self.jumps.guide_name.clone_from(&run.route);
        }
        self.jumps.pick = Some((run.map.clone(), run.route.clone()));
        self.jumps.changes += 1;
        let took = if run.is_finished() {
            format!("{:.3}", run.time)
        } else {
            format!("{}: {:.1} s", self.ui.t("Did not finish"), run.length())
        };
        let text = format!("{took}. {}", self.ui.t("races lists your times"));
        let clock = self.game.as_ref().map_or(now, |g| g.clock());
        self.hud.say(&text, clock);
    }

    fn start_replay(&mut self, map: &str) {
        let wanted = self.jumps.watch.as_ref();
        if wanted.is_none_or(|(m, _)| m != map) {
            return;
        }
        let Some(shape) = self.game.as_ref().and_then(|g| g.shape()) else {
            return;
        };
        let Some((_, which)) = self.jumps.watch.take() else {
            return;
        };
        let runs = runs_of(&self.setup.base, map);
        let Some(run) = named(runs.clone(), &which) else {
            return;
        };
        // the record of the same course, unless it is the run itself: then the one after it
        let mut others = runs.into_iter();
        let other =
            others.find(|r| r.is_finished() && r.route == run.route && r.date != run.date);
        self.jumps.replay = Some(Replay::new(run, other, &shape));
        self.menu.close();
        if self.jumps.lined {
            self.shell.add("race_break"); // or the countdown goes on under the replay
        }
    }

    /// Over the game, under the menu.
    pub(super) fn draw_jumps(&mut self) {
        let now = self.now();
        let Client {
            ui, jumps, game, shell, ..
        } = self;
        if let Some(replay) = &jumps.replay {
            return replay.draw(ui);
        }
        let Some(game) = game else { return };
        let running = jumps.recorder.is_running();
        if (jumps.lined || running)
            && shell.config.is_on("race_guide")
            && let Some(guide) = &jumps.guide
        {
            let size = ui.size;
            crate::raceview::draw_guide(ui, guide, &|at| game.project(size, at));
        }
        let live = &jumps.live;
        if now < live.until && shell.config.is_on("race_speeds") && !live.jumps.is_empty() {
            let at = [ui.size[0] - 18.0, ui.size[1] * 0.2];
            let theirs = (!live.best.is_empty()).then_some((live.best.as_slice(), "record"));
            let rows = live.jumps.len().min(12);
            crate::raceview::draw_speeds(ui, at, &live.jumps, theirs, f32::MAX, rows);
        }
    }
}

/// The maps whose runs are seen in the page, without repetition.
pub fn count_maps(all: &[Course]) -> usize {
    all.iter().map(|c| &c.map).collect::<HashSet<_>>().len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use qwcore::client::race::Step;

    fn run(time: f32, date: &str) -> Run {
        let step = |i: i32| Step {
            t: i as f32 * 0.1,
            at: [i as f32 * 40.0, 0.0, 24.0],
            velocity: [400.0, 0.0, 0.0],
            ..Default::default()
        };
        Run {
            map: "race1".into(),
            route: "race1: a".into(),
            player: "x".into(),
            date: date.into(),
            time,
            steps: (0..20).map(step).collect(),
        }
    }

    #[test]
    fn what_a_run_says() {
        assert_eq!(verdict(&run(2.0, ""), None), "2.000, the first time here");
        assert_eq!(
            verdict(&run(2.0, ""), Some(2.5)),
            "2.000, your new record by 0.500"
        );
        assert!(verdict(&run(3.0, ""), Some(2.5)).contains("behind"));
        assert!(verdict(&run(0.0, ""), None).contains("did not finish"));
    }

    #[test]
    fn runs_by_name() {
        let all = || vec![run(1.0, "20260101000000"), run(2.0, "20260102000000")];
        assert_eq!(named(all(), "2").unwrap().time, 2.0);
        assert_eq!(named(all(), "20260101000000").unwrap().time, 1.0);
        assert!(named(all(), "3").is_none() && named(all(), "x").is_none());
    }

    #[test]
    fn courses_and_their_times() {
        let base = std::env::temp_dir().join(format!("qwnext-races-{}", std::process::id()));
        let folder = base.join(RUNS).join("race1");
        std::fs::create_dir_all(&folder).unwrap();
        for r in [
            run(2.5, "20260101000000"),
            run(2.0, "20260102000000"),
            run(0.0, "20260103000000"),
        ] {
            std::fs::write(folder.join(format!("{}.run", r.date)), r.serialize()).unwrap();
        }
        std::fs::write(folder.join("broken.run"), b"\xff\xfe").unwrap();
        let runs = runs_of(&base, "race1");
        let times: Vec<f32> = runs.iter().map(|r| r.time).collect();
        assert_eq!(times, [2.0, 2.5, 0.0]);
        assert!(runs_of(&base, "../race1").is_empty());
        let all = courses(&base);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].runs.len(), all[0].missing), (3, true));
        assert_eq!(count_maps(&all), 1);
        std::fs::remove_dir_all(base).unwrap();
    }
}
