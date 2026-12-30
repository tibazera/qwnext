//! Letters, plates and buttons for the menus and the HUD, drawn from one atlas. There are no objects: each frame says again
//! what is on the screen, and a button tells at once whether it was pressed.
//!
//! Places are in points: the screen is 1080 of them high.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use fontdue::{Font, FontSettings};
use qwcore::fs::Vfs;
use qwcore::world::image;
use qwrender::{Corner, Overlay, PictureId, Renderer};

use crate::Failure;

/// Texels on each side of the atlas.
const ATLAS: u32 = 2048;
/// Pictures given to the renderer in one frame, so that a page of them does not stop it.
const PICTURES: usize = 2;

pub const GROUND: u32 = 0x08080aff;
pub const BAR: u32 = 0x0c0c10f0;
pub const PANEL: u32 = 0x14141aff;
pub const RAISED: u32 = 0x1d1d24ff;
pub const LIFTED: u32 = 0x262630ff;
pub const LINE: u32 = 0x2a2a33ff;
pub const EDGE: u32 = 0x3a3a45ff;
pub const WHITE: u32 = 0xffffffff;
pub const TEXT: u32 = 0xedededff;
pub const SOFT: u32 = 0xbabac2ff;
pub const FAINT: u32 = 0x858590ff;
pub const ACCENT: u32 = 0xff3b1fff;
pub const HOT: u32 = 0xff5a3cff;
pub const DEEP: u32 = 0xc92a14ff;
pub const GOOD: u32 = 0x34d977ff;
pub const BAD: u32 = 0xff3050ff;
pub const WARN: u32 = 0xf5b400ff;
pub const PURPLE: u32 = 0xb06bffff;

/// The same colour, less visible.
pub fn faded(color: u32, share: f32) -> u32 {
    let alpha = (color & 0xff) as f32 * share.clamp(0.0, 1.0);
    color & !0xff | alpha as u32
}

pub fn opaque([r, g, b]: [u8; 3]) -> u32 {
    u32::from_be_bytes([r, g, b, 255])
}

/// What the renderer wants: multiplied by the opacity.
fn multiplied(color: u32) -> [u8; 4] {
    let [r, g, b, a] = color.to_be_bytes();
    let part = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
    [part(r), part(g), part(b), a]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// Large titles and numbers.
    Title,
    /// Buttons and names of things, in capitals.
    Label,
    Text,
    Bold,
    Mono,
    MonoBold,
}

const FACES: [&[u8]; 6] = [
    include_bytes!("../../../../ui/fonts/SairaCondensed-Black.ttf"),
    include_bytes!("../../../../ui/fonts/SairaCondensed-Bold.ttf"),
    include_bytes!("../../../../ui/fonts/text/IBMPlexSans-Regular.ttf"),
    include_bytes!("../../../../ui/fonts/text/IBMPlexSans-Bold.ttf"),
    include_bytes!("../../../../ui/fonts/text/JetBrainsMono-Regular.ttf"),
    include_bytes!("../../../../ui/fonts/text/JetBrainsMono-Bold.ttf"),
];
const PORTUGUESE: &str = include_str!("../../../../ui/lang/pt-BR.txt");

/// How a text is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub face: Face,
    pub size: f32,
    pub color: u32,
    /// Between the letters.
    pub gap: f32,
}

pub const fn style(face: Face, size: f32, color: u32) -> Style {
    let gap = match face {
        Face::Title | Face::Label => size * 0.06,
        _ => 0.0,
    };
    Style {
        face,
        size,
        color,
        gap,
    }
}

impl Style {
    pub const fn color(self, color: u32) -> Style {
        Style { color, ..self }
    }

    pub const fn gap(self, gap: f32) -> Style {
        Style { gap, ..self }
    }
}

/// x, y, width and height.
pub type Rect = [f32; 4];

pub fn inset([x, y, w, h]: Rect, by: f32) -> Rect {
    [x + by, y + by, w - 2.0 * by, h - 2.0 * by]
}

fn common([ax, ay, aw, ah]: Rect, [bx, by, bw, bh]: Rect) -> Rect {
    let (x, y) = (ax.max(bx), ay.max(by));
    let (right, bottom) = ((ax + aw).min(bx + bw), (ay + ah).min(by + bh));
    [x, y, (right - x).max(0.0), (bottom - y).max(0.0)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Letter(Face, char, u32),
    /// The top left quarter of a circle; of the ring of this width, when it is not 0. Both in texels.
    Quarter(u32, u32),
    /// Full in the middle and gone at the edge.
    Glow,
}

#[derive(Clone, Copy, Debug, Default)]
struct Stamp {
    /// Its place in the atlas.
    at: [u32; 2],
    size: [u32; 2],
    /// From the pen to its top left, in pixels, y down from the line of the letters.
    offset: [f32; 2],
    advance: f32,
}

/// What the mouse did since the last frame, in points.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mouse {
    pub at: [f32; 2],
    pub down: bool,
    /// Went down in this frame.
    pub pressed: bool,
    pub right_pressed: bool,
    pub wheel: f32,
}

type Decoded = (String, Option<image::Picture>);

pub struct Ui {
    fonts: Vec<Font>,
    atlas: PictureId,
    /// Shelf by shelf: where the next stamp goes, and how high this shelf is.
    next: [u32; 2],
    shelf: u32,
    stamps: HashMap<Shape, Stamp>,
    fresh: Vec<([u32; 4], Vec<u8>)>,
    pictures: HashMap<String, Option<(PictureId, [f32; 2])>>,
    ask: Sender<String>,
    answers: Receiver<Decoded>,
    pub out: Overlay,
    /// Pixels for each point.
    pub scale: f32,
    /// The screen in points.
    pub size: [f32; 2],
    pub mouse: Mouse,
    /// Nothing under a list or a field that took the mouse feels it.
    clip: Option<Rect>,
    /// How far each list is scrolled.
    scrolls: HashMap<&'static str, f32>,
    /// The bar that the mouse holds.
    pub dragged: Option<String>,
    words: HashMap<&'static str, &'static str>,
    portuguese: bool,
}

fn decode(vfs: &Vfs, name: &str) -> Option<image::Picture> {
    // the logo and the icons are in the program
    let own: Option<&[u8]> = match name {
        "logo" => Some(include_bytes!("../../../../ui/logo-next.png")),
        "icons" => Some(include_bytes!("../../../../ui/icons.png")),
        _ => None,
    };
    let file = match own {
        Some(own) => own.to_vec(),
        None => vfs.read(name)?,
    };
    if !file.starts_with(&[0xff, 0xd8]) {
        return image::load(&file);
    }
    let options = zune_jpeg::zune_core::options::DecoderOptions::default()
        .set_max_width(4096)
        .set_max_height(4096)
        .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGBA);
    let file = zune_jpeg::zune_core::bytestream::ZCursor::new(file);
    let mut jpeg = zune_jpeg::JpegDecoder::new_with_options(file, options);
    let rgba = jpeg.decode().ok()?;
    let (w, h) = jpeg.dimensions()?;
    let size = [w, h].map(|n| n as u32);
    Some(image::Picture { size, rgba })
}

impl Ui {
    pub fn new(vfs: Vfs, r: &mut Renderer) -> Result<Ui, Failure> {
        let settings = FontSettings::default();
        let fonts = FACES.iter().map(|f| Font::from_bytes(*f, settings));
        let fonts = fonts.collect::<Result<Vec<_>, _>>()?;
        let mut blank = vec![0; (ATLAS * ATLAS * 4) as usize];
        // the first texels are white, for plain areas
        for y in 0..4 {
            let row = (y * ATLAS * 4) as usize;
            blank[row..row + 16].fill(255);
        }
        let (ask, asked) = channel::<String>();
        let (answer, answers) = channel();
        std::thread::spawn(move || {
            for name in asked {
                let picture = decode(&vfs, &name);
                if answer.send((name, picture)).is_err() {
                    return;
                }
            }
        });
        let lines = PORTUGUESE.lines().filter(|l| !l.starts_with('#'));
        Ok(Ui {
            fonts,
            atlas: r.add_picture([ATLAS; 2], blank)?,
            next: [8, 0],
            shelf: 8,
            stamps: HashMap::new(),
            fresh: Vec::new(),
            pictures: HashMap::new(),
            ask,
            answers,
            out: Overlay::default(),
            scale: 1.0,
            size: [1920.0, 1080.0],
            mouse: Mouse::default(),
            clip: None,
            scrolls: HashMap::new(),
            dragged: None,
            words: lines.filter_map(|l| l.split_once(" = ")).collect(),
            portuguese: false,
        })
    }

    /// Starts a frame. `mouse` is in pixels.
    pub fn begin(&mut self, size: [u32; 2], mouse: Mouse, language: &str) {
        let [w, h] = size.map(|n| n as f32);
        self.scale = (h / 1080.0).min(w / 1440.0).max(0.4);
        self.size = [w / self.scale, h / self.scale];
        self.mouse = mouse;
        self.mouse.at = mouse.at.map(|n| n / self.scale);
        self.portuguese = language == "pt-BR";
        self.clip = None;
        self.out.clear();
        if !mouse.down {
            self.dragged = None;
        }
    }

    /// Gives the renderer the letters and pictures that this frame uses for the first time.
    pub fn end(&mut self, r: &mut Renderer) -> Result<(), Failure> {
        for (place, rgba) in self.fresh.drain(..) {
            r.update_picture(self.atlas, place, &rgba);
        }
        for (name, picture) in self.answers.try_iter().take(PICTURES) {
            let Some(mut p) = picture else {
                continue; // it stays missing
            };
            for texel in p.rgba.as_chunks_mut::<4>().0 {
                *texel = multiplied(u32::from_be_bytes(*texel));
            }
            let size = p.size.map(|n| n as f32);
            let id = r.add_picture(p.size, p.rgba)?;
            self.pictures.insert(name, Some((id, size)));
        }
        Ok(())
    }

    /// In the language of the player.
    pub fn t<'a>(&self, english: &'a str) -> &'a str {
        match self.words.get(english) {
            Some(word) if self.portuguese => word,
            _ => english,
        }
    }

    fn stamp(&mut self, shape: Shape) -> Stamp {
        if let Some(known) = self.stamps.get(&shape) {
            return *known;
        }
        let (size, opacity, offset, advance) = match shape {
            Shape::Letter(face, c, size) => {
                let font = &self.fonts[face as usize];
                let (m, bits) = font.rasterize(c, size as f32);
                let top = -(m.ymin as f32) - m.height as f32;
                let size = [m.width, m.height].map(|n| n as u32);
                (size, bits, [m.xmin as f32, top], m.advance_width)
            }
            Shape::Quarter(radius, ring) => {
                let r = radius as f32;
                let inner = if ring == 0 { -2.0 } else { r - ring as f32 };
                let bit = |i: u32| {
                    let [x, y] = [i % radius, i / radius].map(|n| r - n as f32 - 0.5);
                    let far = x.hypot(y);
                    let inside =
                        (r - far + 0.5).clamp(0.0, 1.0) * (far - inner + 0.5).clamp(0.0, 1.0);
                    (inside * 255.0) as u8
                };
                let bits = (0..radius * radius).map(bit).collect();
                ([radius; 2], bits, [0.0; 2], 0.0)
            }
            Shape::Glow => {
                let bit = |i: u32| {
                    let [x, y] = [i % 128, i / 128].map(|n| (n as f32 - 63.5) / 63.5);
                    let near = (1.0 - x.hypot(y)).clamp(0.0, 1.0);
                    (near * near * (3.0 - 2.0 * near) * 255.0) as u8
                };
                ([128; 2], (0..128 * 128).map(bit).collect(), [0.0; 2], 0.0)
            }
        };
        let at = self.place(size);
        let stamp = Stamp {
            at,
            size,
            offset,
            advance,
        };
        if size[0] * size[1] > 0 {
            let rgba = opacity.iter().flat_map(|&a| [a; 4]).collect();
            self.fresh.push(([at[0], at[1], size[0], size[1]], rgba));
        }
        self.stamps.insert(shape, stamp);
        stamp
    }

    /// A free place in the atlas. When it is full it starts again, and what was there is made anew when it is needed.
    fn place(&mut self, [w, h]: [u32; 2]) -> [u32; 2] {
        if self.next[0] + w + 1 > ATLAS {
            self.next = [0, self.next[1] + self.shelf + 1];
            self.shelf = 0;
        }
        if self.next[1] + h + 1 > ATLAS {
            self.stamps.clear();
            self.next = [0, 8];
            self.shelf = 0;
        }
        let at = self.next;
        self.next[0] += w + 1;
        self.shelf = self.shelf.max(h);
        at
    }

    /// Corners in pixels: top left, top right, bottom right, bottom left.
    fn quad(&mut self, picture: PictureId, [x, y, w, h]: Rect, part: Rect, colors: [u32; 4]) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let [s0, t0, s1, t1] = part;
        self.out.rectangle(picture, [x, y, w, h], part, [255; 4]);
        let [a, b, c, d] = colors.map(multiplied);
        let all = [a, b, c, a, c, d];
        let from = self.out.corners.len() - 6;
        let last: &mut [Corner] = &mut self.out.corners[from..];
        for (corner, color) in last.iter_mut().zip(all) {
            corner.color = color;
        }
        debug_assert!(s0.is_finite() && t0.is_finite() && s1.is_finite() && t1.is_finite());
    }

    fn stamped(&mut self, s: Stamp, at: Rect, turn: [bool; 2], color: u32) {
        let edge = ATLAS as f32;
        let [mut s0, mut t0] = s.at.map(|n| n as f32 / edge);
        let mut s1 = s0 + s.size[0] as f32 / edge;
        let mut t1 = t0 + s.size[1] as f32 / edge;
        if turn[0] {
            (s0, s1) = (s1, s0);
        }
        if turn[1] {
            (t0, t1) = (t1, t0);
        }
        self.quad(self.atlas, at, [s0, t0, s1, t1], [color; 4]);
    }

    fn pixels(&self, [x, y, w, h]: Rect) -> Rect {
        let edge = |n: f32| (n * self.scale).round();
        let (left, top) = (edge(x), edge(y));
        [left, top, edge(x + w) - left, edge(y + h) - top]
    }

    /// `at` in pixels.
    fn plain(&mut self, at: Rect, colors: [u32; 4]) {
        let white = 1.5 / ATLAS as f32;
        self.quad(self.atlas, at, [white; 4], colors);
    }

    pub fn fill(&mut self, at: Rect, color: u32) {
        let at = self.pixels(at);
        self.plain(at, [color; 4]);
    }

    /// Colours of the four corners, clockwise from the top left.
    pub fn shade(&mut self, at: Rect, colors: [u32; 4]) {
        let at = self.pixels(at);
        self.plain(at, colors);
    }

    pub fn glow(&mut self, at: Rect, color: u32) {
        let stamp = self.stamp(Shape::Glow);
        let at = self.pixels(at);
        self.stamped(stamp, at, [false; 2], color);
    }

    /// With round corners: top left, top right, bottom right, bottom left as asked.
    pub fn round_some(&mut self, at: Rect, radius: f32, which: [bool; 4], color: u32) {
        let [x, y, w, h] = self.pixels(at);
        let most = (w.min(h) / 2.0).max(1.0);
        let r = (radius * self.scale)
            .round()
            .clamp(1.0, most.floor().max(1.0));
        let stamp = self.stamp(Shape::Quarter(r as u32, 0));
        let places = [
            [x, y],
            [x + w - r, y],
            [x + w - r, y + h - r],
            [x, y + h - r],
        ];
        for (i, [x, y]) in places.into_iter().enumerate() {
            if which[i] {
                let turn = [i == 1 || i == 2, i >= 2];
                self.stamped(stamp, [x, y, r, r], turn, color);
            } else {
                self.plain([x, y, r, r], [color; 4]);
            }
        }
        self.plain([x + r, y, w - 2.0 * r, r], [color; 4]);
        self.plain([x, y + r, w, h - 2.0 * r], [color; 4]);
        self.plain([x + r, y + h - r, w - 2.0 * r, r], [color; 4]);
    }

    pub fn round(&mut self, at: Rect, radius: f32, color: u32) {
        self.round_some(at, radius, [true; 4], color);
    }

    /// Only the line around it.
    pub fn frame(&mut self, at: Rect, radius: f32, color: u32) {
        let [x, y, w, h] = self.pixels(at);
        let line = self.scale.round().max(1.0);
        let r = (radius * self.scale).round();
        let r = r.clamp(line, (w.min(h) / 2.0).floor().max(line));
        let stamp = self.stamp(Shape::Quarter(r as u32, line as u32));
        let places = [
            [x, y],
            [x + w - r, y],
            [x + w - r, y + h - r],
            [x, y + h - r],
        ];
        for (i, [x, y]) in places.into_iter().enumerate() {
            let turn = [i == 1 || i == 2, i >= 2];
            self.stamped(stamp, [x, y, r, r], turn, color);
        }
        for y in [y, y + h - line] {
            self.plain([x + r, y, w - 2.0 * r, line], [color; 4]);
        }
        for x in [x, x + w - line] {
            self.plain([x, y + r, line, h - 2.0 * r], [color; 4]);
        }
    }

    pub fn panel(&mut self, at: Rect, radius: f32, color: u32, edge: u32) {
        self.round(at, radius, color);
        self.frame(at, radius, edge);
    }

    fn texels(&self, s: Style) -> u32 {
        (s.size * self.scale).round().clamp(4.0, 400.0) as u32
    }

    pub fn width(&mut self, s: Style, text: &str) -> f32 {
        let size = self.texels(s);
        let gap = s.gap * self.scale;
        let widths = text.chars().map(|c| {
            let c = self.known(s.face, c);
            self.stamp(Shape::Letter(s.face, c, size)).advance.round() + gap
        });
        widths.sum::<f32>() / self.scale
    }

    fn known(&self, face: Face, c: char) -> char {
        if self.fonts[face as usize].has_glyph(c) {
            c
        } else {
            '?'
        }
    }

    /// `y` is the middle of the capitals. Says where it ends.
    pub fn text(&mut self, s: Style, [x, y]: [f32; 2], text: &str) -> f32 {
        let size = self.texels(s);
        let tall = self.fonts[s.face as usize].metrics('H', size as f32).height as f32;
        let line = (y * self.scale + tall / 2.0).round();
        let mut pen = x * self.scale;
        for c in text.chars() {
            let c = self.known(s.face, c);
            let stamp = self.stamp(Shape::Letter(s.face, c, size));
            let [w, h] = stamp.size.map(|n| n as f32);
            let at = [pen.round() + stamp.offset[0], line + stamp.offset[1], w, h];
            self.stamped(stamp, at, [false; 2], s.color);
            pen += stamp.advance.round() + s.gap * self.scale;
        }
        pen / self.scale
    }

    pub fn text_right(&mut self, s: Style, [x, y]: [f32; 2], text: &str) -> f32 {
        let from = x - self.width(s, text) + s.gap;
        self.text(s, [from, y], text);
        from
    }

    pub fn text_center(&mut self, s: Style, [x, y]: [f32; 2], text: &str) {
        let from = x - (self.width(s, text) - s.gap) / 2.0;
        self.text(s, [from, y], text);
    }

    /// Dark letters behind, to be read over the game.
    pub fn text_shadow(&mut self, s: Style, [x, y]: [f32; 2], text: &str) -> f32 {
        let dark = s.color(faded(0x000000d0, (s.color & 0xff) as f32 / 255.0));
        self.text(dark, [x + 1.5, y + 1.5], text);
        self.text(s, [x, y], text)
    }

    /// As much of the text as fits, with an ellipsis where it is cut.
    pub fn fitted(&mut self, s: Style, text: &str, most: f32) -> String {
        if self.width(s, text) <= most {
            return text.to_owned();
        }
        let mut wide = self.width(s, "...");
        let mut out = String::new();
        let mut letter = [0; 4];
        for c in text.chars() {
            wide += self.width(s, c.encode_utf8(&mut letter));
            if wide > most {
                break;
            }
            out.push(c);
        }
        out + "..."
    }

    pub fn text_fitted(&mut self, s: Style, at: [f32; 2], text: &str, most: f32) -> f32 {
        let text = self.fitted(s, text, most);
        self.text(s, at, &text)
    }

    /// The text broken in lines of at most this width.
    pub fn wrapped(&mut self, s: Style, text: &str, most: f32) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split(' ') {
            let line = lines.last().cloned().unwrap_or_default();
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if line.is_empty() || self.width(s, &longer) <= most {
                lines.pop();
                lines.push(longer);
            } else {
                lines.push(word.to_owned());
            }
        }
        lines
    }

    /// A picture of the game by its path, `None` until it is here or if there is none. See [`Ui::is_missing`].
    pub fn picture(&mut self, name: &str) -> Option<(PictureId, [f32; 2])> {
        if let Some(known) = self.pictures.get(name) {
            return *known;
        }
        self.pictures.insert(name.to_owned(), None);
        _ = self.ask.send(name.to_owned()); // without the thread there are no pictures
        None
    }

    /// Whole, in the middle of the place. False: not here.
    pub fn image(&mut self, name: &str, [x, y, w, h]: Rect, color: u32) -> bool {
        let Some((id, [pw, ph])) = self.picture(name) else {
            return false;
        };
        let part = (w / pw).min(h / ph);
        let (iw, ih) = (pw * part, ph * part);
        let at = self.pixels([x + (w - iw) / 2.0, y + (h - ih) / 2.0, iw, ih]);
        self.quad(id, at, [0.0, 0.0, 1.0, 1.0], [color; 4]);
        true
    }

    /// Fills the place, cut where it does not fit.
    pub fn cover(&mut self, name: &str, at: Rect, color: u32) -> bool {
        let Some((id, [pw, ph])) = self.picture(name) else {
            return false;
        };
        let [_, _, w, h] = at;
        let part = (w / pw).max(h / ph);
        let [s, t] = [(1.0 - w / (pw * part)) / 2.0, (1.0 - h / (ph * part)) / 2.0];
        let at = self.pixels(at);
        self.quad(id, at, [s, t, 1.0 - s, 1.0 - t], [color; 4]);
        true
    }

    /// Of the sheet `ui/icons.png`: column and row.
    pub fn icon(&mut self, [column, row]: [u8; 2], at: Rect, color: u32) {
        if let Some((id, _)) = self.picture("icons") {
            let [s, t] = [column, row].map(|n| f32::from(n) / 4.0);
            let at = self.pixels(at);
            self.quad(id, at, [s, t, s + 0.25, t + 0.25], [color; 4]);
        }
    }

    /// Only what is inside shows and feels the mouse, until [`Ui::unclip`].
    pub fn clip(&mut self, at: Rect) {
        self.clip = Some(at);
        let at = self.pixels(at);
        self.out.clip(Some(at));
    }

    pub fn unclip(&mut self) {
        self.clip = None;
        self.out.clip(None);
    }

    pub fn hovers(&self, at: Rect) -> bool {
        let at = self.clip.map_or(at, |clip| common(clip, at));
        let [x, y, w, h] = at;
        let [mx, my] = self.mouse.at;
        mx >= x && my >= y && mx < x + w && my < y + h
    }

    pub fn pressed(&self, at: Rect) -> bool {
        self.mouse.pressed && self.hovers(at)
    }

    /// Whether a part of a list is worth drawing.
    pub fn is_seen(&self, [_, y, _, h]: Rect) -> bool {
        self.clip
            .is_none_or(|[_, top, _, high]| y + h >= top && y <= top + high)
    }

    /// Starts a list in a place: what is put in it goes down from the answer. `high` is that of all of it, as it was in the
    /// last frame or is known. Ends with [`Ui::unclip`].
    pub fn list(&mut self, name: &'static str, at: Rect, high: f32) -> f32 {
        let [x, y, w, h] = at;
        let most = (high - h).max(0.0);
        let mut scroll = self.scrolls.get(name).copied().unwrap_or(0.0);
        if self.hovers(at) {
            scroll -= self.mouse.wheel * 90.0;
        }
        if most > 0.0 {
            let bar = (h * h / high).max(30.0);
            let room = h - bar;
            let track = [x + w - 6.0, y, 6.0, h];
            if self.pressed([x + w - 14.0, y, 14.0, h]) {
                self.dragged = Some(name.to_owned());
            }
            let held = self.dragged.as_deref() == Some(name);
            if held {
                scroll = (self.mouse.at[1] - y - bar / 2.0) / room * most;
            }
            scroll = scroll.clamp(0.0, most);
            self.round(track, 3.0, PANEL);
            let color = if held { ACCENT } else { EDGE };
            self.round(
                [x + w - 6.0, y + scroll / most * room, 6.0, bar],
                3.0,
                color,
            );
        } else {
            scroll = 0.0;
        }
        self.scrolls.insert(name, scroll);
        self.clip([x, y, w - 12.0, h]);
        y - scroll
    }

    pub fn scroll_to(&mut self, name: &'static str, to: f32) {
        self.scrolls.insert(name, to);
    }

    /// `strong`: the one that the page is for, or the one chosen.
    pub fn button(&mut self, at: Rect, label: &str, strong: bool) -> bool {
        let hot = self.hovers(at);
        let (color, edge) = match (strong, hot) {
            (true, false) => (ACCENT, HOT),
            (true, true) => (HOT, HOT),
            (false, false) => (RAISED, LINE),
            (false, true) => (LIFTED, EDGE),
        };
        self.panel(at, 6.0, color, edge);
        let [x, y, w, h] = at;
        let size = (h * 0.42).min(17.0);
        let s = style(Face::Label, size, if strong { WHITE } else { TEXT });
        let label = self.t(label).to_uppercase();
        let label = self.fitted(s, &label, w - 10.0);
        self.text_center(s, [x + w / 2.0, y + h / 2.0], &label);
        self.pressed(at)
    }

    /// A choice among a few. Says where the next goes, and whether it was pressed.
    pub fn chip(&mut self, [x, y]: [f32; 2], label: &str, on: bool) -> (f32, bool) {
        let s = style(Face::Label, 15.0, if on { WHITE } else { SOFT });
        let label = self.t(label).to_uppercase();
        let w = self.width(s, &label) + 24.0;
        let at = [x, y, w, 32.0];
        let hot = self.hovers(at);
        let (color, edge) = match (on, hot) {
            (true, _) => (0x3a1410ff, ACCENT),
            (false, true) => (RAISED, EDGE),
            (false, false) => (PANEL, LINE),
        };
        self.panel(at, 6.0, color, edge);
        self.text(s, [x + 12.0, y + 16.0], &label);
        (x + w + 6.0, self.pressed(at))
    }

    /// A field that shows what is typed. Whoever has the keys changes it.
    pub fn field(&mut self, at: Rect, name: &str, text: &str, hint: &str) {
        self.panel(at, 8.0, PANEL, LINE);
        let [x, y, w, h] = at;
        let middle = y + h / 2.0;
        let label = self.t(name).to_uppercase();
        let small = style(Face::Text, 11.0, FAINT).gap(2.0);
        let mut pen = self.text(small, [x + 14.0, middle], &label);
        pen += 12.0;
        let s = style(Face::Text, 16.0, TEXT);
        let end = self.text(s, [pen, middle], text);
        self.fill([end + 1.0, middle - 9.0, 1.5, 18.0], ACCENT);
        if text.is_empty() {
            let hint = self.t(hint);
            self.text_fitted(
                s.color(FAINT),
                [pen + 8.0, middle],
                hint,
                x + w - pen - 20.0,
            );
        }
    }

    /// A small title with a mark before it.
    pub fn section(&mut self, [x, y]: [f32; 2], label: &str) {
        self.fill([x, y - 8.0, 3.0, 16.0], ACCENT);
        let label = self.t(label).to_uppercase();
        self.text(
            style(Face::Label, 16.0, TEXT).gap(2.5),
            [x + 13.0, y],
            &label,
        );
    }
}
