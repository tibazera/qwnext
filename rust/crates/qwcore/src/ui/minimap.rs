//! Translucent map and player marks, as in client/minimap.cpp.
use crate::world::{
    Picture,
    bsp::{BspWorld, world_creases},
};
type Point = [f32; 3];
const DEG: f32 = 57.29578;
struct Triangle {
    p: [Point; 3],
    normal: Point,
    liquid: usize,
}
#[derive(Default)]
pub struct Shape {
    tris: Vec<Triangle>,
    lines: Vec<[f32; 6]>,
}

impl Shape {
    pub fn from_world(w: &BspWorld) -> Option<Self> {
        let mut shape = Self::default();
        for model in &w.models {
            let end = model.first_face.checked_add(model.num_faces)?;
            for face in w.faces.get(model.first_face as usize..end as usize)? {
                let mut liquid = 0;
                if face.texture >= 0 {
                    let t = w.textures.get(face.texture as usize)?;
                    let name = t.name.to_ascii_lowercase();
                    if t.item != 0
                        || name.starts_with("sky")
                        || matches!(name.as_str(), "trigger" | "clip")
                    {
                        continue;
                    }
                    liquid = if name.starts_with("*lava") {
                        3
                    } else if name.starts_with("*slime") {
                        2
                    } else if name.starts_with("*tele") {
                        4
                    } else {
                        usize::from(name.starts_with('*'))
                    };
                }
                let end = face.first_index.checked_add(face.index_count)?;
                for indices in w
                    .indices
                    .get(face.first_index as usize..end as usize)?
                    .as_chunks::<3>()
                    .0
                {
                    let mut p = [[0.; 3]; 3];
                    for (point, &i) in p.iter_mut().zip(indices) {
                        *point = w.vertices.get(i as usize)?.pos;
                        if !point.iter().all(|v| v.is_finite()) {
                            return None;
                        }
                    }
                    let mut normal = [0.; 3];
                    let mut len = 0.;
                    for (k, n) in normal.iter_mut().enumerate() {
                        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                        *n = (p[1][a] - p[0][a]) * (p[2][b] - p[0][b])
                            - (p[1][b] - p[0][b]) * (p[2][a] - p[0][a]);
                        len += *n * *n;
                    }
                    if len > 0. && len.is_finite() {
                        shape.tris.push(Triangle {
                            p,
                            normal: normal.map(|n| n / len.sqrt()),
                            liquid,
                        })
                    }
                }
            }
        }
        if let Some(m) = w.models.first() {
            shape.lines = w
                .creases
                .first()
                .cloned()
                .unwrap_or_else(|| world_creases(w, m))
        }
        Some(shape)
    }
    pub fn view(&self, tilted: bool, turn: f32, lean: f32) -> View {
        let mut v = View {
            yaw: 0.,
            tilt: std::f32::consts::FRAC_PI_2.next_down(), // 1.5707963f in minimap.h
            mid: [0.; 2],
            scale: 1.,
        };
        if tilted {
            v.yaw = (30. + turn) / DEG;
            v.tilt = (52. + lean).clamp(20., 90.) / DEG;
        }
        if self.tris.is_empty() {
            return v;
        }
        let (mut lo, mut hi) = ([1e9_f32; 2], [-1e9_f32; 2]);
        for t in &self.tris {
            for p in t.p {
                let q = v.turned(p);
                for i in 0..2 {
                    lo[i] = lo[i].min(q[i]);
                    hi[i] = hi[i].max(q[i]);
                }
            }
        }
        v.scale = 0.94 / (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.);
        v.mid = [(lo[0] + hi[0]) / 2., hi[1] - 0.47 / v.scale];
        v
    }
    pub fn draw(&self, v: &View, size: u32) -> Option<Picture> {
        let mut out = blank(size)?;
        let n = size as usize * 2;
        let mut image = vec![[0.; 4]; n * n];
        let dir = [
            -v.tilt.cos() * v.yaw.sin(),
            -v.tilt.cos() * v.yaw.cos(),
            v.tilt.sin(),
        ];
        let mut faces = vec![];
        let mut heights = vec![];
        for t in &self.tris {
            let [a, b, c] = t.normal;
            if a * dir[0] + b * dir[1] + c * dir[2] < 0.02 {
                continue;
            }
            let mut near = 0.;
            for p in t.p {
                near += v.turned(p)[2] / 3.;
            }
            faces.push((near, t));
            if c > 0.7 {
                heights.push((t.p[0][2] + t.p[1][2] + t.p[2][2]) / 3.);
            }
        }
        faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        heights.sort_unstable_by(f32::total_cmp);
        let (low, high) = if heights.is_empty() {
            (0., 1.)
        } else {
            let k = heights.len() / 50;
            (
                heights[k],
                heights[heights.len() - 1 - k].max(heights[k] + 64.),
            )
        };
        const RAMP: [Point; 4] = [
            [0.09, 0.13, 0.18],
            [0.20, 0.27, 0.33],
            [0.42, 0.49, 0.53],
            [0.80, 0.84, 0.82],
        ];
        const LIQUID: [Point; 5] = [
            [0.; 3],
            [0.10, 0.38, 0.78],
            [0.35, 0.60, 0.08],
            [0.95, 0.36, 0.06],
            [0.62, 0.35, 0.95],
        ];
        for (_, t) in faces {
            let mut z = 0.;
            let xy = t.p.map(|p| {
                z += p[2] / 3.;
                v.at(p).map(|q| q * n as f32)
            });
            let h = ((z - low) / (high - low)).clamp(0., 1.) * 3.;
            let floor = t.normal[2] > 0.7;
            let mut rgb = ramp(&RAMP, h);
            let alpha = if t.liquid != 0 {
                rgb = LIQUID[t.liquid];
                0.55
            } else if floor {
                0.84
            } else {
                rgb = rgb.map(|c| c * (0.35 + 0.35 * t.normal[0].abs()));
                0.62
            };
            let [x, y] = [xy.map(|p| p[0]), xy.map(|p| p[1])];
            let area = (x[1] - x[0]) * (y[2] - y[0]) - (y[1] - y[0]) * (x[2] - x[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let edges = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
                let (dx, dy) = (x[b] - x[a], y[b] - y[a]);
                let owns = dy * area.signum() < 0. || (dy == 0. && dx * area.signum() > 0.);
                (a, dx, dy, owns)
            });
            let bounds = |[a, b, c]: Point| {
                a.min(b).min(c) as usize..n.min((a.max(b).max(c) as usize).saturating_add(1))
            };
            for py in bounds(y) {
                for px in bounds(x) {
                    let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                    if edges.iter().all(|&(a, dx, dy, owns)| {
                        let e = (dx * (cy - y[a]) - dy * (cx - x[a])) / area;
                        e > 0. || (e == 0. && owns)
                    }) {
                        blend(&mut image[py * n + px], rgb, alpha)
                    }
                }
            }
        }
        for &[x, y, z, i, j, k] in &self.lines {
            let a = v.at([x, y, z]);
            let b = v.at([i, j, k]);
            let (dx, dy) = ((b[0] - a[0]) * n as f32, (b[1] - a[1]) * n as f32);
            let steps = dx.abs().max(dy.abs()) as usize;
            if steps > 2 * n {
                continue;
            }
            for i in 0..steps {
                let at = i as f32 / steps as f32;
                let x = (a[0] * n as f32 + dx * at) as i32;
                let y = (a[1] * n as f32 + dy * at) as i32;
                if (x as usize) < n && (y as usize) < n {
                    blend(
                        &mut image[y as usize * n + x as usize],
                        [0.80, 0.97, 0.88],
                        0.34,
                    )
                }
            }
        }
        for (i, pixel) in out.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let base = i / size as usize * 2 * n + i % size as usize * 2;
            let mut sum = [0.; 4];
            for offset in [0, 1, n, n + 1] {
                for (s, val) in sum.iter_mut().zip(image[base + offset]) {
                    *s += val / 4.;
                }
            }
            if sum[3] > 0. {
                for k in 0..3 {
                    pixel[k] = ((sum[k] / sum[3]).min(1.) * 255.) as u8
                }
            }
            pixel[3] = (sum[3].min(1.) * 255.) as u8;
        }
        Some(out)
    }
}
fn ramp(colors: &[Point], at: f32) -> Point {
    let k = (at as usize).min(colors.len() - 2);
    std::array::from_fn(|i| colors[k][i] + (colors[k + 1][i] - colors[k][i]) * (at - k as f32))
}
fn blend(px: &mut [f32; 4], rgb: Point, a: f32) {
    for i in 0..3 {
        px[i] = rgb[i] * a + px[i] * (1. - a)
    }
    px[3] = a + px[3] * (1. - a)
}
fn blank(size: u32) -> Option<Picture> {
    if !(1..=2048).contains(&size) {
        return None;
    }
    Some(Picture {
        w: size,
        h: size,
        rgba: vec![0; (size * size * 4) as usize],
        packed: None,
    })
}
#[derive(Clone, Copy, Debug)]
pub struct View {
    yaw: f32,
    tilt: f32,
    mid: [f32; 2],
    scale: f32,
}
impl View {
    fn turned(&self, p: Point) -> Point {
        let (c, s) = (self.yaw.cos(), self.yaw.sin());
        let (x, y) = (p[0] * c - p[1] * s, p[0] * s + p[1] * c);
        [
            x,
            -(y * self.tilt.sin() + p[2] * self.tilt.cos()),
            p[2] * self.tilt.sin() - y * self.tilt.cos(),
        ]
    }
    pub fn at(&self, p: Point) -> [f32; 2] {
        let t = self.turned(p);
        std::array::from_fn(|i| 0.5 + (t[i] - self.mid[i]) * self.scale)
    }
    pub fn turn(&self, degrees: f32) -> f32 {
        let a = degrees / DEG + self.yaw;
        a.cos().atan2(a.sin() * self.tilt.sin()) * DEG
    }
    pub fn heat(&self, places: &[Point], size: u32) -> Option<Picture> {
        let mut out = blank(size)?;
        let n = size as usize;
        let reach = (n / 48).max(1);
        let mut heat = vec![0_f32; n * n];
        let mut next = heat.clone();
        for &p in places {
            let [x, y] = self.at(p);
            let (i, j) = ((x * n as f32) as usize, (y * n as f32) as usize);
            if x >= 0. && y >= 0. && i < n && j < n {
                heat[j * n + i] += 1.;
            }
        }
        for pass in 0..6 {
            for a in 0..n {
                let at = |k: usize| if pass % 2 == 1 { k * n + a } else { a * n + k };
                let mut sum = 0.;
                for k in 0..reach {
                    sum += heat[at(k)]
                }
                for k in 0..n {
                    if k + reach < n {
                        sum += heat[at(k + reach)]
                    }
                    next[at(k)] = sum.max(0.) / (2 * reach + 1) as f32;
                    if k >= reach {
                        sum -= heat[at(k - reach)]
                    }
                }
            }
            std::mem::swap(&mut heat, &mut next);
        }
        let mut order: Vec<_> = heat.iter().copied().filter(|&h| h > 0.001).collect();
        if order.is_empty() {
            return Some(out);
        }
        order.sort_unstable_by(f32::total_cmp);
        let top = order[order.len() - 1 - order.len() / 50];
        let colors = [
            [30., 70., 255.],
            [0., 200., 230.],
            [60., 230., 80.],
            [255., 225., 40.],
            [255., 50., 20.],
        ];
        for (px, val) in out.rgba.as_chunks_mut::<4>().0.iter_mut().zip(heat) {
            let h = (val / top).min(1.).sqrt();
            px[..3].copy_from_slice(&ramp(&colors, h * 4.).map(|c| c as u8));
            px[3] = (215. * ((h - 0.08) * 2.2).clamp(0., 1.)) as u8;
        }
        Some(out)
    }
}
pub fn cone(size: u32, wide: f32) -> Option<Picture> {
    let mut out = blank(size)?;
    let half = size as f32 / 2.;
    for (i, px) in out.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let dx = (i % size as usize) as f32 + 0.5 - half;
        let dy = half - (i / size as usize) as f32 - 0.5;
        let d = (dx * dx + dy * dy).sqrt() / half;
        let side = dx.atan2(dy).abs() * DEG;
        let fade = (wide - side) / 4. + if wide >= 180. { 1. } else { 0. };
        px.fill(255);
        px[3] = (255. * (1. - d).clamp(0., 1.) * fade.clamp(0., 1.)) as u8;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floor_and_marks() {
        let shape = Shape {
            tris: vec![Triangle {
                p: [[0.; 3], [1., 0., 0.], [0., 1., 0.]],
                normal: [0., 0., 1.],
                liquid: 0,
            }],
            lines: vec![],
        };
        let view = shape.view(false, 0., 0.);
        assert_eq!(view.at([0.5, 0.5, 0.]), [0.5; 2]);
        assert!(shape.draw(&view, 16).is_some_and(|p| p.rgba.contains(&214)));
        assert!(
            view.heat(&[[0.5, 0.5, 0.]], 16)
                .is_some_and(|p| p.rgba.contains(&215))
        );
        assert!(cone(u32::MAX, 42.).is_none());
        assert!(cone(3, 180.).is_some_and(|p| p.rgba[19] == 255));
    }
}
