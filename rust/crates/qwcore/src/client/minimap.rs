//! The map as a small see-through model from above (`viewer_map`, and the replay of a run): one picture for each map, and
//! where a place of the map falls on it.

use std::collections::BTreeMap;

use crate::world::bsp::World;
use crate::world::image::Picture;

type Vec3 = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liquid {
    None,
    Water,
    Slime,
    Lava,
    Teleporter,
}

#[derive(Clone, Copy, Debug)]
pub struct Triangle {
    pub at: [Vec3; 3],
    pub normal: Vec3,
    pub liquid: Liquid,
}

/// What the picture is made of, copied out of the map so that another thread can draw it.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub triangles: Vec<Triangle>,
    /// Where two faces of the world meet in an angle.
    pub creases: Vec<[Vec3; 2]>,
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|k| a[k] - b[k])
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `None`: no triangle at all.
fn normal([a, b, c]: [Vec3; 3]) -> Option<Vec3> {
    let (u, v) = (minus(b, a), minus(c, a));
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let long = dot(n, n).sqrt();
    (long > 0.0 && long.is_finite()).then(|| n.map(|k| k / long))
}

impl Shape {
    pub fn of(w: &World) -> Shape {
        let mut out = Shape::default();
        for faces in &w.models {
            for face in w.faces.get(faces.clone()).unwrap_or_default() {
                let texture = face.texture.and_then(|t| w.textures.get(t));
                let name = texture.map(|t| t.name.to_ascii_lowercase());
                let name = name.unwrap_or_default();
                let unseen = [b"sky".as_slice(), b"trigger", b"clip"];
                if texture.is_some_and(|t| t.item != 0)
                    || unseen.iter().any(|u| name.starts_with(u))
                {
                    continue;
                }
                let liquid = match name.first() {
                    Some(b'*') if name.starts_with(b"*lava") => Liquid::Lava,
                    Some(b'*') if name.starts_with(b"*slime") => Liquid::Slime,
                    Some(b'*') if name.starts_with(b"*tele") => Liquid::Teleporter,
                    Some(b'*') => Liquid::Water,
                    _ => Liquid::None,
                };
                let range = face.indices.start as usize..face.indices.end as usize;
                let indices = w.indices.get(range).unwrap_or_default();
                for corners in indices.as_chunks::<3>().0 {
                    let at = corners.map(|i| w.vertices.get(i as usize).map(|v| v.at));
                    if let [Some(a), Some(b), Some(c)] = at
                        && let Some(normal) = normal([a, b, c])
                    {
                        let at = [a, b, c];
                        out.triangles.push(Triangle { at, normal, liquid });
                    }
                }
            }
        }
        out.creases = creases(w);
        out
    }
}

/// A line that edges lie on, and the parts of it that faces have, each with the normal of the face.
struct Line {
    way: [f64; 3],
    base: [f64; 3],
    parts: Vec<([f64; 2], [f64; 3])>,
}

/// Of the first model, the world itself.
fn creases(w: &World) -> Vec<[Vec3; 2]> {
    let mut lines: BTreeMap<[i64; 6], Line> = BTreeMap::new();
    let world = w.models.first().cloned().unwrap_or_default();
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    for face in w.faces.get(world).unwrap_or_default() {
        let name = face.texture.and_then(|t| w.textures.get(t));
        let name = name.map_or(&[][..], |t| t.name.as_slice());
        if name.starts_with(b"*") || name.to_ascii_lowercase().starts_with(b"sky") {
            continue;
        }
        let count = (face.indices.len() / 3 + 2) as u32;
        let first = w.indices.get(face.indices.start as usize).copied();
        let corners = first.and_then(|f| w.vertices.get(f as usize..f as usize + count as usize));
        let Some(corners) = corners.filter(|_| count > 2) else {
            continue;
        };
        let corners: Vec<[f64; 3]> = corners.iter().map(|v| v.at.map(f64::from)).collect();
        let pairs = || corners.iter().zip(corners.iter().cycle().skip(1));
        // Newell's: right even where three corners are in line
        let mut n = [0.0; 3];
        for (a, b) in pairs() {
            for (k, n) in n.iter_mut().enumerate() {
                let (p, q) = ((k + 1) % 3, (k + 2) % 3);
                *n += (a[p] - b[p]) * (a[q] + b[q]);
            }
        }
        let long = dot(n, n).sqrt();
        if !(long > 0.0 && long.is_finite()) {
            continue;
        }
        let n = n.map(|k| k / long);
        for (a, b) in pairs() {
            let way: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let long = dot(way, way).sqrt();
            if !(long > 0.1 && long.is_finite()) {
                continue;
            }
            // the same way whichever face it belongs to
            let big = way
                .into_iter()
                .find(|k| k.abs() > 0.01 * long)
                .unwrap_or(1.0);
            let way = way.map(|k| k / if big < 0.0 { -long } else { long });
            let along = dot(*a, way);
            let base: [f64; 3] = std::array::from_fn(|k| a[k] - way[k] * along);
            let key = std::array::from_fn(|k| match k {
                0..3 => (way[k] * 512.0).round() as i64,
                _ => (base[k - 3] * 2.0).round() as i64,
            });
            let line = lines.entry(key).or_insert_with(|| Line {
                way,
                base,
                parts: Vec::new(),
            });
            let end = dot(*b, way);
            line.parts.push(([along.min(end), along.max(end)], n));
        }
    }
    let mut out = Vec::new();
    for line in lines.into_values() {
        let mut stops: Vec<f64> = line.parts.iter().flat_map(|p| p.0).collect();
        stops.sort_by(f64::total_cmp);
        let point = |t: f64| std::array::from_fn(|k| (line.base[k] + line.way[k] * t) as f32);
        // the crease being followed
        let mut now: Option<[f64; 2]> = None;
        let mut put = |crease: Option<[f64; 2]>| {
            if let Some([from, to]) = crease.filter(|c| c[1] - c[0] >= 0.5) {
                out.push([point(from), point(to)]);
            }
        };
        for pair in stops.windows(2) {
            let middle = (pair[0] + pair[1]) / 2.0;
            if pair[1] - pair[0] < 0.05 {
                continue;
            }
            let mut here = line
                .parts
                .iter()
                .filter(|p| p.0[0] < middle && p.0[1] > middle);
            let Some(one) = here.next() else {
                continue;
            };
            if !here.any(|p| dot(one.1, p.1) < 0.99) {
                continue;
            }
            match &mut now {
                Some(crease) if pair[0] - crease[1] <= 0.1 => crease[1] = pair[1],
                _ => put(now.replace([pair[0], pair[1]])),
            }
        }
        put(now);
    }
    out
}

/// How the map is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Radians. A tilt of a quarter turn looks straight down.
    yaw: f32,
    tilt: f32,
    /// Of the turned map, so that all of it fits in 0..1.
    middle: [f32; 2],
    scale: f32,
}

impl View {
    /// `turn` and `lean`: degrees more than the usual view of the tilted one.
    pub fn new(s: &Shape, tilted: bool, turn: f32, lean: f32) -> View {
        let mut v = View {
            yaw: 0.0,
            tilt: std::f32::consts::FRAC_PI_2,
            middle: [0.0; 2],
            scale: 1.0,
        };
        if tilted {
            v.yaw = (30.0 + turn).to_radians();
            v.tilt = (52.0 + lean).clamp(20.0, 90.0).to_radians();
        }
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in s.triangles.iter().flat_map(|t| t.at) {
            let [x, y, _] = v.turned(p);
            for (k, n) in [x, y].into_iter().enumerate() {
                low[k] = low[k].min(n);
                high[k] = high[k].max(n);
            }
        }
        if s.triangles.is_empty() {
            return v;
        }
        v.scale = 0.94 / (high[0] - low[0]).max(high[1] - low[1]).max(1.0);
        // it stands at the bottom of its square
        v.middle = [(low[0] + high[0]) / 2.0, high[1] - 0.47 / v.scale];
        v
    }

    /// Across, down, and how close to who looks.
    fn turned(&self, p: Vec3) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        let (x, y) = (p[0] * c - p[1] * s, p[0] * s + p[1] * c);
        let (s, c) = self.tilt.sin_cos();
        [x, -(y * s + p[2] * c), p[2] * s - y * c]
    }

    /// 0 to 1 across and down the picture.
    pub fn at(&self, p: Vec3) -> [f32; 2] {
        let [x, y, _] = self.turned(p);
        [
            0.5 + (x - self.middle[0]) * self.scale,
            0.5 + (y - self.middle[1]) * self.scale,
        ]
    }

    /// Radians clockwise from up, on the picture, of someone who looks that way.
    pub fn turn(&self, yaw: f32) -> f32 {
        let a = yaw.to_radians() + self.yaw;
        a.cos().atan2(a.sin() * self.tilt.sin())
    }
}

/// Multiplied by its opacity.
fn blend(texel: &mut [f32; 4], rgb: Vec3, a: f32) {
    for (k, to) in texel.iter_mut().enumerate() {
        let from = rgb.get(k).map_or(a, |c| c * a);
        *to = from + *to * (1.0 - a);
    }
}

const RAMP: [Vec3; 4] = [
    [0.09, 0.13, 0.18],
    [0.20, 0.27, 0.33],
    [0.42, 0.49, 0.53],
    [0.80, 0.84, 0.82],
];

/// The picture, `size` texels on each side. Its colours are not multiplied by the opacity.
pub fn draw(s: &Shape, v: &View, size: u32) -> Picture {
    let size = size.clamp(16, 2048) as usize;
    let n = size * 2; // drawn at twice the size, for smooth edges
    let wide = n as f32;
    let mut img = vec![[0.0_f32; 4]; n * n];
    let (tilt, yaw) = (v.tilt.sin_cos(), v.yaw.sin_cos());
    let to_viewer = [-tilt.1 * yaw.0, -tilt.1 * yaw.1, tilt.0];
    let mean = |t: &Triangle, k: usize| (t.at[0][k] + t.at[1][k] + t.at[2][k]) / 3.0;
    let near = |t: &Triangle| t.at.iter().map(|p| v.turned(*p)[2]).sum::<f32>() / 3.0;
    // the back of a wall or a ceiling is looked through
    let seen = s
        .triangles
        .iter()
        .filter(|t| dot(t.normal, to_viewer) >= 0.02);
    let mut faces: Vec<(f32, &Triangle)> = seen.map(|t| (near(t), t)).collect();
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let floors = faces.iter().filter(|f| f.1.normal[2] > 0.7);
    let mut heights: Vec<f32> = floors.map(|f| mean(f.1, 2)).collect();
    heights.sort_by(f32::total_cmp);
    let skip = heights.len() / 50;
    let low = heights.get(skip).copied().unwrap_or(0.0);
    let high = heights
        .iter()
        .rev()
        .nth(skip)
        .map_or(low + 64.0, |h| h.max(low + 64.0));
    for (_, t) in faces {
        let corners = t.at.map(|p| v.at(p).map(|k| k * wide));
        let height = ((mean(t, 2) - low) / (high - low)).clamp(0.0, 1.0) * 3.0;
        let step = (height as usize).min(2);
        let floor = t.normal[2] > 0.7;
        let part = height - step as f32;
        let dark = if floor {
            1.0
        } else {
            0.35 + 0.35 * t.normal[0].abs()
        };
        let plain = std::array::from_fn(|k| {
            (RAMP[step][k] + (RAMP[step + 1][k] - RAMP[step][k]) * part) * dark
        });
        let (rgb, alpha) = match t.liquid {
            Liquid::None => (plain, if floor { 0.84 } else { 0.62 }),
            Liquid::Water => ([0.10, 0.38, 0.78], 0.55),
            Liquid::Slime => ([0.35, 0.60, 0.08], 0.55),
            Liquid::Lava => ([0.95, 0.36, 0.06], 0.55),
            Liquid::Teleporter => ([0.62, 0.35, 0.95], 0.55),
        };
        fill(&mut img, n, corners, |texel| blend(texel, rgb, alpha));
    }
    for [a, b] in &s.creases {
        let [a, b] = [a, b].map(|p| v.at(*p).map(|k| k * wide));
        let by = [b[0] - a[0], b[1] - a[1]];
        let steps = by[0].abs().max(by[1].abs()).min(wide * 4.0) as u32;
        for i in 0..steps {
            let part = i as f32 / steps as f32;
            let [x, y] = [0, 1].map(|k| a[k] + by[k] * part);
            if x >= 0.0 && y >= 0.0 && x < wide && y < wide {
                let at = y as usize * n + x as usize;
                blend(&mut img[at], [0.80, 0.97, 0.88], 0.34);
            }
        }
    }
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)];
            let four = four.map(|(i, j)| img[(y * 2 + j) * n + x * 2 + i]);
            let sum: [f32; 4] =
                std::array::from_fn(|k| four.iter().map(|t| t[k]).sum::<f32>() / 4.0);
            let a = sum[3].min(1.0);
            let color = |k: usize| {
                if a > 0.0 {
                    ((sum[k] / a).min(1.0) * 255.0) as u8
                } else {
                    0
                }
            };
            rgba.extend([color(0), color(1), color(2), (a * 255.0) as u8]);
        }
    }
    Picture {
        size: [size as u32; 2],
        rgba,
    }
}

/// Calls `paint` for each texel whose middle is in a triangle.
fn fill(img: &mut [[f32; 4]], n: usize, p: [[f32; 2]; 3], paint: impl Fn(&mut [f32; 4])) {
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let area = cross(p[0], p[1], p[2]);
    if !(area.abs() >= 1e-6 && area.is_finite()) {
        return;
    }
    // a texel right on the line of two triangles belongs to one of them
    let sides = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
        let way = area.signum();
        let (dx, dy) = ((p[b][0] - p[a][0]) * way, (p[b][1] - p[a][1]) * way);
        (p[a], p[b], dy < 0.0 || dy == 0.0 && dx > 0.0)
    });
    let range = |k: usize| {
        let all = p.map(|c| c[k]);
        let low = all.into_iter().fold(f32::MAX, f32::min).max(0.0) as usize;
        let high = all.into_iter().fold(f32::MIN, f32::max).max(0.0) as usize + 1;
        low.min(n)..high.min(n)
    };
    for y in range(1) {
        for x in range(0) {
            let c = [x as f32 + 0.5, y as f32 + 0.5];
            let inside = sides.iter().all(|&(a, b, own)| {
                let e = cross(a, b, c) / area;
                e > 0.0 || e == 0.0 && own
            });
            if inside {
                paint(&mut img[y * n + x]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor(z: f32, liquid: Liquid) -> Shape {
        let (a, b, c, d) = (
            [0.0, 0.0, z],
            [100.0, 0.0, z],
            [100.0, 100.0, z],
            [0.0, 100.0, z],
        );
        let triangles = [[a, b, c], [a, c, d]].map(|at| Triangle {
            at,
            normal: normal(at).unwrap(),
            liquid,
        });
        Shape {
            triangles: triangles.to_vec(),
            creases: vec![[a, b]],
        }
    }

    #[test]
    fn a_floor_from_above() {
        let s = floor(0.0, Liquid::Water);
        let v = View::new(&s, false, 0.0, 0.0);
        let [x, y] = v.at([50.0, 50.0, 0.0]);
        assert!((x - 0.5).abs() < 0.01 && (y - 0.5).abs() < 0.01);
        assert!(v.at([50.0, 90.0, 0.0])[1] < 0.2, "north is up");
        let p = draw(&s, &v, 64);
        let texel = |x: usize, y: usize| &p.rgba[(y * 64 + x) * 4..][..4];
        assert_eq!(p.size, [64; 2]);
        assert_eq!(texel(32, 32)[3], 140, "each texel is painted once");
        assert!(texel(32, 32)[2] > texel(32, 32)[0] && texel(0, 0)[3] == 0);
        // looking north is up, east is a quarter turn to the right
        assert!(v.turn(90.0).abs() < 1e-3);
        assert!((v.turn(0.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        let tilted = View::new(&s, true, 0.0, 0.0);
        assert!(draw(&s, &tilted, 64).rgba.iter().any(|b| *b > 0));
    }

    #[test]
    fn odd_places_do_no_harm() {
        let mut s = floor(0.0, Liquid::None);
        s.triangles[0].at[1] = [f32::INFINITY, 1e30, f32::NAN];
        s.creases.push([[1e30; 3], [f32::NAN; 3]]);
        let v = View::new(&s, true, 0.0, 0.0);
        assert_eq!(draw(&s, &v, 32).rgba.len(), 32 * 32 * 4);
        let none = Shape::default();
        draw(&none, &View::new(&none, true, 0.0, 0.0), 16);
    }
}
