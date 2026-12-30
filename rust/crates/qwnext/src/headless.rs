//! What the program does without a window.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use qwcore::client::live::{Options, Session};
use qwcore::client::predict::{Predictor, solids};
use qwcore::fs::Vfs;
use qwcore::net::browser::{Browser, MASTERS};
use qwcore::proto::consts::Usercmd;
use qwcore::proto::text::readable;
use qwcore::proto::{info, svc::Parser};
use qwcore::world::collision::Collision;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn browse(masters: Vec<String>) -> Result<()> {
    let masters = if masters.is_empty() {
        MASTERS.map(str::to_owned).to_vec()
    } else {
        masters
    };
    let mut browser = Browser::search(masters, Vec::new())?;
    while browser.is_busy() {
        browser.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut up: Vec<_> = browser
        .servers()
        .iter()
        .filter_map(|s| Some((s.ping?, s)))
        .collect();
    up.sort_by_key(|(ping, _)| *ping);
    for (ping, server) in &up {
        let s = &server.status;
        println!(
            "{:<21} {:4} ms {:2}/{:<2} {:<6} {:<12} {} | {}",
            server.address.to_string(),
            ping.as_millis(),
            s.players,
            s.max_players,
            s.mode,
            s.map,
            s.name,
            s.match_status
        );
    }
    println!(
        "{} of {} servers answered",
        up.len(),
        browser.servers().len()
    );
    if up.is_empty() {
        return Err("no server answered".into());
    }
    Ok(())
}

pub struct Visit {
    pub server: String,
    pub play: bool,
    pub time: Duration,
    /// `None` = where the program is, or here.
    pub base: Option<PathBuf>,
    pub name: String,
    pub say: Option<String>,
}

/// The folder of the program when the game is there.
fn default_base() -> PathBuf {
    let program = std::env::current_exe().unwrap_or_default();
    let folder = program.parent().unwrap_or(Path::new("."));
    if folder.join("id1").is_dir() {
        folder.to_owned()
    } else {
        PathBuf::from(".")
    }
}

pub fn visit(v: Visit) -> Result<()> {
    let options = Options {
        server: v.server,
        base: v.base.unwrap_or_else(default_base),
        name: v.name,
        spectator: !v.play,
        ..Default::default()
    };
    let base = options.base.clone();
    let mut session = Session::connect(options, &AtomicBool::new(false))?;
    let mut check = Check::default();
    let mut say = v.say;
    let mut seen: Option<Instant> = None;
    let start = Instant::now();
    while start.elapsed() < v.time {
        let step = session.step(Duration::from_millis(if v.play { 5 } else { 100 }));
        for line in session.take_log() {
            println!("[{:8.3}] {:<7} {}", line.time, line.topic, line.text);
        }
        for print in session.take_prints() {
            println!("           print   {}", print.text);
        }
        step?;
        if !session.is_active() {
            seen = None;
            continue;
        }
        if let Some(text) = say.take() {
            session.command(&format!("say {text}"));
        }
        let active = *seen.get_or_insert_with(Instant::now);
        if v.play && !session.parser().spectator {
            check.step(&mut session, &base, active.elapsed().as_secs_f64())?;
        }
    }
    if !session.is_active() {
        return Err("the time ended before the game began".into());
    }
    report(&session);
    let good = !v.play || check.report();
    session.leave();
    if good {
        Ok(())
    } else {
        Err("the movement did not match the server's".into())
    }
}

fn report(session: &Session) {
    let p = session.parser();
    let map = p.models.get(1).map(|m| readable(m)).unwrap_or_default();
    let net = session.net();
    println!(
        "\n{} ({map}), ping {} ms, loss {}%, {} map changes",
        readable(&p.levelname),
        net.average.as_millis(),
        net.loss,
        session.map_changes()
    );
    for (i, player) in p
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.userinfo.is_empty())
    {
        let name = readable(info::get(&player.userinfo, b"name"));
        let watching = !info::get(&player.userinfo, b"*spectator").is_empty();
        let place = &p.player_states[i];
        let place = if watching {
            "watching".to_owned()
        } else if place.sequence != 0 {
            place.origin.map(|v| format!("{v:.0}")).join(" ")
        } else {
            "out of sight".to_owned()
        };
        println!(
            "  {:3} frags {:4} ms  {name:<16} {place}",
            player.frags, player.ping
        );
    }
}

/// Runs around, and compares where the prediction said each command would lead with what the server answered.
#[derive(Default)]
struct Check {
    /// The map, by the count of the server, and its hulls.
    map: Option<(i32, Collision)>,
    predictor: Predictor,
    predicted: BTreeMap<i32, [f32; 3]>,
    acknowledged: i32,
    first: Option<[f32; 3]>,
    farthest: f32,
    compared: u32,
    exact: u32,
    worst: f32,
}

fn load_map(p: &Parser, base: &Path) -> Result<Collision> {
    let name = p.models.get(1).ok_or("no map")?;
    let file = Vfs::new(base, &p.gamedir).read(name);
    Ok(Collision::load(&file.ok_or("the map is gone")?)?)
}

/// Forward, a new way now and then so that walls do not end it, with turns, strafes and jumps. The second press of the
/// button comes in the air and waits for the floor.
fn some_command(time: f64) -> Usercmd {
    let sway = (time * 2.2).sin();
    let beat = time % 2.0;
    let jump = beat < 0.1 || (0.3..0.9).contains(&beat);
    Usercmd {
        angles: [
            0.0,
            ((time / 1.5).floor() * 90.0 % 360.0 + 25.0 * (time * 3.0).sin()) as f32,
            0.0,
        ],
        forward: 400,
        side: if sway.abs() > 0.4 {
            400 * sway.signum() as i16
        } else {
            0
        },
        buttons: if jump { 2 } else { 0 },
        ..Default::default()
    }
}

impl Check {
    fn step(&mut self, session: &mut Session, base: &Path, time: f64) -> Result<()> {
        let p = session.parser();
        let me = p.player_states[p.playernum];
        if me.sequence == 0 {
            return Ok(());
        }
        let map = match &mut self.map {
            Some((count, map)) if *count == p.servercount => map,
            other => {
                self.predicted.clear();
                &other.insert((p.servercount, load_map(p, base)?)).1
            }
        };
        let distance = |a: [f32; 3], b: [f32; 3]| {
            let square = |k: usize| (a[k] - b[k]) * (a[k] - b[k]);
            (square(0) + square(1) + square(2)).sqrt()
        };
        let first = *self.first.get_or_insert(me.origin);
        self.farthest = self.farthest.max(distance(first, me.origin));
        let acknowledged = session.acknowledged();
        if acknowledged != self.acknowledged {
            self.acknowledged = acknowledged;
            if let Some(there) = self.predicted.get(&acknowledged) {
                let off = distance(*there, me.origin);
                self.compared += 1;
                self.exact += u32::from(off < 0.25);
                self.worst = self.worst.max(off);
                if off > 2.0 {
                    println!(
                        "           missed by {off:.1} at {time:.2} s: {there:.1?}, server {:.1?}",
                        me.origin
                    );
                }
            }
            self.predicted = self.predicted.split_off(&(acknowledged + 1));
        }
        // where the next move will lead: once it is sent, a near server answers before we look again
        session.hold(some_command(time));
        let mut pending = session.pending();
        pending.commands.push(pending.held);
        pending.sequence += 1;
        let p = session.parser();
        let s = self.predictor.own(p, map, &solids(p), &pending);
        self.predicted.insert(pending.sequence, s.origin);
        Ok(())
    }

    /// Whether it was good. A teleporter, a lift or a hit by somebody cannot be known ahead; the rest must match.
    fn report(&self) -> bool {
        println!(
            "movement: went {:.0} units; {} of {} answers within a quarter of a unit of the prediction, the worst {:.2} off",
            self.farthest, self.exact, self.compared, self.worst
        );
        self.farthest > 64.0 && self.compared > 50 && self.exact * 5 >= self.compared * 4
    }
}
