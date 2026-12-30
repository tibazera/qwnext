//! Lightmap atlas packing and lightstyle evaluation matching `src/world/lightmap.cpp`.

use crate::world::bsp::BspWorld;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LightmapAtlas {
    /// Square power-of-two atlas dimension; `0` if faces did not fit in `4096x4096`.
    pub size: u32,
    /// `1` for greyscale, `4` for RGB + grey.
    pub channels: u32,
    pub pixels: Vec<u8>,
    pub face_pos: Vec<[u16; 2]>,
}

/// Converts a Quake lightstyle pattern (`"m"`, `"mmnmm..."`) to its intensity scale at time `t`.
/// `"m"` is `1.0`. An empty string returns `1.0`.
pub fn lightstyle_scale(pattern: &str, t: f64) -> f32 {
    if pattern.is_empty() {
        return 1.0;
    }
    let bytes = pattern.as_bytes();
    let i = ((t.max(0.0) * 10.0) as usize) % bytes.len();
    let v = (i32::from(bytes[i]) - i32::from(b'a')).clamp(0, 25);
    (v * 22) as f32 / 264.0
}

fn compose(
    a: &mut LightmapAtlas,
    w: &BspWorld,
    scale: &[f32; 64],
    old: Option<&[f32; 64]>,
) -> (u32, u32) {
    let mut first = a.size;
    let mut last = 0u32;
    let stride = a.size as usize;
    let ch = a.channels as usize;

    for (fi, f) in w.faces.iter().enumerate() {
        if f.lm_w == 0 {
            continue;
        }
        if let Some(prev) = old {
            let mut moved = false;
            if f.lightofs >= 0 {
                for &s in &f.styles {
                    if s == 255 {
                        break;
                    }
                    if (s as usize) < 64 && scale[s as usize] != prev[s as usize] {
                        moved = true;
                    }
                }
            }
            if !moved {
                continue;
            }
        }
        let fx = a.face_pos[fi][0] as usize;
        let fy = a.face_pos[fi][1] as usize;
        first = first.min(fy as u32);
        last = last.max(fy as u32 + u32::from(f.lm_h));
        let area = usize::from(f.lm_w) * usize::from(f.lm_h);
        for y in 0..usize::from(f.lm_h) {
            for x in 0..usize::from(f.lm_w) {
                let mut sum = [0.0f32; 4]; // RGB, grey last
                if f.lightofs >= 0 {
                    for (s, &style) in f.styles.iter().enumerate() {
                        if style == 255 {
                            break;
                        }
                        let luxel = f.lightofs as usize + s * area + y * usize::from(f.lm_w) + x;
                        let much = if (style as usize) < 64 {
                            scale[style as usize]
                        } else {
                            1.0
                        };
                        sum[3] += f32::from(w.lighting[luxel]) * much;
                        if ch == 4 {
                            for (k, slot) in sum[..3].iter_mut().enumerate() {
                                *slot += f32::from(w.colors[luxel * 3 + k]) * much;
                            }
                        }
                    }
                }
                let out_off = ((fy + y) * stride + fx + x) * ch;
                for k in 0..ch {
                    a.pixels[out_off + k] = (sum[4 - ch + k] + 0.5).min(255.0) as u8;
                }
            }
        }
    }
    (first.min(last), last)
}

/// Packs all lightmapped faces into a power-of-two atlas (256..=4096) with a 1-luxel border,
/// rewriting vertex `lm` coordinates into `0..1` atlas UVs.
pub fn build_lightmap_atlas(w: &mut BspWorld, style_scale: &[f32; 64]) -> LightmapAtlas {
    let mut order: Vec<usize> = (0..w.faces.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(w.faces[i].lm_h));

    let mut size = 256u32;
    while size <= 4096 {
        let channels = if w.colors.is_empty() { 1 } else { 4 };
        let mut a = LightmapAtlas {
            size,
            channels,
            pixels: Vec::new(),
            face_pos: vec![[0, 0]; w.faces.len()],
        };
        let mut x = 0u32;
        let mut y = 0u32;
        let mut shelf = 0u32;
        let mut fit = true;
        for &fi in &order {
            let f = &w.faces[fi];
            if f.lm_w == 0 {
                continue;
            }
            let fw = u32::from(f.lm_w) + 1;
            let fh = u32::from(f.lm_h) + 1;
            if x + fw > size {
                x = 0;
                y += shelf;
                shelf = 0;
            }
            if fw > size || y + fh > size {
                fit = false;
                break;
            }
            a.face_pos[fi] = [x as u16, y as u16];
            x += fw;
            shelf = shelf.max(fh);
        }
        if !fit {
            size *= 2;
            continue;
        }
        a.pixels = vec![0u8; (size as usize) * (size as usize) * (channels as usize)];
        compose(&mut a, w, style_scale, None);
        let size_f = size as f32;
        for (fi, f) in w.faces.iter().enumerate() {
            if f.lm_w == 0 || f.index_count == 0 {
                continue;
            }
            let first = w.indices[f.first_index as usize] as usize;
            let last = w.indices[(f.first_index + f.index_count - 1) as usize] as usize;
            for v in &mut w.vertices[first..=last] {
                v.lm[0] = (f32::from(a.face_pos[fi][0]) + v.lm[0]) / size_f;
                v.lm[1] = (f32::from(a.face_pos[fi][1]) + v.lm[1]) / size_f;
            }
        }
        return a;
    }
    LightmapAtlas::default()
}

/// Recomputes atlas luxels for updated lightstyle scales, returning the dirty row range `[first, last)`.
pub fn update_lightmap_atlas(
    a: &mut LightmapAtlas,
    w: &BspWorld,
    style_scale: &[f32; 64],
    old: Option<&[f32; 64]>,
) -> (u32, u32) {
    if a.size == 0 {
        (0, 0)
    } else {
        compose(a, w, style_scale, old)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lightstyle_matches_quake_curve() {
        assert!((lightstyle_scale("", 0.0) - 1.0).abs() < 1e-6);
        assert!((lightstyle_scale("m", 0.0) - 1.0).abs() < 1e-6);
        assert!((lightstyle_scale("a", 0.0) - 0.0).abs() < 1e-6);
        assert!((lightstyle_scale("am", 0.1) - 1.0).abs() < 1e-6);
    }
}
