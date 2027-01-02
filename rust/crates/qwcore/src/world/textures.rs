//! Replacement texture, skybox, charset, and WAD2 picture helpers matching `src/client/textures.cpp`.
//! Uses the pure-Rust `image` crate (`png`, `tga`, `jpeg`) instead of C `stb_image`.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::fs::Vfs;
use crate::world::Picture;
use crate::world::bsp::{WorldTexture, load_bsp_world};

/// Maximum texture dimension (`gl_max_size`). Larger pictures are halved until they fit.
pub static PICTURE_LIMIT: AtomicU32 = AtomicU32::new(8192);

/// Returns a texture size limit clamped to both the requested value (`16..=8192`) and GPU memory.
pub fn texture_limit(wanted: i32, video_memory: u64) -> u32 {
    const GB: u64 = 1u64 << 30;
    let mem_cap = if video_memory < 3 * GB {
        512
    } else if video_memory < 11 * GB / 2 {
        1024
    } else {
        8192
    };
    (wanted.clamp(16, 8192) as u32).min(mem_cap)
}

/// Preferred art folders: `2` = new first, otherwise remastered first.
pub fn art_folders(art: i32) -> [&'static str; 3] {
    if art == 2 {
        ["new/", "", "remaster/"]
    } else {
        ["remaster/", "", "new/"]
    }
}

/// Returns whether a texture name is a sky surface (`sky...`, case-insensitive).
pub fn is_sky(name: &str) -> bool {
    name.as_bytes()
        .get(..3)
        .is_some_and(|s| s.eq_ignore_ascii_case(b"sky"))
}

/// Halves a picture's dimensions by averaging 2x2 texel blocks.
pub fn halved(from: &Picture) -> Picture {
    let w = from.w / 2;
    let h = from.h / 2;
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    let fw = from.w as usize;
    let stride = w as usize * 4;
    for y in 0..h as usize {
        let a = &from.rgba[2 * y * fw * 4..];
        let b = &a[fw * 4..];
        for i in 0..stride {
            let at = (i / 4) * 8 + (i % 4);
            let sum = u16::from(a[at])
                + u16::from(a[at + 4])
                + u16::from(b[at])
                + u16::from(b[at + 4])
                + 2;
            rgba[y * stride + i] = (sum / 4) as u8;
        }
    }
    Picture { w, h, rgba }
}

/// Box-downsamples `p` so its width is at most `width`.
pub fn shrink(p: &Picture, width: u32) -> Picture {
    if p.w == 0 || p.h == 0 || p.w <= width {
        return p.clone();
    }
    let out_w = width.max(1);
    let out_h = ((u64::from(p.h) * u64::from(out_w)) / u64::from(p.w)).max(1) as u32;
    let mut rgba = Vec::with_capacity((out_w as usize) * (out_h as usize) * 4);
    for y in 0..out_h {
        let y0 = (u64::from(y) * u64::from(p.h) / u64::from(out_h)) as usize;
        let y1 = (u64::from(y + 1) * u64::from(p.h) / u64::from(out_h)) as usize;
        for x in 0..out_w {
            let x0 = (u64::from(x) * u64::from(p.w) / u64::from(out_w)) as usize;
            let x1 = (u64::from(x + 1) * u64::from(p.w) / u64::from(out_w)) as usize;
            let mut sum = [0u64; 4];
            let count = ((x1 - x0) as u64) * ((y1 - y0) as u64);
            for v in y0..y1 {
                for u in x0..x1 {
                    let off = (v * (p.w as usize) + u) * 4;
                    for (k, slot) in sum.iter_mut().enumerate() {
                        *slot += u64::from(p.rgba[off + k]);
                    }
                }
            }
            for s in sum {
                rgba.push((s / count) as u8);
            }
        }
    }
    Picture {
        w: out_w,
        h: out_h,
        rgba,
    }
}

fn decode_picture(vfs: &Vfs, name: &str) -> Option<Picture> {
    for ext in [".tga", ".png", ".jpg"] {
        let Some(bytes) = vfs.read(&format!("{name}{ext}"), true, 0) else {
            continue;
        };
        let Ok(img) = image::load_from_memory(&bytes) else {
            continue;
        };
        let w = img.width();
        let h = img.height();
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
            continue;
        }
        return Some(Picture {
            w,
            h,
            rgba: img.into_rgba8().into_raw(),
        });
    }
    None
}

/// Loads the first existing picture from `names` (without extension), compositing `NAME_luma` when `glow` is true.
pub fn load_picture(vfs: &Vfs, names: &[String], glow: bool) -> Option<Picture> {
    let limit = PICTURE_LIMIT.load(Ordering::Relaxed);
    for name in names {
        let Some(mut p) = decode_picture(vfs, name) else {
            continue;
        };
        for a in p.rgba.iter_mut().skip(3).step_by(4) {
            *a = 0;
        }
        if glow && let Some(luma) = decode_picture(vfs, &format!("{name}_luma")) {
            let pw = p.w as usize;
            let ph = p.h as usize;
            let lw = luma.w as usize;
            let lh = luma.h as usize;
            for y in 0..ph {
                let ly = y * lh / ph;
                for x in 0..pw {
                    let lx = x * lw / pw;
                    let loff = (ly * lw + lx) * 4;
                    let toff = (y * pw + x) * 4;
                    let la = i32::from(luma.rgba[loff + 3]);
                    let mut glow_sum = 0i32;
                    let mut all_sum = 0i32;
                    for k in 0..3 {
                        let add = i32::from(luma.rgba[loff + k]) * la / 255;
                        let cur = i32::from(p.rgba[toff + k]);
                        glow_sum += add;
                        all_sum += cur + add;
                        p.rgba[toff + k] = (cur + add).min(255) as u8;
                    }
                    p.rgba[toff + 3] = if all_sum != 0 {
                        (255 * glow_sum / all_sum) as u8
                    } else {
                        0
                    };
                }
            }
        }
        while p.w.max(p.h) > limit && p.w.min(p.h) > 1 {
            p = halved(&p);
        }
        return Some(p);
    }
    None
}

/// Six cube-map faces packed sequentially as `size * size * 4 * 6` RGBA bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skybox {
    pub size: u32,
    pub faces: Vec<u8>,
}

/// Loads the six skybox pictures (`ft`, `bk`, `up`, `dn`, `rt`, `lf`) from `env/` or `gfx/env/`.
pub fn load_skybox(vfs: &Vfs, name: &str) -> Option<Skybox> {
    if name.is_empty() || name.contains('.') {
        return None;
    }
    const SIDES: [&str; 6] = ["ft", "bk", "up", "dn", "rt", "lf"];
    let max_side = 2048.min(PICTURE_LIMIT.load(Ordering::Relaxed));
    let mut loaded: [Option<Picture>; 6] = [const { None }; 6];
    let mut size = 0u32;
    for (i, side) in SIDES.iter().enumerate() {
        let mut pic = None;
        for folder in ["env/", "gfx/env/"] {
            for sep in ["", "_"] {
                if pic.is_none() {
                    pic = decode_picture(vfs, &format!("{folder}{name}{sep}{side}"));
                }
            }
        }
        let mut p = pic?;
        while p.w.min(p.h) > max_side {
            p = halved(&p);
        }
        size = size.max(p.w.min(p.h));
        loaded[i] = Some(p);
    }
    let sz = size as usize;
    let mut faces = vec![0u8; sz * sz * 4 * 6];
    for (i, side) in loaded.iter().enumerate() {
        let Some(p) = side else {
            return None;
        };
        let pw = p.w as usize;
        let ph = p.h as usize;
        for y in 0..sz {
            let sy = y * ph / sz;
            for x in 0..sz {
                let sx = x * pw / sz;
                let src = (sy * pw + sx) * 4;
                let dst = ((i * sz + y) * sz + x) * 4;
                faces[dst..dst + 4].copy_from_slice(&p.rgba[src..src + 4]);
            }
        }
    }
    Some(Skybox { size, faces })
}

/// Picture stems in `folder` (no extension, no spaces), sorted short-first (`2` before `10`).
pub fn picture_names(vfs: &Vfs, folder: &str) -> Vec<String> {
    let mut out = Vec::new();
    for f in vfs.folders(folder, true) {
        if f.contains(' ') {
            continue;
        }
        if let Some((stem, ext)) = f.rsplit_once('.')
            && matches!(ext, "png" | "tga" | "jpg")
        {
            out.push(stem.to_string());
        }
    }
    out.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    out.dedup();
    out
}

/// Available skybox names found under `env/` and `gfx/env/`.
pub fn sky_names(vfs: &Vfs) -> Vec<String> {
    let mut out = Vec::new();
    for folder in ["env", "gfx/env"] {
        for n in picture_names(vfs, folder) {
            if let Some(stem) = n.strip_suffix("up") {
                let clean = stem.strip_suffix('_').unwrap_or(stem);
                if !clean.is_empty() {
                    out.push(clean.to_string());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Available charset names: `off`, `original`, and anything under `textures/charsets`.
pub fn charset_names(vfs: &Vfs) -> Vec<String> {
    let mut out = vec!["off".to_string(), "original".to_string()];
    out.extend(picture_names(vfs, "textures/charsets"));
    out
}

/// Candidate replacement skin paths for `model` and `skin` index.
pub fn skin_names(model: &str, skin: i32) -> Vec<String> {
    let start = model.rfind('/').map_or(0, |i| i + 1);
    let end = model.rfind('.').unwrap_or(model.len()).max(start);
    let id = format!("{}_{skin}", &model[start..end]);
    vec![format!("textures/models/{id}"), format!("textures/{id}")]
}

fn is_blank(t: &WorldTexture) -> bool {
    t.pixels
        .first()
        .is_some_and(|&first| t.pixels.iter().all(|&p| p == first))
}

/// Fills single-color placeholder textures in `textures` from matching entries in `from`.
pub fn borrow_textures(textures: &mut [WorldTexture], from: &[WorldTexture]) -> usize {
    let mut n = 0;
    for t in textures.iter_mut() {
        if !is_blank(t) {
            continue;
        }
        if let Some(src) = from.iter().find(|o| {
            o.name.eq_ignore_ascii_case(&t.name)
                && o.width == t.width
                && o.height == t.height
                && !o.pixels.is_empty()
                && !is_blank(o)
        }) {
            t.pixels = src.pixels.clone();
            n += 1;
        }
    }
    n
}

/// Fills single-color textures from shadowed copies of `map` in `vfs`.
pub fn fill_blank_textures(vfs: &Vfs, map: &str, textures: &mut [WorldTexture]) -> usize {
    let mut n = 0;
    for copy in 1..8 {
        if !textures.iter().any(is_blank) {
            break;
        }
        let Some(bytes) = vfs.read(map, false, copy) else {
            break;
        };
        if let Some(other) = load_bsp_world(&bytes) {
            n += borrow_textures(textures, &other.textures);
        }
    }
    n
}

/// Player texture pack metadata discovered under `textures/packs/<map>/<name>/`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TexturePack {
    pub map: String,
    pub name: String,
    pub pictures: Vec<String>,
}

/// Discovers texture packs in `vfs`.
pub fn texture_packs(vfs: &Vfs) -> Vec<TexturePack> {
    let mut out = Vec::new();
    for map in vfs.folders("textures/packs", false) {
        for name in vfs.folders(&format!("textures/packs/{map}"), false) {
            if name == "off"
                || name.len() > 60
                || name.chars().any(|c| matches!(c, '"' | ';' | '$' | '%'))
            {
                continue;
            }
            let folder = format!("textures/packs/{map}/{name}");
            let mut pictures = Vec::new();
            for f in vfs.folders(&folder, true) {
                let Some((stem, ext)) = f.rsplit_once('.') else {
                    continue;
                };
                if !matches!(ext, "png" | "tga" | "jpg") {
                    continue;
                }
                if stem == "preview" {
                    pictures = vec![format!("{folder}/{f}")];
                    break;
                }
                if pictures.len() < 2 && !f.contains("_luma.") {
                    pictures.push(format!("{folder}/{f}"));
                }
            }
            if !pictures.is_empty() {
                out.push(TexturePack {
                    map: map.clone(),
                    name,
                    pictures,
                });
            }
        }
    }
    out
}

/// Resolves the active texture pack folder for `map`, or empty string when none applies.
pub fn pack_folder(packs: &[TexturePack], map: &str, chosen: &str, any_map: &str) -> String {
    let want = if chosen.is_empty() { any_map } else { chosen };
    for place in [map, "all"] {
        if let Some(p) = packs.iter().find(|p| p.map == place && p.name == want) {
            return format!("textures/packs/{place}/{}", p.name);
        }
    }
    String::new()
}

fn le_u32(bytes: &[u8], off: usize) -> Option<usize> {
    let s = bytes.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// Decodes a lump from `gfx.wad` using `gfx/palette.lmp`, enlarged by `zoom`.
pub fn wad_picture(vfs: &Vfs, name: &str, zoom: usize) -> Option<Picture> {
    let wad = vfs.read("gfx.wad", false, 0)?;
    let pal = vfs.read("gfx/palette.lmp", false, 0)?;
    if pal.len() < 768 || wad.len() < 12 || &wad[..4] != b"WAD2" || zoom == 0 {
        return None;
    }
    let count = le_u32(&wad, 4)?;
    let dir = le_u32(&wad, 8)?;
    for i in 0..count {
        let e = dir.checked_add(i.checked_mul(32)?)?;
        if e.checked_add(32)? > wad.len() {
            break;
        }
        let mut at = le_u32(&wad, e)?;
        let raw_name = &wad[e + 16..e + 32];
        let end = raw_name.iter().position(|&b| b == 0).unwrap_or(16);
        let lump = String::from_utf8_lossy(&raw_name[..end]).to_ascii_lowercase();
        if lump != name {
            continue;
        }
        let letters = name == "conchars";
        let (w, h) = if letters {
            (128usize, 128usize)
        } else {
            if at > wad.len() || wad.len() - at < 8 {
                continue;
            }
            let w = le_u32(&wad, at)?;
            let h = le_u32(&wad, at + 4)?;
            at += 8;
            (w, h)
        };
        if w == 0 || h == 0 || w > 512 || h > 512 || at > wad.len() || wad.len() - at < w * h {
            continue;
        }
        let pw = w * zoom;
        let ph = h * zoom;
        let transparent = if letters { 0u8 } else { 255u8 };
        let mut rgba = vec![0u8; pw * ph * 4];
        for t in 0..pw * ph {
            let sy = (t / pw) / zoom;
            let sx = (t % pw) / zoom;
            let c = wad[at + sy * w + sx];
            if c != transparent {
                let p_off = usize::from(c) * 3;
                rgba[t * 4..t * 4 + 3].copy_from_slice(&pal[p_off..p_off + 3]);
                rgba[t * 4 + 3] = 255;
            }
        }
        return Some(Picture {
            w: pw as u32,
            h: ph as u32,
            rgba,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_folders_and_skin_names() {
        let gb = 1u64 << 30;
        assert_eq!(texture_limit(4096, 2 * gb), 512);
        assert_eq!(texture_limit(4096, 4 * gb), 1024);
        assert_eq!(texture_limit(4096, 8 * gb), 4096);
        assert_eq!(art_folders(2), ["new/", "", "remaster/"]);
        assert_eq!(art_folders(1), ["remaster/", "", "new/"]);
        assert!(is_sky("SKY1"));
        assert!(!is_sky("wall"));
        assert_eq!(
            skin_names("progs/g_rock.mdl", 0),
            vec!["textures/models/g_rock_0", "textures/g_rock_0"]
        );
    }

    #[test]
    fn shrink_and_halve_average_pixels() {
        let p = Picture {
            w: 4,
            h: 4,
            rgba: vec![200u8; 4 * 4 * 4],
        };
        let h = halved(&p);
        assert_eq!((h.w, h.h), (2, 2));
        assert!(h.rgba.iter().all(|&b| b == 200));
        let s = shrink(&p, 2);
        assert_eq!((s.w, s.h), (2, 2));
        assert!(s.rgba.iter().all(|&b| b == 200));
    }
}
