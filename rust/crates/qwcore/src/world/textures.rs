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

pub fn art_folders(art: i32) -> &'static [&'static str] {
    match art {
        2 => &["new/"],
        3 => &["nquake/"],
        4 => &["camquake/", "nquake/"],
        5 => &["faithful/"],
        6 => &["competitive/", "remaster/", ""],
        _ => &["remaster/", ""],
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
    Picture {
        w,
        h,
        rgba,
        packed: None,
    }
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
        packed: None,
        w: out_w,
        h: out_h,
        rgba,
    }
}

use crate::client::texcache::{Source, TextureCache};
use image::{ImageFormat, ImageReader};
use std::{
    io::Cursor,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize},
    },
    thread,
};

fn reader(bytes: &[u8]) -> ImageReader<Cursor<&[u8]>> {
    ImageReader::with_format(
        Cursor::new(bytes),
        image::guess_format(bytes).unwrap_or(ImageFormat::Tga),
    )
}
fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    reader(bytes)
        .into_dimensions()
        .ok()
        .filter(|&(w, h)| w.min(h) > 0 && w.max(h) <= 8192)
}
/// A PNG, JPG or TGA, no side longer than 8192.
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    let (w, h) = dimensions(bytes)?;
    let rgba = reader(bytes).decode().ok()?.into_rgba8().into_raw();
    Some(Picture {
        w,
        h,
        rgba,
        packed: None,
    })
}
fn files<'a>(vfs: &'a Vfs, name: &'a str) -> impl Iterator<Item = Vec<u8>> + 'a {
    ["tga", "png", "jpg"]
        .into_iter()
        .filter_map(move |ext| vfs.read(&format!("{name}.{ext}"), true, 0))
}
fn decode_picture(vfs: &Vfs, name: &str) -> Option<Picture> {
    files(vfs, name).find_map(|b| decode(&b))
}

#[derive(Clone, Copy)]
pub struct Pictures<'a> {
    pub vfs: &'a Vfs,
    pub limit: u32,
    pub cache: Option<&'a TextureCache>,
}
impl Pictures<'_> {
    pub fn load(&self, names: &[String], glow: bool, packed: bool) -> Option<Picture> {
        for name in names {
            let Some((file, (w, h))) =
                files(self.vfs, name).find_map(|b| dimensions(&b).map(|size| (b, size)))
            else {
                continue;
            };
            let luma = if glow {
                files(self.vfs, &format!("{name}_luma")).find(|b| dimensions(b).is_some())
            } else {
                None
            };
            let source = Source {
                file,
                luma,
                limit: self.limit,
            };
            let keep = self
                .cache
                .filter(|_| packed && w >= 512 && h >= 64)
                .map(|c| (c, source.key()));
            if let Some((cache, key)) = keep
                && let Some(p) = cache.find(key)
            {
                return Some(p);
            }
            if let Some(p) = open_picture(&source.file, source.luma.as_deref(), self.limit) {
                if let Some((cache, key)) = keep {
                    cache.want(key, source)
                }
                return Some(p);
            }
        }
        None
    }
}
pub fn load_picture(vfs: &Vfs, names: &[String], glow: bool) -> Option<Picture> {
    Pictures {
        vfs,
        limit: PICTURE_LIMIT.load(Ordering::Relaxed),
        cache: None,
    }
    .load(names, glow, false)
}
pub fn open_picture(file: &[u8], luma: Option<&[u8]>, limit: u32) -> Option<Picture> {
    let mut p = decode(file)?;
    for a in p.rgba.iter_mut().skip(3).step_by(4) {
        *a = 0;
    }
    if let Some(luma) = luma.and_then(decode) {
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

    Some(p)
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
    let end = model
        .rfind('.')
        .filter(|&i| i >= start)
        .unwrap_or(model.len());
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
            packed: None,
            w: pw as u32,
            h: ph as u32,
            rgba,
        });
    }
    None
}

pub fn load_simple(vfs: &Vfs, model: &str, skin: i32, mut ours: i32) -> Option<Picture> {
    let (stem, _) = model.rsplit('/').next()?.rsplit_once('.')?;
    if matches!(stem, "" | "player" | "eyes") {
        return None;
    }
    let end = format!("{stem}_{skin}");
    let name = format!("simple_{end}");
    if ours == 3 {
        for dir in ["models/", "bmodels/", ""] {
            if let Some(p) = decode_picture(vfs, &format!("nquake/textures/{dir}{name}")) {
                return Some(p);
            }
        }
        ours = 0;
    }
    let dir = if stem.starts_with("b_") {
        "bmodels"
    } else {
        "models"
    };
    let mut places = [
        format!("textures/qwnext/sign_{end}"),
        format!("textures/qwnext/{name}"),
        format!("textures/{dir}/{name}"),
        format!("textures/{name}"),
    ];
    match ours {
        2 => places.swap(0, 1),
        0 => places.rotate_left(2),
        _ => {}
    }
    places.iter().find_map(|n| decode_picture(vfs, n))
}

pub fn load_crosshair(vfs: &Vfs, name: &str) -> Option<Picture> {
    if name.is_empty() || name.contains("..") {
        return None;
    }
    decode_picture(vfs, &format!("crosshairs/{name}"))
}
pub fn load_charset(vfs: &Vfs, name: &str) -> Option<Picture> {
    if name == "original" {
        return wad_picture(vfs, "conchars", 1);
    }
    let mut p = decode_picture(vfs, &format!("textures/charsets/{name}"))?;
    if p.w.min(p.h) < 16 {
        return None;
    }
    if p.rgba.as_chunks::<4>().0.iter().all(|c| c[3] == 255) {
        for c in p.rgba.as_chunks_mut::<4>().0 {
            c[3] = c[0].max(c[1]).max(c[2]);
        }
    }
    Some(p)
}
pub fn load_wad_picture(vfs: &Vfs, name: &str, packed: bool, folder: &str) -> Option<Picture> {
    if packed {
        for f in [folder, "wad"] {
            if (folder != "hud_remaster" || f == folder)
                && let Some(p) = decode_picture(vfs, &format!("textures/{f}/{name}"))
            {
                return Some(p);
            }
        }
    }
    if name.len() == 7 && name.starts_with("digit_") {
        let all = wad_picture(vfs, "conchars", 8)?;
        let n = 18 + name.as_bytes()[6].saturating_sub(b'0').min(9) as usize;
        let mut rgba = vec![];
        for y in 0..64 {
            let i = (n / 16 * 64 + y) * all.w as usize * 4 + n % 16 * 256;
            rgba.extend_from_slice(all.rgba.get(i..i + 256)?);
        }
        return Some(Picture {
            w: 64,
            h: 64,
            rgba,
            packed: None,
        });
    }
    wad_picture(vfs, name, 8)
}

pub(crate) fn parallel<T: Send>(
    parts: impl ExactSizeIterator<Item = T> + Send,
    stop: &AtomicBool,
    work: impl Fn(T) + Sync,
) {
    let count = parts
        .len()
        .min(16)
        .min(thread::available_parallelism().map_or(1, usize::from));
    let queue = Mutex::new(parts);
    let run = || {
        while !stop.load(Ordering::Relaxed) {
            let Some(part) = queue.lock().ok().and_then(|mut q| q.next()) else {
                break;
            };
            work(part);
        }
    };
    thread::scope(|scope| {
        for _ in 1..count {
            if thread::Builder::new().spawn_scoped(scope, run).is_err() {
                break;
            }
        }
        run();
    });
}

pub struct Replacements<'a> {
    pub world: i32,
    pub items: i32,
    pub pack: &'a str,
    pub glow: bool,
}
pub fn replace_textures(
    pictures: Pictures<'_>,
    map: &str,
    textures: &mut [WorldTexture],
    settings: Replacements<'_>,
    stop: &AtomicBool,
    then: impl Fn(usize, &WorldTexture) + Sync,
) -> usize {
    let Replacements {
        world,
        items,
        pack,
        glow,
    } = settings;
    let file = map.rsplit('/').next().unwrap_or_default();
    let map = file.rsplit_once('.').map_or(file, |s| s.0);
    let found = AtomicUsize::new(0);
    parallel(textures.iter_mut().enumerate(), stop, |(i, t)| {
        let item = t.item != 0;
        let look = if !item {
            world
        } else if t.look != 0 {
            t.look
        } else {
            items
        };
        let enabled = if item {
            !t.name.is_empty() && look != 0
        } else {
            world != 0 || !pack.is_empty()
        };
        if enabled && !is_sky(&t.name) {
            let name = if t.name.is_empty() {
                format!("unnamed_{i}")
            } else if let Some(rest) = t.name.strip_prefix('*') {
                format!("#{rest}")
            } else {
                t.name.clone()
            };
            let mut names = vec![];
            if !item && !pack.is_empty() {
                names.push(format!("{pack}/{name}"))
            }
            if look != 0 {
                let dir = if item { "bmodels" } else { map };
                for f in art_folders(look) {
                    names.push(format!("{f}textures/{dir}/{name}"));
                    names.push(format!("{f}textures/{name}"));
                }
            }
            if let Some(p) = pictures.load(&names, glow, !name.starts_with('{')) {
                t.picture = p;
                found.fetch_add(1, Ordering::Relaxed);
            }
        }
        if !stop.load(Ordering::Relaxed) {
            then(i, t)
        }
    });
    found.into_inner()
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
        assert_eq!(art_folders(2), ["new/"]);
        assert_eq!(art_folders(1), ["remaster/", ""]);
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
            packed: None,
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
