//! The light of the map: every face's lightmap in one picture, and how light the floor is under a point.

use super::Vec3;
use super::bsp::World;

/// How bright each of the 64 lightstyles is now; 1 is normal.
pub type Styles = [f32; 64];

const LARGEST: u32 = 4096;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Atlas {
    /// Of each side, in luxels; a power of two.
    pub size: u32,
    /// 1: grey; 4: red, green, blue and then the grey.
    pub channels: usize,
    /// 128 is normal light, 255 twice that.
    pub pixels: Vec<u8>,
    /// Where each face's lightmap begins.
    places: Vec<[u32; 2]>,
}

/// A lightstyle such as `m` or `mmnmmommommnonmmonqnmmo` at a time, ten letters a second. An empty one is normal light.
pub fn style_scale(pattern: &[u8], time: f64) -> f32 {
    if pattern.is_empty() {
        return 1.0;
    }
    let letter = pattern[(time.max(0.0) * 10.0) as usize % pattern.len()];
    f32::from(letter.saturating_sub(b'a').min(25)) * 22.0 / 264.0
}

impl Atlas {
    /// Every vertex with a lightmap gets its place in the atlas, 0 to 1. `None`: the faces do not fit in the largest one.
    pub fn build(world: &mut World, styles: &Styles) -> Option<Atlas> {
        let height = |i: usize| world.faces[i].lightmap[1];
        let mut order: Vec<usize> = (0..world.faces.len()).filter(|&i| height(i) > 0).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(height(i)));
        let mut size = 256;
        let places = loop {
            if let Some(places) = pack(world, &order, size) {
                break places;
            }
            size *= 2;
            if size > LARGEST {
                return None;
            }
        };
        let channels = if world.colors.is_empty() { 1 } else { 4 };
        let mut atlas = Atlas {
            size,
            channels,
            pixels: vec![0; size as usize * size as usize * channels],
            places,
        };
        atlas.compose(world, styles, None);
        for (face, place) in world.faces.iter().zip(&atlas.places) {
            if face.lightmap[0] == 0 {
                continue;
            }
            // a fan: its corners are in a row
            let ends = [face.indices.start, face.indices.end - 1];
            let [first, last] = ends.map(|i| world.indices[i as usize] as usize);
            for v in &mut world.vertices[first..=last] {
                v.luxel = [0, 1].map(|k| (place[k] as f32 + v.luxel[k]) / size as f32);
            }
        }
        Some(atlas)
    }

    /// The light for new styles: only the faces that have one that changed. Returns the rows that were written, if any.
    pub fn update(&mut self, world: &World, now: &Styles, old: &Styles) -> std::ops::Range<u32> {
        self.compose(world, now, Some(old))
    }

    fn compose(
        &mut self,
        world: &World,
        now: &Styles,
        old: Option<&Styles>,
    ) -> std::ops::Range<u32> {
        let (mut first, mut last) = (self.size, 0);
        let scale = |styles: &Styles, s: u8| styles.get(usize::from(s)).copied().unwrap_or(1.0);
        for (face, place) in world.faces.iter().zip(&self.places) {
            let [w, h] = face.lightmap.map(usize::from);
            if w == 0 {
                continue;
            }
            let lit = if face.light.is_some() { 4 } else { 0 };
            let styles = face.styles.iter().take(lit).copied();
            let styles = styles.take_while(|&s| s != 255);
            if old.is_some_and(|old| styles.clone().all(|s| scale(now, s) == scale(old, s))) {
                continue;
            }
            first = first.min(place[1]);
            last = last.max(place[1] + h as u32);
            for y in 0..h {
                for x in 0..w {
                    let mut sum = [0.0; 4]; // the grey last
                    for (i, s) in styles.clone().enumerate() {
                        let luxel = face.light.unwrap_or(0) + (i * h + y) * w + x;
                        let much = scale(now, s);
                        sum[3] += f32::from(world.lighting[luxel]) * much;
                        if self.channels == 4 {
                            for k in 0..3 {
                                sum[k] += f32::from(world.colors[luxel * 3 + k]) * much;
                            }
                        }
                    }
                    let row = (place[1] as usize + y) * self.size as usize;
                    let at = (row + place[0] as usize + x) * self.channels;
                    let out = &mut self.pixels[at..at + self.channels];
                    for (to, from) in out.iter_mut().zip(&sum[4 - self.channels..]) {
                        *to = (from + 0.5).min(255.0) as u8;
                    }
                }
            }
        }
        first.min(last)..last
    }
}

/// Shelves, the tallest first, with a luxel between faces so that filtering does not mix them.
fn pack(world: &World, order: &[usize], size: u32) -> Option<Vec<[u32; 2]>> {
    let mut places = vec![[0; 2]; world.faces.len()];
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    for &i in order {
        let [w, h] = world.faces[i].lightmap.map(|n| u32::from(n) + 1);
        if x + w > size {
            (x, y, shelf) = (0, y + shelf, 0);
        }
        if w > size || y + h > size {
            return None;
        }
        places[i] = [x, y];
        x += w;
        shelf = shelf.max(h);
    }
    Some(places)
}

#[derive(Clone, Debug)]
struct Triangle {
    at: [Vec3; 3],
    light: [[f32; 2]; 3],
}

/// `R_LightPoint`: the light of the floor under a point. The world's triangles by column of 128 units, seen from above.
#[derive(Clone, Debug, Default)]
pub struct FloorLight {
    triangles: Vec<Triangle>,
    cells: Vec<Vec<u32>>,
    corner: [i32; 2],
    size: [i32; 2],
}

fn column(v: f32) -> i32 {
    (v.clamp(-32768.0, 32768.0) / 128.0).floor() as i32
}

impl FloorLight {
    /// After [`Atlas::build`], which says where the light is.
    pub fn new(world: &World) -> FloorLight {
        let mut triangles = Vec::new();
        let model = world.models.first().cloned().unwrap_or_default();
        if world.lighting.is_empty() {
            return FloorLight::default();
        }
        for face in &world.faces[model] {
            if face.lightmap[0] == 0 {
                continue;
            }
            let indices = face.indices.start as usize..face.indices.end as usize;
            for t in world.indices[indices].as_chunks::<3>().0 {
                let v = t.map(|i| world.vertices[i as usize]);
                let t = Triangle {
                    at: v.map(|v| v.at),
                    light: v.map(|v| v.luxel),
                };
                // the rest are walls
                if across(&t.at).abs() >= 0.01 {
                    triangles.push(t);
                }
            }
        }
        let ends = |t: &Triangle, k: usize| {
            let v = t.at.map(|p| column(p[k]));
            (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
        };
        let mut corner = [i32::MAX; 2];
        let mut far = [i32::MIN; 2];
        for t in &triangles {
            for k in 0..2 {
                let (low, high) = ends(t, k);
                corner[k] = corner[k].min(low);
                far[k] = far[k].max(high);
            }
        }
        if triangles.is_empty() {
            return FloorLight::default();
        }
        let size = [0, 1].map(|k| far[k] - corner[k] + 1);
        let mut cells = vec![Vec::new(); (size[0] * size[1]) as usize];
        for (i, t) in triangles.iter().enumerate() {
            let ((x0, x1), (y0, y1)) = (ends(t, 0), ends(t, 1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    cells[((y - corner[1]) * size[0] + x - corner[0]) as usize].push(i as u32);
                }
            }
        }
        FloorLight {
            triangles,
            cells,
            corner,
            size,
        }
    }

    /// 1 is normal, also in a map without light; 0 = nothing below.
    pub fn at(&self, atlas: &Atlas, p: Vec3) -> f32 {
        if self.cells.is_empty() || atlas.size == 0 {
            return 1.0;
        }
        let x = column(p[0]) - self.corner[0];
        let y = column(p[1]) - self.corner[1];
        if x < 0 || y < 0 || x >= self.size[0] || y >= self.size[1] {
            return 0.0;
        }
        let mut best: Option<(f32, [f32; 2])> = None;
        for &i in &self.cells[(y * self.size[0] + x) as usize] {
            let t = &self.triangles[i as usize];
            let [a, b, c] = t.at;
            let side = |q: Vec3, k: usize| q[k] - a[k];
            let area = across(&t.at);
            let s = (side(p, 0) * side(c, 1) - side(p, 1) * side(c, 0)) / area;
            let r = (side(b, 0) * side(p, 1) - side(b, 1) * side(p, 0)) / area;
            if s < -0.001 || r < -0.001 || s + r > 1.001 {
                continue;
            }
            let mix = |a: f32, b: f32, c: f32| a + s * (b - a) + r * (c - a);
            let z = mix(a[2], b[2], c[2]);
            if z <= p[2] + 1.0 && best.is_none_or(|(high, _)| z > high) {
                let light = [0, 1].map(|k| mix(t.light[0][k], t.light[1][k], t.light[2][k]));
                best = Some((z, light));
            }
        }
        let Some((_, light)) = best else { return 0.0 };
        let last = atlas.size as f32 - 1.001;
        let at = light.map(|v| (v * atlas.size as f32 - 0.5).clamp(0.0, last));
        let (row, n) = (atlas.size as usize * atlas.channels, atlas.channels);
        let first = at[1] as usize * row + at[0] as usize * n + n - 1; // the grey
        let [fx, fy] = at.map(f32::fract);
        let luxel = |i: usize| f32::from(atlas.pixels[first + i]);
        let line = |i: usize| luxel(i) * (1.0 - fx) + luxel(i + n) * fx;
        (line(0) * (1.0 - fy) + line(row) * fy) / 128.0
    }
}

/// Twice the area seen from above.
fn across([a, b, c]: &[Vec3; 3]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::bsp::{Face, Vertex};

    /// A floor of 32x32 units at height 0 with a 3x3 lightmap of two styles.
    fn floor() -> World {
        let corner = |x: f32, y: f32| Vertex {
            at: [x, y, 0.0],
            texel: [x, y],
            luxel: [x / 16.0 + 0.5, y / 16.0 + 0.5],
        };
        World {
            vertices: vec![
                corner(0.0, 0.0),
                corner(32.0, 0.0),
                corner(32.0, 32.0),
                corner(0.0, 32.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            faces: vec![Face {
                indices: 0..6,
                texture: None,
                lightmap: [3, 3],
                light: Some(0),
                styles: [0, 5, 255, 255],
                flags: 0,
            }],
            lighting: [vec![64; 9], vec![100; 9]].concat(),
            models: std::iter::once(0..1).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn styles_add_up_and_only_what_changed_is_done_again() {
        let mut w = floor();
        let mut styles = [1.0; 64];
        styles[5] = 0.5;
        let mut atlas = Atlas::build(&mut w, &styles).unwrap();
        assert_eq!((atlas.size, atlas.channels), (256, 1));
        assert_eq!(atlas.pixels[256 + 1], 114);
        assert_eq!(w.vertices[2].luxel, [2.5 / 256.0; 2]);

        let old = styles;
        styles[7] = 0.0;
        assert!(atlas.update(&w, &styles, &old).is_empty());
        styles[5] = 5.0;
        assert_eq!(atlas.update(&w, &styles, &old), 0..3);
        assert_eq!(atlas.pixels[256 + 1], 255);
    }

    #[test]
    fn coloured_light_keeps_its_grey() {
        let mut w = floor();
        w.colors = [10, 20, 30].repeat(18);
        let atlas = Atlas::build(&mut w, &[1.0; 64]).unwrap();
        assert_eq!(atlas.pixels[..4], [20, 40, 60, 164]);
    }

    #[test]
    fn the_floor_below_lights_a_point() {
        let mut w = floor();
        let atlas = Atlas::build(&mut w, &[1.0; 64]).unwrap();
        let light = FloorLight::new(&w);
        assert!((light.at(&atlas, [16.0, 16.0, 40.0]) - 164.0 / 128.0).abs() < 1e-4);
        assert_eq!(light.at(&atlas, [16.0, 16.0, -40.0]), 0.0);
        assert_eq!(light.at(&atlas, [900.0, 16.0, 40.0]), 0.0);
        w.lighting.clear();
        assert_eq!(FloorLight::new(&w).at(&atlas, [0.0; 3]), 1.0);
    }

    #[test]
    fn a_style_is_ten_letters_a_second() {
        assert_eq!(style_scale(b"", 3.0), 1.0);
        assert_eq!(style_scale(b"am", 0.05), 0.0);
        assert_eq!(style_scale(b"am", 0.15), 1.0);
        assert_eq!(style_scale(b"\xff", -1.0), 25.0 * 22.0 / 264.0);
    }
}
