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

fn column(v: f32) -> i32 {
    (v.clamp(-32768.0, 32768.0) / 128.0).floor() as i32
}

struct FloorTri {
    p: [[f32; 3]; 3],
    lm: [[f32; 2]; 3],
}

/// Spatial index (`R_LightPoint`) over model 0's lightmapped triangles grouped by 128-unit columns.
#[derive(Default)]
pub struct FloorLight {
    tris: Vec<FloorTri>,
    cells: Vec<Vec<u32>>,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
}

impl FloorLight {
    /// Builds the floor light index from `w` after [`build_lightmap_atlas`] has rewritten vertex UVs.
    pub fn new(w: &BspWorld) -> Self {
        if w.lighting.is_empty() || w.models.is_empty() {
            return Self::default();
        }
        let mut x0 = 1000i32;
        let mut y0 = 1000i32;
        let mut x1 = -1000i32;
        let mut y1 = -1000i32;
        let mut tris = Vec::new();
        let m0 = &w.models[0];
        for fi in m0.first_face..m0.first_face + m0.num_faces {
            let f = &w.faces[fi as usize];
            if f.lm_w == 0 {
                continue;
            }
            let mut i = 0u32;
            while i + 2 < f.index_count {
                let v0 = &w.vertices[w.indices[(f.first_index + i) as usize] as usize];
                let v1 = &w.vertices[w.indices[(f.first_index + i + 1) as usize] as usize];
                let v2 = &w.vertices[w.indices[(f.first_index + i + 2) as usize] as usize];
                let p = [v0.pos, v1.pos, v2.pos];
                let lm = [v0.lm, v1.lm, v2.lm];
                let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
                if area.abs() >= 0.01 {
                    for pt in &p {
                        x0 = x0.min(column(pt[0]));
                        x1 = x1.max(column(pt[0]));
                        y0 = y0.min(column(pt[1]));
                        y1 = y1.max(column(pt[1]));
                    }
                    tris.push(FloorTri { p, lm });
                }
                i += 3;
            }
        }
        if tris.is_empty() {
            return Self::default();
        }
        let gw = x1 - x0 + 1;
        let gh = y1 - y0 + 1;
        let mut cells = vec![Vec::new(); (gw as usize) * (gh as usize)];
        for (idx, tri) in tris.iter().enumerate() {
            let ax = tri.p[0][0].min(tri.p[1][0]).min(tri.p[2][0]);
            let bx = tri.p[0][0].max(tri.p[1][0]).max(tri.p[2][0]);
            let ay = tri.p[0][1].min(tri.p[1][1]).min(tri.p[2][1]);
            let by = tri.p[0][1].max(tri.p[1][1]).max(tri.p[2][1]);
            for y in column(ay)..=column(by) {
                for x in column(ax)..=column(bx) {
                    cells[((y - y0) * gw + (x - x0)) as usize].push(idx as u32);
                }
            }
        }
        Self {
            tris,
            cells,
            x0,
            y0,
            w: gw,
            h: gh,
        }
    }

    /// Samples floor brightness under `p` (`1.0` normal, `1.0` in unlit maps, `0.0` with no floor below).
    pub fn at(&self, a: &LightmapAtlas, p: [f32; 3]) -> f32 {
        if self.cells.is_empty() || a.size == 0 {
            return 1.0;
        }
        let x = column(p[0]) - self.x0;
        let y = column(p[1]) - self.y0;
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return 0.0;
        }
        let mut best = -1e9f32;
        let mut u = 0.0f32;
        let mut v = 0.0f32;
        for &idx in &self.cells[(y * self.w + x) as usize] {
            let t = &self.tris[idx as usize];
            let ax = t.p[1][0] - t.p[0][0];
            let ay = t.p[1][1] - t.p[0][1];
            let bx = t.p[2][0] - t.p[0][0];
            let by = t.p[2][1] - t.p[0][1];
            let cx = p[0] - t.p[0][0];
            let cy = p[1] - t.p[0][1];
            let area = ax * by - ay * bx;
            let s = (cx * by - cy * bx) / area;
            let r = (ax * cy - ay * cx) / area;
            if s < -0.001 || r < -0.001 || s + r > 1.001 {
                continue;
            }
            let z = t.p[0][2] + s * (t.p[1][2] - t.p[0][2]) + r * (t.p[2][2] - t.p[0][2]);
            if z > p[2] + 1.0 || z <= best {
                continue;
            }
            best = z;
            u = t.lm[0][0] + s * (t.lm[1][0] - t.lm[0][0]) + r * (t.lm[2][0] - t.lm[0][0]);
            v = t.lm[0][1] + s * (t.lm[1][1] - t.lm[0][1]) + r * (t.lm[2][1] - t.lm[0][1]);
        }
        if best < -1e8 {
            return 0.0;
        }
        let size_f = a.size as f32;
        let px = (u * size_f - 0.5).clamp(0.0, size_f - 1.001);
        let py = (v * size_f - 0.5).clamp(0.0, size_f - 1.001);
        let ix = px as usize;
        let iy = py as usize;
        let fx = px - ix as f32;
        let fy = py - iy as f32;
        let n = a.channels as usize;
        let row = (a.size as usize) * n;
        let base = iy * row + ix * n + n - 1;
        let l00 = f32::from(a.pixels[base]);
        let l10 = f32::from(a.pixels[base + n]);
        let l01 = f32::from(a.pixels[base + row]);
        let l11 = f32::from(a.pixels[base + row + n]);
        ((l00 * (1.0 - fx) + l10 * fx) * (1.0 - fy) + (l01 * (1.0 - fx) + l11 * fx) * fy) / 128.0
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
