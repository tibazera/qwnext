//! Repeating cloud noise and palette layers from render/sky.cpp.
pub use super::textures::is_sky;
use super::{Picture, bsp::WorldTexture};
use std::array::from_fn;

pub const SKY_NOISE: usize = 64;
fn cell([x, y, z]: [i32; 3], n: i32, seed: u32) -> u32 {
    let mut h =
        (x.rem_euclid(n) + 97 * y.rem_euclid(n) + 9973 * z.rem_euclid(n)) as u32 + seed * 7919;
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    h ^ (h >> 16)
}

struct Lumps {
    n: i32,
    points: Vec<[f32; 3]>,
}

impl Lumps {
    fn new(n: i32, seed: u32) -> Self {
        let mut points = Vec::with_capacity(n.pow(3) as usize);
        for z in 0..n {
            for y in 0..n {
                for x in 0..n {
                    points.push(from_fn(|k| {
                        (cell([x, y, z], n, seed + k as u32) & 65535) as f32 / 65536.
                    }));
                }
            }
        }
        Self { n, points }
    }

    fn at(&self, p: [f32; 3]) -> f32 {
        let n = self.n;
        let [u, v, w] = p.map(|x| x * n as f32);
        let mut best = 1f32;
        for z in w as i32 - 1..=w as i32 + 1 {
            for y in v as i32 - 1..=v as i32 + 1 {
                let row = n * (y.rem_euclid(n) + n * z.rem_euclid(n));
                for x in u as i32 - 1..=u as i32 + 1 {
                    let o = self.points[(row + x.rem_euclid(n)) as usize];
                    let dx = x as f32 + o[0] - u;
                    let dy = y as f32 + o[1] - v;
                    let dz = z as f32 + o[2] - w;
                    best = best.min(dx * dx + dy * dy + dz * dz);
                }
            }
        }
        1. - best.sqrt()
    }
}

fn gradient(p: [f32; 3], n: i32, seed: u32) -> f32 {
    let p = p.map(|x| x * n as f32);
    let f = p.map(f32::fract);
    let s = f.map(|x| x * x * x * (x * (x * 6. - 15.) + 10.));
    let mut sum = 0.;
    for i in 0..8 {
        let o = [i & 1, i >> 1 & 1, i >> 2];
        let h = cell(from_fn(|k| p[k] as i32 + o[k]), n, seed) % 12;
        let d = |k: usize| f[k] - o[k] as f32;
        let a = d(usize::from(h >= 8));
        let b = d(if h < 4 { 1 } else { 2 });
        let g = if h & 1 != 0 { -a } else { a } + if h & 2 != 0 { -b } else { b };
        let weight = |k: usize| if o[k] != 0 { s[k] } else { 1. - s[k] };
        sum += g * weight(0) * weight(1) * weight(2);
    }
    sum
}

pub fn sky_noise() -> Vec<u8> {
    let [a, b, c, d, e] =
        [(4, 11), (8, 23), (16, 37), (9, 53), (18, 71)].map(|(n, s)| Lumps::new(n, s));
    let n = SKY_NOISE;
    let mut values = Vec::with_capacity(n * n * n);
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let p = [x, y, z].map(|v| (v as f32 + 0.5) / n as f32);
                let lumps = a.at(p) * 0.625 + b.at(p) * 0.25 + c.at(p) * 0.125;
                let soft =
                    gradient(p, 3, 5) * 0.6 + gradient(p, 7, 7) * 0.3 + gradient(p, 15, 9) * 0.15;
                values.push([lumps + soft * 0.75, d.at(p) * 0.65 + e.at(p) * 0.35]);
            }
        }
    }
    let mut out = vec![0; values.len() * 2];
    let mut order: Vec<_> = (0..values.len()).collect();
    for k in 0..2 {
        order.sort_unstable_by(|&i, &j| values[i][k].total_cmp(&values[j][k]).then(i.cmp(&j)));
        for (rank, &i) in order.iter().enumerate() {
            out[i * 2 + k] = (rank * 256 / order.len()) as u8;
        }
    }
    out
}

#[derive(Default, Debug)]
pub struct SkyTones {
    pub tone: [u32; 4],
    pub cover: f32,
    pub clouds: bool,
}

pub fn dyed(tone: [u32; 4], rgb: [f32; 3]) -> [u32; 4] {
    let sum = rgb[0] + rgb[1] + rgb[2];
    if sum <= 0. {
        return tone;
    }
    tone.map(|t| {
        let [r, g, b, a] = t.to_le_bytes();
        let light = r as f32 + g as f32 + b as f32;
        let [r, g, b] = rgb.map(|v| (v * light / sum + 0.5) as u8);
        u32::from_le_bytes([r, g, b, a])
    })
}

fn known(t: &WorldTexture) -> bool {
    t.width != 0
        && t.height != 0
        && u64::from(t.width) * u64::from(t.height) <= t.pixels.len() as u64
}

pub fn sky_tones(t: &WorldTexture, pal: &[u8; 768]) -> SkyTones {
    let mut s = SkyTones::default();
    if t.width < 2 || !known(t) {
        return s;
    }

    #[derive(Default, Clone, Copy)]
    struct Half {
        mean: [f32; 3],
        bright: [f32; 3],
        light: f32,
        count: usize,
    }
    let w = t.width as usize;
    let look = |range: std::ops::Range<usize>, front: bool| {
        let mut px = Vec::new();
        for row in t.pixels.chunks_exact(w).take(t.height as usize) {
            for &c in &row[range.clone()] {
                if front && c == 0 {
                    continue;
                }
                let i = c as usize * 3;
                px.push((
                    pal[i] as f32 * 0.3 + pal[i + 1] as f32 * 0.59 + pal[i + 2] as f32 * 0.11,
                    i,
                ));
            }
        }
        px.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let mut h = Half {
            count: px.len(),
            ..Half::default()
        };
        let top = (px.len() / 7).max(1);
        for (i, (light, base)) in px.into_iter().enumerate() {
            for k in 0..3 {
                let c = pal[base + k] as f32;
                h.mean[k] += c / h.count as f32;
                if i < top {
                    h.bright[k] += c / top as f32;
                }
            }
            h.light += light / 255. / h.count as f32;
        }
        h
    };
    let mut front = look(0..w / 2, true);
    let back = look(w / 2..w, false);
    s.cover = front.count as f32 / (w / 2 * t.height as usize) as f32;
    if s.cover < 0.05 || front.light < 0.01 {
        if back.light < 0.05 {
            return s;
        }
        front = back;
        s.cover = 0.7;
    }
    s.clouds = true;
    let pack = |c: [f32; 3], a: f32| {
        let [r, g, b] = c.map(|v| v.round() as u8);
        u32::from_le_bytes([r, g, b, (a * 255.).round() as u8])
    };
    s.tone = [
        pack(front.mean, s.cover),
        pack(front.bright, 1.),
        pack(back.mean, 1.),
        pack(back.bright, 1.),
    ];
    s
}

pub fn has_holes(name: &str) -> bool {
    name.starts_with('{')
}

fn fill_edges(rgba: &mut [u8], mut opaque: impl FnMut(usize) -> (u8, bool)) {
    let mut sum = [0u64; 3];
    let mut n = 0;
    for (i, c) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (alpha, count) = opaque(i);
        c[3] = alpha;
        if count {
            for k in 0..3 {
                sum[k] += u64::from(c[k]);
            }
            n += 1;
        }
    }
    if n != 0 {
        let mean = sum.map(|v| (v / n) as u8);
        for c in rgba.as_chunks_mut::<4>().0 {
            if c[3] < 128 {
                c[..3].copy_from_slice(&mean);
            }
        }
    }
}

pub fn sky_alpha(t: &WorldTexture, rgba: &mut [u8]) -> Result<(), &'static str> {
    if t.width == 0 || t.pixels.len() > rgba.len() / 4 {
        return Err("invalid sky dimensions");
    }
    fill_edges(&mut rgba[..t.pixels.len() * 4], |i| {
        let front = i % (t.width as usize) < t.width as usize / 2;
        let through = front && t.pixels[i] == 0;
        (if through { 0 } else { 255 }, front && !through)
    });
    Ok(())
}

pub fn cut_holes(t: &WorldTexture, p: &mut Picture) -> Result<(), &'static str> {
    if u64::from(p.w) * u64::from(p.h) != (p.rgba.len() / 4) as u64
        || !p.rgba.len().is_multiple_of(4)
    {
        return Err("invalid picture dimensions");
    }
    let known = known(t);
    let solid = |x: usize, y: usize| {
        if t.pixels[y % t.height as usize * t.width as usize + x % t.width as usize] == 255 {
            0.
        } else {
            255.
        }
    };
    let coord = |x: usize, w: u32, n: u32| (x as f32 + 0.5) * w as f32 / n as f32 + w as f32 - 0.5;
    fill_edges(&mut p.rgba, |i| {
        if !known {
            return (255, false);
        }
        let x = coord(i % p.w as usize, t.width, p.w);
        let y = coord(i / p.w as usize, t.height, p.h);
        let (ix, iy) = (x as usize, y as usize);
        let (u, v) = (x.fract(), y.fract());
        let row = |j| solid(ix, j) * (1. - u) + solid(ix + 1, j) * u;
        let a = (row(iy) * (1. - v) + row(iy + 1) * v + 0.5) as u8;
        (a, a >= 128)
    });
    Ok(())
}
