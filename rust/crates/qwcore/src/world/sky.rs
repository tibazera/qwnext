//! The sky with clouds that have a volume (`r_sky3d`): the noise that they are made of, and the colours of the map's own sky.

use super::Vec3;
use super::bsp::Texture;
use super::texture::Palette;

/// Texels along each side of [`noise`].
pub const NOISE: usize = 64;

fn mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ h >> 16
}

/// Of a place in a lattice that repeats every `n` cells.
fn cell(at: [i32; 3], n: i32, seed: u32) -> u32 {
    let [x, y, z] = at.map(|v| v.rem_euclid(n));
    mix(((x + 97 * y + 9973 * z) as u32).wrapping_add(seed.wrapping_mul(7919)))
}

/// Round lumps: 1 at a random point in each cell, falling to 0 at one cell away (Worley noise, inverted).
struct Lumps {
    n: i32,
    points: Vec<Vec3>,
}

impl Lumps {
    fn new(n: i32, seed: u32) -> Lumps {
        let cells = (0..n * n * n).map(|i| [i % n, i / n % n, i / (n * n)]);
        let point = |at| [0, 1, 2].map(|k| (cell(at, n, seed + k) & 0xffff) as f32 / 65536.0);
        Lumps {
            n,
            points: cells.map(point).collect(),
        }
    }

    fn at(&self, place: Vec3) -> f32 {
        let n = self.n;
        let p = place.map(|v| v * n as f32);
        let [x, y, z] = p.map(|v| v as i32);
        let mut best = 1.0f32;
        for z in z - 1..=z + 1 {
            for y in y - 1..=y + 1 {
                for x in x - 1..=x + 1 {
                    let [i, j, k] = [x, y, z].map(|v| v.rem_euclid(n));
                    let o = self.points[(i + n * (j + n * k)) as usize];
                    let d = [
                        x as f32 + o[0] - p[0],
                        y as f32 + o[1] - p[1],
                        z as f32 + o[2] - p[2],
                    ];
                    best = best.min(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                }
            }
        }
        1.0 - best.sqrt()
    }
}

/// Perlin's gradient noise, about -1 to 1, that repeats every `n` cells.
fn gradient(place: Vec3, n: i32, seed: u32) -> f32 {
    let p = place.map(|v| v * n as f32);
    let c = p.map(|v| v as i32);
    let f = [0, 1, 2].map(|k| p[k] - c[k] as f32);
    let s = f.map(|f| f * f * f * (f * (f * 6.0 - 15.0) + 10.0));
    let mut sum = 0.0;
    for i in 0..8 {
        let o = [i & 1, i >> 1 & 1, i >> 2];
        // one of the 12 edges of a cube
        let h = cell([c[0] + o[0], c[1] + o[1], c[2] + o[2]], n, seed) % 12;
        let d = [0, 1, 2].map(|k| f[k] - o[k] as f32);
        let a = if h < 8 { d[0] } else { d[1] };
        let b = if h < 4 { d[1] } else { d[2] };
        let slope = if h & 1 != 0 { -a } else { a } + if h & 2 != 0 { -b } else { b };
        let weight = [0, 1, 2].map(|k| if o[k] != 0 { s[k] } else { 1.0 - s[k] });
        sum += slope * weight[0] * weight[1] * weight[2];
    }
    sum
}

/// The values spread evenly over 0 to 255 by their rank, into every second byte.
fn spread(values: &[f32], out: &mut [u8], first: usize) {
    let mut order: Vec<u32> = (0..values.len() as u32).collect();
    order.sort_by(|&a, &b| {
        values[a as usize]
            .total_cmp(&values[b as usize])
            .then(a.cmp(&b))
    });
    for (rank, &i) in order.iter().enumerate() {
        out[i as usize * 2 + first] = (rank * 256 / values.len()) as u8;
    }
}

/// [`NOISE`] texels along each of three sides, two bytes each: the shapes of the clouds, and their frayed edges. It repeats.
/// Takes a good part of a second: not for the thread that draws.
pub fn noise() -> Vec<u8> {
    let big = [(4, 11), (8, 23), (16, 37)].map(|(n, seed)| Lumps::new(n, seed));
    let small = [(9, 53), (18, 71)].map(|(n, seed)| Lumps::new(n, seed));
    let count = NOISE * NOISE * NOISE;
    let (mut shape, mut edge) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for i in 0..count {
        let at = [i % NOISE, i / NOISE % NOISE, i / (NOISE * NOISE)]
            .map(|v| (v as f32 + 0.5) / NOISE as f32);
        let lumps = big[0].at(at) * 0.625 + big[1].at(at) * 0.25 + big[2].at(at) * 0.125;
        let soft = gradient(at, 3, 5) * 0.6 + gradient(at, 7, 7) * 0.3 + gradient(at, 15, 9) * 0.15;
        shape.push(lumps + soft * 0.75);
        edge.push(small[0].at(at) * 0.65 + small[1].at(at) * 0.35);
    }
    let mut out = vec![0; count * 2];
    spread(&shape, &mut out, 0);
    spread(&edge, &mut out, 1);
    out
}

/// The colours of a sky, for the clouds: those in front (mean, with how much of the sky they cover, and brightest) and what
/// is behind (mean and brightest). Red is the lowest byte.
pub type Tones = [u32; 4];

/// One half of the picture of a sky.
struct Half {
    mean: Vec3,
    bright: Vec3,
    light: f32,
    count: usize,
}

fn half(pixels: impl Iterator<Item = u8>, palette: &Palette) -> Half {
    let mut all: Vec<Vec3> = pixels
        .map(|c| palette[usize::from(c)].map(f32::from))
        .collect();
    let light = |c: &Vec3| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    all.sort_by(|a, b| light(b).total_cmp(&light(a)));
    let mean = |of: &[Vec3]| {
        let count = of.len().max(1) as f32;
        [0, 1, 2].map(|k| of.iter().map(|c| c[k]).sum::<f32>() / count)
    };
    let whole = mean(&all);
    Half {
        bright: mean(&all[..(all.len() / 7).max(1).min(all.len())]),
        light: light(&whole) / 255.0,
        mean: whole,
        count: all.len(),
    }
}

/// `None`: there are no clouds in it, only stars or nothing.
pub fn tones(t: &Texture, palette: &Palette) -> Option<Tones> {
    let wide = t.width as usize;
    let whole = t
        .pixels
        .get(..wide * t.height as usize)
        .filter(|p| !p.is_empty() && wide >= 2)?;
    let middle = wide / 2;
    let rows = || whole.chunks_exact(wide);
    let mut front = half(
        rows()
            .flat_map(|r| &r[..middle])
            .copied()
            .filter(|&c| c != 0),
        palette,
    );
    let back = half(rows().flat_map(|r| &r[middle..]).copied(), palette);
    let mut cover = front.count as f32 / (middle * t.height as usize) as f32;
    let behind = (back.mean, back.bright);
    if cover < 0.05 || front.light < 0.01 {
        // no clouds in front: those behind, if the sky there is more than stars
        if back.light < 0.05 {
            return None;
        }
        (front, cover) = (back, 0.7);
    }
    let pack = |c: Vec3, a: f32| {
        let [r, g, b] = c.map(|v| v.clamp(0.0, 255.0).round() as u8);
        u32::from_le_bytes([r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8])
    };
    Some([
        pack(front.mean, cover),
        pack(front.bright, 1.0),
        pack(behind.0, 1.0),
        pack(behind.1, 1.0),
    ])
}

/// `r_skycolor`: as light as it was, in another colour (0 to 1).
pub fn dyed(tones: Tones, color: Vec3) -> Tones {
    let sum: f32 = color.iter().sum();
    if sum <= 0.0 {
        return tones;
    }
    tones.map(|t| {
        let [r, g, b, a] = t.to_le_bytes();
        let light = f32::from(r) + f32::from(g) + f32::from(b);
        let [r, g, b] = color.map(|c| (c * light / sum + 0.5).min(255.0) as u8);
        u32::from_le_bytes([r, g, b, a])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_is_spread_evenly_and_repeats() {
        let n = noise();
        assert_eq!(n.len(), NOISE * NOISE * NOISE * 2);
        for first in [0, 1] {
            let mut count = [0; 256];
            n.iter()
                .skip(first)
                .step_by(2)
                .for_each(|&v| count[usize::from(v)] += 1);
            assert_eq!(count, [1024; 256]);
        }
        let near = |a: usize, b: usize| (i32::from(n[a * 2]) - i32::from(n[b * 2])).abs();
        let jumps = (0..NOISE).map(|y| near(y * NOISE, y * NOISE + NOISE - 1));
        assert!(jumps.sum::<i32>() / (NOISE as i32) < 30);
    }

    #[test]
    fn a_sky_gives_its_colours_and_stars_give_none() {
        let mut palette = [[0; 3]; 256];
        palette[1] = [200, 100, 50];
        palette[2] = [10, 20, 90];
        let mut sky = Texture {
            width: 4,
            height: 1,
            pixels: vec![1, 0, 2, 2],
            ..Default::default()
        };
        let t = tones(&sky, &palette).unwrap();
        assert_eq!(
            t.map(u32::to_le_bytes),
            [
                [200, 100, 50, 128],
                [200, 100, 50, 255],
                [10, 20, 90, 255],
                [10, 20, 90, 255]
            ]
        );
        assert_eq!(dyed(t, [0.0, 0.0, 1.0])[1].to_le_bytes(), [0, 0, 255, 255]);
        sky.pixels = vec![0; 4];
        assert_eq!(tones(&sky, &palette), None);
        sky.pixels = vec![1; 3];
        assert_eq!(tones(&sky, &palette), None);
    }
}
