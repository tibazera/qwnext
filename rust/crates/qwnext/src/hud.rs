//! What lies flat over the view, all in the letters of the game: health and ammo, prints, the score, the line of chat.
//! The real HUD comes with stage 17; this is enough to play.

use std::collections::VecDeque;

use qwcore::client::scene::is_spectator;
use qwcore::fs::Vfs;
use qwcore::fs::wad::{LETTERS, letters};
use qwcore::proto::info;
use qwcore::proto::svc::Parser;
use qwcore::world::collision::{LAVA, SLIME, WATER};
use qwrender::{Overlay, PictureId, Renderer};

/// Seconds that a line of the server stays, and one in the middle of the view.
const PRINT_TIME: f64 = 5.0;
const CENTER_TIME: f64 = 2.5;
const LINES: usize = 6;
const WHITE: [u8; 4] = [255; 4];

pub struct Hud {
    letters: PictureId,
    /// One white texel, for plain rectangles.
    white: PictureId,
    prints: VecDeque<(f64, Vec<u8>)>,
    center: (u64, f64),
    /// What tints the view after a hit and after a pickup, and the counts they were seen at.
    hurt: f64,
    bonus: f64,
    seen: (u64, u64),
    last: f64,
    frames: (f64, u32),
    fps: u32,
}

/// What the program knows and the server does not say.
#[derive(Default)]
pub struct View<'a> {
    pub now: f64,
    pub scores: bool,
    /// The line being written.
    pub chat: Option<&'a str>,
    /// Whose eyes these are, when they are not ours.
    pub watched: Option<usize>,
    /// What the eyes are in: contents of the map.
    pub inside: i32,
    pub message: Option<&'a str>,
}

struct Pen<'a> {
    out: &'a mut Overlay,
    letters: PictureId,
    white: PictureId,
    /// A letter is this large.
    cell: f32,
}

impl Pen<'_> {
    fn text(&mut self, text: &[u8], [mut x, y]: [f32; 2], size: f32) {
        let picture = self.letters;
        for &c in text {
            let at = [c % 16, c / 16].map(|n| f32::from(n) / 16.0);
            let part = [at[0], at[1], at[0] + 1.0 / 16.0, at[1] + 1.0 / 16.0];
            if c & 0x7f != b' ' {
                self.out.rectangle(picture, [x, y, size, size], part, WHITE);
            }
            x += size;
        }
    }

    fn centered(&mut self, text: &[u8], y: f32, width: f32) {
        let x = (width - text.len() as f32 * self.cell) / 2.0;
        self.text(text, [x.round(), y], self.cell);
    }

    /// `alpha` from 0 to 1.
    fn fill(&mut self, place: [f32; 4], color: [u8; 3], alpha: f32) {
        let [r, g, b] = color.map(|c| (f32::from(c) * alpha) as u8);
        let color = [r, g, b, (alpha * 255.0) as u8];
        self.out.rectangle(self.white, place, [0.0; 4], color);
    }
}

/// In the golden digits of the letters.
fn golden(n: i32) -> Vec<u8> {
    let digit = |c: u8| if c == b'-' { c } else { c - b'0' + 18 };
    n.to_string().bytes().map(digit).collect()
}

impl Hud {
    pub fn new(vfs: &Vfs, r: &mut Renderer) -> Result<Hud, crate::Failure> {
        let palette = crate::assets::palette(vfs)?;
        let picture = vfs.read("gfx.wad").and_then(|w| letters(&w, &palette));
        let picture = picture.ok_or("gfx.wad of Quake is missing or damaged")?;
        Ok(Hud {
            letters: r.add_picture([LETTERS; 2], picture)?,
            white: r.add_picture([1; 2], WHITE.to_vec())?,
            prints: VecDeque::new(),
            center: (0, 0.0),
            hurt: 0.0,
            bonus: 0.0,
            seen: (0, 0),
            last: 0.0,
            frames: (0.0, 0),
            fps: 0,
        })
    }

    pub fn print(&mut self, text: &str, now: f64) {
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            self.prints.push_back((now, line.as_bytes().to_vec()));
        }
        while self.prints.len() > LINES {
            self.prints.pop_front();
        }
    }

    /// `V_CalcBlend`: the liquid that the eyes are in, hits and pickups.
    fn tint(&mut self, pen: &mut Pen<'_>, p: &Parser, v: &View<'_>, size: [f32; 2]) {
        let past = (v.now - self.last).max(0.0);
        self.last = v.now;
        self.hurt = (self.hurt - 150.0 * past).max(0.0);
        self.bonus = (self.bonus - 100.0 * past).max(0.0);
        if p.damage_count > self.seen.0 {
            let damage = f64::from(p.damage_armor) + f64::from(p.damage_blood);
            self.hurt = (self.hurt + 3.0 * (damage * 0.5).max(10.0)).min(150.0);
        }
        if p.bonus_count > self.seen.1 {
            self.bonus = 50.0;
        }
        self.seen = (p.damage_count, p.bonus_count);
        let items = if p.stats[0] > 0 { p.stats[15] } else { 0 };
        let power = match items {
            i if i & (1 << 22) != 0 => ([0, 0, 255], 30.0),
            i if i & (1 << 20) != 0 => ([255, 255, 0], 30.0),
            i if i & (1 << 19) != 0 => ([100, 100, 100], 100.0),
            _ => ([0; 3], 0.0),
        };
        let liquid = match v.inside {
            WATER => ([130, 80, 50], 128.0),
            SLIME => ([0, 25, 5], 150.0),
            LAVA => ([255, 80, 0], 150.0),
            _ => ([0; 3], 0.0),
        };
        let blood = if p.damage_armor > 0 {
            [200, 100, 100]
        } else {
            [255, 0, 0]
        };
        let hits = [(blood, self.hurt), ([215, 186, 69], self.bonus)];
        for (color, percent) in [liquid, power].into_iter().chain(hits) {
            if percent > 0.0 {
                let whole = [0.0, 0.0, size[0], size[1]];
                pen.fill(whole, color, percent as f32 / 255.0);
            }
        }
    }

    pub fn draw(&mut self, out: &mut Overlay, p: &Parser, v: &View<'_>, size: [u32; 2]) {
        self.frames.1 += 1;
        if v.now - self.frames.0 >= 0.5 {
            let time = (v.now - self.frames.0).max(0.001);
            self.fps = (f64::from(self.frames.1) / time).round() as u32;
            self.frames = (v.now, 0);
        }
        let [w, h] = size.map(|n| n as f32);
        out.clear();
        let mut pen = Pen {
            out,
            letters: self.letters,
            white: self.white,
            cell: 8.0 * (h / 400.0).floor().max(1.0),
        };
        let cell = pen.cell;
        if let Some(message) = v.message {
            pen.centered(message.as_bytes(), (h - cell) / 2.0, w);
            return;
        }
        self.tint(&mut pen, p, v, [w, h]);

        self.prints.retain(|(at, _)| v.now - at < PRINT_TIME);
        for (i, (_, line)) in self.prints.iter().enumerate() {
            pen.text(line, [cell, cell * (i as f32 * 1.25 + 1.0)], cell);
        }
        if let Some(chat) = v.chat {
            let line = [b"say: ", chat.as_bytes(), b"_"].concat();
            pen.text(&line, [cell, cell * (LINES as f32 * 1.25 + 1.5)], cell);
        }
        let fps = format!("{} fps", self.fps);
        let x = w - (fps.len() as f32 + 1.0) * cell;
        pen.text(fps.as_bytes(), [x, cell], cell);

        if p.centerprint_count != self.center.0 {
            self.center = (p.centerprint_count, v.now);
        }
        if v.now - self.center.1 < CENTER_TIME && self.center.0 > 0 && !v.scores {
            for (i, line) in p.centerprint.split(|&c| c == b'\n').enumerate() {
                pen.centered(line, h * 0.3 + i as f32 * cell, w);
            }
        }
        if v.scores || p.intermission {
            scores(&mut pen, p, w, h);
        }
        if p.intermission {
            return;
        }
        if let Some(player) = v.watched.and_then(|s| p.players.get(s)) {
            let name = info::get(&player.userinfo, b"name");
            pen.centered(name, h - cell * 6.5, w);
        }
        let cross = [(w - cell) / 2.0, (h - cell) / 2.0].map(f32::round);
        pen.text(b"+", cross, cell);

        if p.spectator && v.watched.is_none() {
            return;
        }
        let big = cell * 3.0;
        let y = h - big - cell;
        let [health, armor, ammo] = [0, 4, 3].map(|s| golden(p.stats[s].max(0)));
        let at = |part: f32, text: &[u8]| (w * part - text.len() as f32 * big / 2.0).round();
        pen.text(&health, [at(0.5, &health), y], big);
        if p.stats[4] > 0 {
            pen.text(&armor, [at(0.35, &armor), y], big);
        }
        if p.stats[2] > 0 {
            pen.text(&ammo, [at(0.65, &ammo), y], big);
        }
        weapons(&mut pen, p, [w, h]);
    }
}

/// The weapons in the hands, by their keys, and all the ammo.
fn weapons(pen: &mut Pen<'_>, p: &Parser, [w, h]: [f32; 2]) {
    let names = [b"sg", b"bs", b"ng", b"sn", b"gl", b"rl", b"lg"];
    let cell = pen.cell;
    let mut y = h * 0.45;
    for (i, name) in names.iter().enumerate() {
        let bit = 1 << i;
        if p.stats[15] & bit == 0 {
            continue;
        }
        let mut text = vec![b'2' + i as u8, b' '];
        text.extend(name.iter());
        if p.stats[10] == bit {
            text.iter_mut().for_each(|c| *c |= 0x80); // red
            pen.fill([w - cell * 5.5, y, cell * 5.0, cell], [0; 3], 0.5);
        }
        pen.text(&text, [w - cell * 5.0, y], cell);
        y += cell * 1.5;
    }
    let ammo = [6, 7, 8, 9].map(|s| p.stats[s].clamp(0, 999));
    let line = format!("{:3} {:3} {:3} {:3}", ammo[0], ammo[1], ammo[2], ammo[3]);
    pen.text(line.as_bytes(), [w - cell * 16.0, h - cell * 1.5], cell);
}

fn scores(pen: &mut Pen<'_>, p: &Parser, w: f32, h: f32) {
    let all = p.players.iter().enumerate();
    let mut rows: Vec<_> = all.filter(|(_, p)| !p.userinfo.is_empty()).collect();
    rows.sort_by_key(|(i, player)| (is_spectator(p, *i), -player.frags));
    let cell = pen.cell;
    let wide = cell * 36.0;
    let (x, y) = (((w - wide) / 2.0).round(), (h * 0.2).round());
    let high = (rows.len() as f32 + 3.0) * cell * 1.25;
    pen.fill([x - cell, y - cell, wide + cell * 2.0, high], [0; 3], 0.7);
    let line = |i: usize| [x, y + i as f32 * cell * 1.25];
    pen.text(b"frags ping team name", line(0), cell);
    for (row, (i, player)) in rows.into_iter().enumerate() {
        let part = |key: &[u8], most: usize| {
            let mut text = info::get(&player.userinfo, key).to_vec();
            text.truncate(most);
            text
        };
        let frags = if is_spectator(p, i) {
            "spec".to_owned()
        } else {
            player.frags.to_string()
        };
        let mut text = format!("{frags:>5} {:>4} ", player.ping).into_bytes();
        let mut team = part(b"team", 4);
        team.resize(5, b' ');
        text.extend(team);
        text.extend(part(b"name", 20));
        pen.text(&text, line(row + 1), cell);
    }
}
