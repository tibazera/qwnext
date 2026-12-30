//! What the finishing touches want to know of a map: its edges, its sky, its lamps, and what lies under water.

use std::collections::BTreeMap;
use std::ops::Range;

use super::bsp::{Face, Texture, Vertex, World};
use super::collision::{Collision, SLIME, SOLID, WATER};
use super::texture::{Palette, Surface, shines, surface};
use super::{Vec3, dot};

/// A place on the map that gives light, by its texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub at: Vec3,
    pub normal: Vec3,
    pub size: f32,
    pub color: [u8; 3],
}

const MOST_LAMPS: usize = 1024;
/// What [`mark_wet`] adds to the first coordinate of the lightmap: `world.frag` takes it away again.
const WET: f32 = 2.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// Of each model of the map, the lines where two of its faces meet at an angle.
    pub creases: Vec<Vec<[Vec3; 2]>>,
    /// The triangles of the sky.
    pub sky: Vec<[Vec3; 3]>,
    pub lamps: Vec<Lamp>,
}

impl Extras {
    pub fn of(world: &World, palette: &Palette) -> Extras {
        let models = world.models.iter();
        Extras {
            creases: models.map(|m| creases(world, m.clone())).collect(),
            sky: sky_triangles(world),
            lamps: lamps(world, palette),
        }
    }
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3])
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn texture_of<'a>(world: &'a World, face: &Face) -> Option<&'a Texture> {
    world.textures.get(face.texture?)
}

fn kind_of(world: &World, face: &Face) -> Surface {
    texture_of(world, face).map_or(Surface::Wall, |t| surface(&t.name))
}

/// The triangles of a face, each with its three corners.
fn triangles<'a>(world: &'a World, face: &Face) -> impl Iterator<Item = [&'a Vertex; 3]> {
    let own = world
        .indices
        .get(face.indices.start as usize..face.indices.end as usize);
    let own = own.unwrap_or_default().as_chunks::<3>().0;
    own.iter().filter_map(|t| {
        let [a, b, c] = t.map(|i| world.vertices.get(i as usize));
        Some([a?, b?, c?])
    })
}

type Fine = [f64; 3];

fn dot2(a: Fine, b: Fine) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The edges of faces that lie on one endless line.
struct Line {
    way: Fine,
    base: Fine,
    /// From, to, and which way the face looks.
    parts: Vec<(f64, f64, Fine)>,
}

impl Line {
    /// The pieces of it where two faces meet at an angle.
    fn sharp(&self, out: &mut Vec<[Vec3; 2]>) {
        let mut stops: Vec<f64> = self.parts.iter().flat_map(|p| [p.0, p.1]).collect();
        stops.sort_by(f64::total_cmp);
        let mut put = |from: f64, to: f64| {
            if to - from >= 0.5 {
                let at = |t: f64| [0, 1, 2].map(|k| (self.base[k] + self.way[k] * t) as f32);
                out.push([at(from), at(to)]);
            }
        };
        let (mut from, mut to) = (0.0, -1.0);
        for s in stops.windows(2) {
            if s[1] - s[0] < 0.05 {
                continue;
            }
            let middle = (s[0] + s[1]) / 2.0;
            let mut here = self.parts.iter().filter(|p| p.0 < middle && p.1 > middle);
            let Some(one) = here.next() else { continue };
            if !here.any(|p| dot2(one.2, p.2) < 0.99) {
                continue;
            }
            if s[0] - to > 0.1 {
                put(from, to);
                from = s[0];
            }
            to = s[1];
        }
        put(from, to);
    }
}

fn creases(world: &World, faces: Range<usize>) -> Vec<[Vec3; 2]> {
    let mut lines: BTreeMap<[i64; 6], Line> = BTreeMap::new();
    for face in world.faces.get(faces).unwrap_or_default() {
        if face.indices.len() < 3 || matches!(kind_of(world, face), Surface::Liquid | Surface::Sky)
        {
            continue;
        }
        // a fan: its corners lie in a row
        let first = world.indices.get(face.indices.start as usize);
        let first = first.map_or(0, |&i| i as usize);
        let own = world
            .vertices
            .get(first..first + face.indices.len() / 3 + 2);
        let own: Vec<Fine> = own
            .unwrap_or_default()
            .iter()
            .map(|v| v.at.map(f64::from))
            .collect();
        let sides = || own.iter().zip(own.iter().cycle().skip(1));
        // Newell's: right even where three corners are in line
        let mut normal = [0.0; 3];
        for (a, b) in sides() {
            for (k, n) in normal.iter_mut().enumerate() {
                let (i, j) = ((k + 1) % 3, (k + 2) % 3);
                *n += (a[i] - b[i]) * (a[j] + b[j]);
            }
        }
        let long = dot2(normal, normal).sqrt();
        if long.is_nan() || long <= 0.0 {
            continue;
        }
        let normal = normal.map(|n| n / long);
        for (a, b) in sides() {
            let way = [0, 1, 2].map(|k| b[k] - a[k]);
            let long = dot2(way, way).sqrt();
            if long.is_nan() || long <= 0.1 {
                continue;
            }
            // the same way whichever face it belongs to
            let main = way
                .iter()
                .find(|v| v.abs() > 0.01 * long)
                .unwrap_or(&way[2]);
            let long = if *main < 0.0 { -long } else { long };
            let way = way.map(|v| v / long);
            let along = dot2(*a, way);
            let base = [0, 1, 2].map(|k| a[k] - way[k] * along);
            let near = |v: f64, fine: f64| (v * fine).round() as i64;
            let key = std::array::from_fn(|k| {
                if k < 3 {
                    near(way[k], 512.0)
                } else {
                    near(base[k - 3], 2.0)
                }
            });
            let line = lines.entry(key).or_insert(Line {
                way,
                base,
                parts: Vec::new(),
            });
            let end = dot2(*b, way);
            line.parts.push((along.min(end), along.max(end), normal));
        }
    }
    let mut out = Vec::new();
    lines.values().for_each(|line| line.sharp(&mut out));
    out
}

fn of_the_map(world: &World) -> &[Face] {
    let faces = world
        .models
        .first()
        .and_then(|m| world.faces.get(m.clone()));
    faces.unwrap_or_default()
}

fn sky_triangles(world: &World) -> Vec<[Vec3; 3]> {
    let faces = of_the_map(world).iter();
    let faces = faces.filter(|f| kind_of(world, f) == Surface::Sky);
    faces
        .flat_map(|f| triangles(world, f).map(|t| t.map(|v| v.at)))
        .collect()
}

/// The colour of what shines by itself in a part (0 to 1) of a texture. `None`: a lamp that is off.
fn bright_color(t: &Texture, palette: &Palette, from: f32, to: f32) -> Option<[u8; 3]> {
    let (wide, high) = (t.width as usize, t.height as usize);
    let row = |part: f32| ((part * high as f32) as usize * wide).min(t.pixels.len());
    let step = (wide * high / 16384).max(1) | 1;
    let (mut sum, mut seen, mut lit) = ([0.0f32; 3], 0, 0);
    for &c in t.pixels[row(from)..row(to)].iter().step_by(step) {
        seen += 1;
        if !shines(c) {
            continue;
        }
        lit += 1;
        let rgb = palette[usize::from(c)].map(f32::from);
        let bright = rgb.iter().sum::<f32>() / 765.0;
        (0..3).for_each(|k| sum[k] += bright * bright * rgb[k]);
    }
    let most = sum.iter().copied().fold(0.0, f32::max);
    (lit * 100 >= seen && most > 0.0).then(|| sum.map(|v| (v / most * 255.0) as u8))
}

fn lamps(world: &World, palette: &Palette) -> Vec<Lamp> {
    let mut out: Vec<Lamp> = Vec::new();
    for face in of_the_map(world) {
        let Some(t) = texture_of(world, face) else {
            continue;
        };
        let name = t.name.to_ascii_lowercase();
        let light = name.windows(5).any(|w| w == b"light");
        if !light || t.width == 0 || t.height == 0 || surface(&t.name) != Surface::Wall {
            continue;
        }
        // the lamp is in the middle of the picture, or of each half of a tall one, each time that it repeats
        let (tw, th) = (t.width as f32, t.height as f32);
        let two = t.height >= t.width * 4;
        let part = if two { th / 2.0 } else { th };
        let colors = [
            bright_color(t, palette, 0.0, if two { 0.5 } else { 1.0 }),
            bright_color(t, palette, if two { 0.5 } else { 0.0 }, 1.0),
        ];
        for [a, b, c] in triangles(world, face) {
            let to = |v: &Vertex| [v.texel[0] - a.texel[0], v.texel[1] - a.texel[1]];
            let (u, v) = (to(b), to(c));
            let area = u[0] * v[1] - u[1] * v[0];
            let normal = cross(sub(b.at, a.at), sub(c.at, a.at));
            let long = dot(normal, normal).sqrt();
            // a face with a texture this small on it is not a lamp, and would take forever
            if area.is_nan()
                || area.abs() < 0.01
                || long <= 0.0
                || area.abs() / (tw * part) > 4096.0
            {
                continue;
            }
            let ends = |k: usize| {
                let all = [a.texel[k], b.texel[k], c.texel[k]];
                (
                    all.iter().copied().fold(f32::MAX, f32::min),
                    all.iter().copied().fold(f32::MIN, f32::max),
                )
            };
            let ((s0, s1), (t0, t1)) = (ends(0), ends(1));
            let places = |low: f32, high: f32, step: f32| {
                let first = (low / step).floor();
                let count = ((high - low) / step).clamp(0.0, 256.0) as u32 + 2;
                (0..count)
                    .map(move |i| (first + i as f32 + 0.5) * step)
                    .filter(move |&p| p < high)
            };
            for s in places(s0, s1, tw) {
                for v_at in places(t0, t1, part) {
                    let (x, y) = (s - a.texel[0], v_at - a.texel[1]);
                    let (g, h) = ((x * v[1] - y * v[0]) / area, (u[0] * y - u[1] * x) / area);
                    let half = (v_at / part).floor().rem_euclid(2.0) as usize;
                    let Some(color) = colors[half].filter(|_| g >= 0.0 && h >= 0.0 && g + h <= 1.0)
                    else {
                        continue;
                    };
                    let at = [0, 1, 2]
                        .map(|k| a.at[k] + g * (b.at[k] - a.at[k]) + h * (c.at[k] - a.at[k]));
                    // on the line between two triangles
                    let twice = |o: &Lamp| sub(o.at, at).iter().map(|d| d.abs()).sum::<f32>() < 4.0;
                    if out.iter().any(twice) {
                        continue;
                    }
                    out.push(Lamp {
                        at,
                        normal: normal.map(|n| n / long),
                        size: ((tw * part).sqrt() * 0.75).clamp(20.0, 48.0),
                        color,
                    });
                    if out.len() >= MOST_LAMPS {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Marks the faces that lie under water, for the light that waves throw on them. After the atlas has placed them.
///
/// Several places of every triangle are asked: part of a face may be buried in another brush, where the answer says nothing.
pub fn mark_wet(world: &mut World, hulls: &Collision) {
    let mut marked = Vec::new();
    for face in world.faces.iter().filter(|f| f.lightmap[0] > 0) {
        let (mut wet, mut dry) = (0, 0);
        for corners in triangles(world, face) {
            let [a, b, c] = corners.map(|v| v.at);
            let normal = cross(sub(b, a), sub(c, a));
            let long = dot(normal, normal).sqrt();
            if long.is_nan() || long <= 0.0 {
                continue;
            }
            let middle = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
            for near in [a, b, c, middle] {
                // the other side is solid
                for side in [2.0, -2.0] {
                    let at = [0, 1, 2]
                        .map(|k| middle[k] + (near[k] - middle[k]) * 0.8 + normal[k] / long * side);
                    match hulls.world_contents(at) {
                        WATER | SLIME => wet += 1,
                        SOLID => {}
                        _ => dry += 1,
                    }
                }
            }
        }
        if wet > 0 && wet >= dry {
            marked.push(face.indices.clone());
        }
    }
    for own in marked {
        let own = own.start as usize..own.end as usize;
        for i in own.filter_map(|i| world.indices.get(i)) {
            // each corner is in its fan more than once
            if let Some(v) = world
                .vertices
                .get_mut(*i as usize)
                .filter(|v| v.luxel[0] < WET)
            {
                v.luxel[0] += WET;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Faces as fans: their corners, and a texture.
    fn world(faces: &[(&[Vec3], usize)], names: &[&[u8]]) -> World {
        let mut w = World::default();
        for name in names {
            w.textures.push(Texture {
                name: name.to_vec(),
                width: 16,
                height: 16,
                pixels: vec![251; 256],
                item: 0,
            });
        }
        for (corners, texture) in faces {
            let first = w.vertices.len() as u32;
            let start = w.indices.len() as u32;
            w.vertices.extend(corners.iter().map(|&at| Vertex {
                at,
                texel: [at[0], at[1]],
                luxel: [0.5; 2],
            }));
            for i in 1..corners.len() as u32 - 1 {
                w.indices.extend([first, first + i, first + i + 1]);
            }
            w.faces.push(Face {
                indices: start..w.indices.len() as u32,
                texture: Some(*texture),
                lightmap: [1; 2],
                light: None,
                styles: [255; 4],
                flags: 0,
            });
        }
        w.models.push(0..w.faces.len());
        w
    }

    const FLOOR: [Vec3; 4] = [
        [0.0, 0.0, 0.0],
        [0.0, 16.0, 0.0],
        [16.0, 16.0, 0.0],
        [16.0, 0.0, 0.0],
    ];
    const WALL: [Vec3; 4] = [
        [0.0, 0.0, 0.0],
        [16.0, 0.0, 0.0],
        [16.0, 0.0, 16.0],
        [0.0, 0.0, 16.0],
    ];
    const FLAT: [Vec3; 4] = [
        [16.0, 0.0, 0.0],
        [16.0, 16.0, 0.0],
        [32.0, 16.0, 0.0],
        [32.0, 0.0, 0.0],
    ];

    #[test]
    fn an_edge_is_where_two_faces_meet_at_an_angle() {
        let w = world(&[(&FLOOR, 0), (&WALL, 0), (&FLAT, 0)], &[b"wall"]);
        let e = Extras::of(&w, &[[200; 3]; 256]);
        assert_eq!(e.creases, [[[[0.0; 3], [16.0, 0.0, 0.0]]]]);
        assert!(e.sky.is_empty() && e.lamps.is_empty());
        let w = world(&[(&FLOOR, 0), (&WALL, 1)], &[b"wall", b"*water"]);
        assert!(Extras::of(&w, &[[0; 3]; 256]).creases[0].is_empty());
    }

    #[test]
    fn the_sky_and_the_lamps_are_found_by_their_names() {
        let w = world(&[(&FLOOR, 0), (&FLAT, 1)], &[b"sky1", b"tLight"]);
        let e = Extras::of(&w, &[[200, 100, 0]; 256]);
        assert_eq!(e.sky.len(), 2);
        let [lamp] = e.lamps[..] else {
            panic!("{:?}", e.lamps)
        };
        assert_eq!((lamp.at, lamp.color), ([24.0, 8.0, 0.0], [255, 127, 0]));
    }
}
