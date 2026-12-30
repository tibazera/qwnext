//! Reads the pictures and models that the packs have in place of the game's. Files and arithmetic only: made to run in
//! several threads.

use super::art::{Art, folders, is_body, stem};
use super::look::shade;
use crate::fs::Vfs;
use crate::world::bsp::Texture;
use crate::world::image::{self, Levels, Picture};
use crate::world::md3;
use crate::world::mdl::Model;
use crate::world::texture::{self, Palette, Surface, rgba};

/// The longest side of a file.
const LONGEST: u32 = 8192;
/// A body that cannot do every frame of the game's is left alone.
const BODY_FRAMES: usize = 143;
/// The width of Quake's own skin of a player: `gl_playermip` counts from it.
const SKIN_WIDTH: u32 = 296;

/// A picture by its name without the ending; what a `.pk3` has comes first.
pub fn read_picture(vfs: &Vfs, name: &[u8]) -> Option<Picture> {
    [&b".tga"[..], b".png", b".jpg"].iter().find_map(|end| {
        let file = vfs.read_pack_first([name, end].concat())?;
        let picture = image::load(&file)?;
        let good = picture.size.iter().all(|&n| n <= LONGEST);
        good.then_some(picture)
    })
}

/// Halves a picture until no side is longer than `most`.
fn shorten(mut p: Picture, most: u32) -> Picture {
    while p.size[0].max(p.size[1]) > most && p.size[0].min(p.size[1]) > 1 {
        p.rgba = image::half(p.size, &p.rgba);
        p.size = p.size.map(|n| n / 2);
    }
    p
}

/// ezQuake adds the luma to the lit texture: the colour is that of both, and the last number the share of the luma.
fn shine(p: &mut Picture, luma: &Picture) {
    let [w, h] = p.size.map(|n| n as usize);
    let [lw, lh] = luma.size.map(|n| n as usize);
    let from = luma.rgba.as_chunks::<4>().0;
    for (i, t) in p.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let l = from[y * lh / h * lw + x * lw / w].map(u32::from);
        let (mut glow, mut all) = (0, 0);
        for k in 0..3 {
            let add = l[k] * l[3] / 255;
            let sum = u32::from(t[k]) + add;
            glow += add;
            all += sum;
            t[k] = sum.min(255) as u8;
        }
        t[3] = (255 * glow).checked_div(all).unwrap_or(0) as u8;
    }
}

/// The first of `names` that is here, with its `_luma` when `glow`.
fn read_first(vfs: &Vfs, names: &[Vec<u8>], glow: bool, most: u32) -> Option<Picture> {
    names.iter().find_map(|name| {
        let mut p = read_picture(vfs, name)?;
        p.rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|t| t[3] = 0);
        let luma = glow.then(|| read_picture(vfs, &[name, &b"_luma"[..]].concat()));
        if let Some(luma) = luma.flatten() {
            shine(&mut p, &luma);
        }
        Some(shorten(p, most))
    })
}

/// A picture for a grate has the holes of the grate that the map has, smooth at their edges; and there the mean colour, so
/// that filtering does not bring another one in.
fn cut_holes(t: &Texture, p: &mut Picture) {
    let [w, h] = [t.width, t.height].map(|n| n as usize);
    let known = w > 0 && h > 0 && t.pixels.len() >= w.saturating_mul(h);
    let solid = |x: usize, y: usize| {
        let hole = t.pixels[y % h * w + x % w] == 255;
        if hole { 0.0 } else { 255.0 }
    };
    let [wide, high] = p.size.map(|n| n as f32);
    let (mut sum, mut count) = ([0_u64; 3], 0);
    let texels = p.rgba.as_chunks_mut::<4>().0;
    for (i, c) in texels.iter_mut().enumerate() {
        c[3] = 255;
        if !known {
            continue;
        }
        let [x, y] = [i % p.size[0] as usize, i / p.size[0] as usize];
        // between the four texels around
        let fx = (x as f32 + 0.5) * w as f32 / wide + w as f32 - 0.5;
        let fy = (y as f32 + 0.5) * h as f32 / high + h as f32 - 0.5;
        let (ix, iy) = (fx as usize, fy as usize);
        let (u, v) = (fx - ix as f32, fy - iy as f32);
        let row = |y: usize| solid(ix, y) * (1.0 - u) + solid(ix + 1, y) * u;
        c[3] = (row(iy) * (1.0 - v) + row(iy + 1) * v + 0.5) as u8;
        if c[3] >= 128 {
            (0..3).for_each(|k| sum[k] += u64::from(c[k]));
            count += 1;
        }
    }
    if count == 0 {
        return;
    }
    let mean = sum.map(|s| (s / count) as u8);
    for c in texels.iter_mut().filter(|c| c[3] < 128) {
        c[..3].copy_from_slice(&mean);
    }
}

/// The picture of the packs for texture `at` of a map. `map` is `dm3`, and `pack` what [`Art::pack`] says for it.
pub fn read_texture(
    vfs: &Vfs,
    art: &Art,
    map: (&str, Option<&str>),
    (at, t): (usize, &Texture),
) -> Option<Levels> {
    let names = art.texture_names(map, (at, &t.name), t.item != 0);
    let mut picture = read_first(vfs, &names, art.lumas, art.longest)?;
    if texture::surface(&t.name) == Surface::Holed {
        cut_holes(t, &mut picture);
    }
    Some(picture.into())
}

/// The body of the new players: a picture, and two grey ones for what takes the colours of the shirt and the trousers.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    base: Picture,
    layers: [Option<Picture>; 2],
}

/// A model as the packs have it.
#[derive(Clone, Debug, PartialEq)]
pub struct Dressed {
    pub model: Model,
    /// `None`: that of the model itself or, past the first, the first again.
    pub pictures: Vec<Option<Picture>>,
    pub body: Option<Body>,
}

impl Dressed {
    /// The skins as the GPU keeps them; an empty one is the first again.
    pub fn skins(&mut self, palette: &Palette) -> Vec<Option<Levels>> {
        let count = self.model.skins.len().max(self.pictures.len()).max(1);
        let mut pictures = std::mem::take(&mut self.pictures);
        pictures.resize(count, None);
        let own = |i: usize| {
            let pixels = self.model.skins.get(i)?;
            let size = [self.model.width, self.model.height];
            let rgba = rgba(pixels, palette);
            Some(Picture { size, rgba })
        };
        let all = pictures.into_iter().enumerate();
        all.map(|(i, p)| p.or_else(|| own(i)).map(Levels::from))
            .collect()
    }
}

/// `textures/models/v_axe_0` and `textures/v_axe_0`.
fn skin_names(model: &[u8], skin: usize) -> [Vec<u8>; 2] {
    let end = format!("_{skin}");
    ["textures/models/", "textures/"].map(|f| [f.as_bytes(), stem(model), end.as_bytes()].concat())
}

fn read_mdl(vfs: &Vfs, name: &[u8]) -> Option<Model> {
    Model::load(&vfs.read_pack_first(name)?).ok()
}

/// Without its ending.
fn cut_end(name: &[u8]) -> &[u8] {
    let dot = name.iter().rposition(|&c| c == b'.');
    &name[..dot.unwrap_or(name.len())]
}

/// The model of a pack for `progs/v_axe` or `maps/b_bh25`, and the folder that it is in.
fn find_md3(vfs: &Vfs, stem: &[u8], art: u8) -> Option<(Vec<u8>, &'static str)> {
    folders(art).into_iter().find_map(|folder| {
        let name = [folder.as_bytes(), stem, b".md3"].concat();
        Some((vfs.read_pack_first(name)?, folder))
    })
}

/// Whether a box of ammo or health (`maps/b_NAME.bsp`) has a model in the packs, which takes its place.
pub fn has_new_box(vfs: &Vfs, art: &Art, name: &[u8]) -> bool {
    let which = art.of(name);
    let stem = name.strip_suffix(b".bsp");
    let stem = stem.filter(|s| s.starts_with(b"maps/b_") && s.len() > 7 && which != 0);
    stem.is_some_and(|s| find_md3(vfs, s, which).is_some())
}

/// What the skins of weapons have: their own model, their own picture over ours, or both.
fn read_skin(vfs: &Vfs, art: &Art, name: &[u8], original: Option<&Model>) -> Option<Dressed> {
    let (weapon, id) = art.skin_of(name)?;
    let own = [format!("arsenal/{weapon}/{id}/").as_bytes(), stem(name)].concat();
    let model = match vfs.read([&own, &b".md3"[..]].concat()) {
        Some(file) => md3::load(&file).ok().map(|(m, _)| m),
        None => {
            let file = vfs.read([&own, &b".mdl"[..]].concat());
            file.and_then(|f| Model::load(&f).ok())
        }
    };
    let names = [[&own, &b"_0"[..]].concat()];
    let picture = || read_first(vfs, &names, art.lumas, art.longest);
    let dressed = |mut model: Model, picture| {
        md3::take_flags(&mut model, original);
        Some(Dressed {
            model,
            pictures: vec![picture],
            body: None,
        })
    };
    if let Some(model) = model {
        // without the game's own, there is nothing to fit it to
        let fits = match original {
            Some(original) => md3::fit(original, model)?,
            None => model,
        };
        return dressed(fits, picture());
    }
    let picture = picture()?;
    let (file, _) = find_md3(vfs, cut_end(name), art.of(name))?;
    let (ours, _) = md3::load(&file).ok()?;
    dressed(ours, Some(picture))
}

/// The model that takes the place of `name` (`progs/NAME.mdl` or a box, `maps/b_NAME.bsp`), or the game's own with other
/// pictures. `None`: nothing is other than in the game.
pub fn read_model(vfs: &Vfs, art: &Art, palette: &Palette, name: &[u8]) -> Option<Dressed> {
    let found = read_art(vfs, art, name);
    if art.lumas || is_body(name) {
        return found;
    }
    // without lumas what shines of the skins that are left goes dark; the bodies are painted in their own way
    let changed = found.is_some();
    let mut found = match found {
        Some(found) => found,
        None => Dressed {
            model: Model::load(&vfs.read(name)?).ok()?,
            pictures: Vec::new(),
            body: None,
        },
    };
    let model = &found.model;
    let mut dark = false;
    for (i, own) in model.skins.iter().enumerate() {
        if found.pictures.get(i).is_some_and(Option::is_some) || !md3::shines(own) {
            continue;
        }
        let mut rgba = rgba(own, palette);
        rgba.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|t| t[3] = 0);
        let size = [model.width, model.height];
        found.pictures.resize(found.pictures.len().max(i + 1), None);
        found.pictures[i] = Some(Picture { size, rgba });
        dark = true;
    }
    (changed || dark).then_some(found)
}

fn read_art(vfs: &Vfs, art: &Art, name: &[u8]) -> Option<Dressed> {
    let plain = |model| Dressed {
        model,
        pictures: Vec::new(),
        body: None,
    };
    if !art.body.is_empty() && is_body(name) {
        // the player's own file
        let own = read_mdl(vfs, format!("progs/players/{}.mdl", art.body).as_bytes());
        if let Some(own) = own.filter(|m| m.frame_count() >= BODY_FRAMES) {
            return Some(plain(own));
        }
    }
    let which = art.of(name);
    if which == 0 {
        return None;
    }
    let original = read_mdl(vfs, name);
    if let Some(found) = read_skin(vfs, art, name, original.as_ref()) {
        return Some(found);
    }
    let own_stem = cut_end(name);
    let new = find_md3(vfs, own_stem, which);
    let new = new.and_then(|(file, folder)| Some((md3::load(&file).ok()?, folder)));
    let same = |m: &Model| {
        let frames = original.as_ref().map(Model::frame_count);
        !is_body(name) || frames == Some(m.frame_count())
    };
    let new = new.filter(|((m, _), _)| same(m));
    let is_new = new.is_some();
    let (mut found, asked, folder) = match new {
        Some(((mut model, asked), folder)) => {
            if model.flags == 0 {
                md3::take_flags(&mut model, original.as_ref());
            }
            let mut found = plain(model);
            // the armour has three colours: pictures NAME_1 and NAME_2
            let skins = original.as_ref().map_or(1, |m| m.skins.len());
            found.pictures.resize(skins, None);
            (found, asked, folder)
        }
        None => {
            let own = original?;
            let mut found = plain(own);
            found.pictures.resize(found.model.skins.len(), None);
            (found, Vec::new(), "")
        }
    };
    if is_body(name) {
        // the old one keeps its own skin: the colours of the teams and skins/*.pcx need its layout
        if asked.is_empty() {
            return None;
        }
        let layer = |end: &str, glow| {
            let [first, _] = skin_names(b"progs/player.mdl", 0);
            let name = [folder.as_bytes(), &first, end.as_bytes()].concat();
            read_first(vfs, &[name], glow, art.longest)
        };
        let base = layer("", true)?;
        found.pictures = vec![Some(base.clone())];
        found.body = Some(Body {
            base,
            layers: [layer("_shirt", false), layer("_pants", false)],
        });
        return Some(found);
    }
    // a pack that shines in the dark would be a cheat, as ezQuake says too
    let glow = art.lumas && name != b"progs/backpack.mdl";
    let mut places = folders(which).to_vec();
    if !asked.is_empty() {
        places.insert(0, folder); // those of the model come first
    }
    for (i, picture) in found.pictures.iter_mut().enumerate() {
        let mut own = skin_names(name, i).to_vec();
        if i == 0 && !asked.is_empty() {
            // the picture that it asks for may be of another model, kept with the others
            let asked = cut_end(&asked);
            let last = asked.rsplit(|&c| c == b'/').next().unwrap_or(asked);
            own.insert(0, asked.to_vec());
            own.insert(1, own_stem.to_vec());
            own.push([&b"textures/models/"[..], last].concat());
        }
        let names: Vec<Vec<u8>> = places
            .iter()
            .flat_map(|f| own.iter().map(|n| [f.as_bytes(), n].concat()))
            .collect();
        *picture = read_first(vfs, &names, glow, art.longest);
    }
    let packed = || vfs.read_pack_first(name) != vfs.read(name);
    if !is_new && found.pictures.iter().all(Option::is_none) && !packed() {
        return None; // the very model of the game
    }
    Some(found)
}

impl Body {
    /// In the colours of a shirt and trousers: the grey picks the shade.
    pub fn dress(&self, palette: &Palette, colors: [u8; 2]) -> Picture {
        let mut p = self.base.clone();
        for (layer, color) in self.layers.iter().zip(colors) {
            let Some(layer) = layer.as_ref().filter(|l| l.size == p.size) else {
                continue;
            };
            let shades: [[u8; 3]; 256] = std::array::from_fn(|grey| {
                let at = grey as f32 / 255.0 * 15.0;
                let low = at as u8;
                let part = at - f32::from(low);
                let [low, high] = [low, (low + 1).min(15)].map(|n| shade(palette, color, n));
                std::array::from_fn(|k| {
                    let [low, high] = [low[k], high[k]].map(f32::from);
                    (low + (high - low) * part).round() as u8
                })
            });
            let grey = layer.rgba.as_chunks::<4>().0;
            for (t, l) in p.rgba.as_chunks_mut::<4>().0.iter_mut().zip(grey) {
                if l[0] != 0 {
                    let add = shades[usize::from(l[0])];
                    (0..3).for_each(|k| t[k] = t[k].saturating_add(add[k]));
                }
            }
        }
        p
    }

    /// A skin of one colour dresses it too, shaded by its own picture unless it is flat; one with a face and clothes does not
    /// fit.
    pub fn wear(&self, skin: Picture) -> Option<Picture> {
        let (mut sum, mut square, mut count, mut hue) = ([0.0_f64; 3], 0.0, 0_usize, [0_usize; 3]);
        let texels = skin.rgba.as_chunks::<4>().0;
        for c in texels {
            let (top, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            if top < 48 {
                continue; // the black around the figure
            }
            count += 1;
            (0..3).for_each(|k| sum[k] += f64::from(c[k]));
            square += f64::from(top) * f64::from(top);
            if top - low > top / 3 {
                hue[c.iter().position(|v| *v == top).unwrap_or(0).min(2)] += 1;
            }
        }
        if count == 0 {
            return None;
        }
        let mean = sum.map(|s| s / count as f64);
        let most = mean.into_iter().fold(0.0, f64::max);
        let flat = count > texels.len() * 9 / 10 && square / count as f64 - most * most < 400.0;
        if flat {
            return Some(skin);
        }
        if hue.into_iter().max() <= Some(count * 8 / 10) {
            return None;
        }
        let mut p = self.base.clone();
        let layers = self.layers.iter().flatten();
        let layers: Vec<_> = layers.filter(|l| l.size == p.size).collect();
        for (i, t) in p.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let own = t[0].max(t[1]).max(t[2]);
            let grey = layers.iter().fold(own, |g, l| g.max(l.rgba[i * 4]));
            let bright = (0.45 + 0.75 * f64::from(grey) / 255.0) * 255.0 / most;
            let bright = bright.min(255.0 / most);
            (0..3).for_each(|k| t[k] = (mean[k] * bright).min(255.0) as u8);
            t[3] = 0;
        }
        Some(p)
    }
}

/// `gl_playermip`: the skin of a player at half the size, again and again, whatever size it had.
pub fn shrink_skin(p: Picture, mip: u8) -> Picture {
    let width = (SKIN_WIDTH >> mip.min(8)).max(1);
    if mip == 0 || p.size[0] <= width || p.size[1] == 0 {
        return p;
    }
    let high = (u64::from(p.size[1]) * u64::from(width) / u64::from(p.size[0])).max(1);
    let size = [width, high as u32];
    let [w, h] = p.size.map(|n| n as usize);
    let [ow, oh] = size.map(|n| n as usize);
    let from = p.rgba.as_chunks::<4>().0;
    let mut rgba = Vec::with_capacity(ow * oh * 4);
    for y in 0..oh {
        for x in 0..ow {
            let (x0, x1) = (x * w / ow, (x + 1) * w / ow);
            let (y0, y1) = (y * h / oh, ((y + 1) * h / oh).max(y * h / oh + 1));
            let mut sum = [0_u64; 4];
            for row in y0..y1 {
                for t in &from[row * w + x0..row * w + x1] {
                    (0..4).for_each(|k| sum[k] += u64::from(t[k]));
                }
            }
            let count = ((x1 - x0) * (y1 - y0)) as u64;
            rgba.extend(sum.map(|s| (s / count.max(1)) as u8));
        }
    }
    Picture { size, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(size: [u32; 2], texel: [u8; 4]) -> Picture {
        let count = (size[0] * size[1]) as usize;
        Picture {
            size,
            rgba: texel.repeat(count),
        }
    }

    fn tga(size: [u8; 2], [r, g, b, a]: [u8; 4]) -> Vec<u8> {
        let mut head = vec![0; 18];
        (head[2], head[12], head[14], head[16]) = (2, size[0], size[1], 32);
        let count = usize::from(size[0]) * usize::from(size[1]);
        [head, [b, g, r, a].repeat(count)].concat()
    }

    fn game(name: &str) -> (std::path::PathBuf, impl Fn(&str, &[u8])) {
        let base = std::env::temp_dir().join(format!("qwnext-{name}-{}", std::process::id()));
        let own = base.clone();
        let put = move |file: &str, data: &[u8]| {
            let file = own.join("qw").join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, data).unwrap();
        };
        (base, put)
    }

    #[test]
    fn a_wall_with_its_luma() {
        let (base, put) = game("wall");
        put("textures/dm3/wall.tga", &tga([4, 2], [100, 0, 0, 255]));
        put("textures/dm3/wall_luma.tga", &tga([1, 1], [100, 0, 0, 255]));
        put("new/textures/wall.tga", &tga([2, 2], [0, 7, 0, 255]));
        let vfs = Vfs::new(&base, b"");
        let mut art = Art::default();
        let t = Texture {
            name: b"wall".to_vec(),
            ..Default::default()
        };
        assert_eq!(read_texture(&vfs, &art, ("dm3", None), (0, &t)), None);
        art.set("r_newart_world", "1");
        art.set("gl_max_size", "2");
        art.longest = 2;
        let p = read_texture(&vfs, &art, ("dm3", None), (0, &t)).unwrap();
        assert_eq!((p.size, p.levels.len()), ([2, 1], 2));
        // 200 of red, and a third of all that is counted comes from the luma
        assert_eq!(p.levels[0][..4], [200, 0, 0, 127]);
        art.lumas = false;
        let p = read_texture(&vfs, &art, ("dm3", None), (0, &t)).unwrap();
        assert_eq!(p.levels[0][..4], [100, 0, 0, 0]);
        art.set("r_newart_world", "2");
        let p = read_texture(&vfs, &art, ("dm3", None), (0, &t)).unwrap();
        assert_eq!(p.levels[0][..4], [0, 7, 0, 0]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_grate_keeps_its_holes() {
        let t = Texture {
            name: b"{grate".to_vec(),
            width: 2,
            height: 1,
            pixels: vec![255, 1],
            item: 0,
        };
        let mut p = picture([2, 1], [9, 8, 7, 0]);
        cut_holes(&t, &mut p);
        assert_eq!(p.rgba, [9, 8, 7, 0, 9, 8, 7, 255]);
    }

    #[test]
    fn a_body_takes_colours() {
        let mut palette = [[0; 3]; 256];
        palette[4 * 16 + 15] = [200, 10, 0];
        let body = Body {
            base: picture([1, 1], [100, 100, 100, 5]),
            layers: [Some(picture([1, 1], [255; 4])), None],
        };
        assert_eq!(body.dress(&palette, [4, 4]).rgba, [255, 110, 100, 5]);
        let red = picture([4, 4], [250, 0, 0, 0]);
        assert_eq!(body.wear(red.clone()), Some(red));
        let mut face = picture([4, 4], [250, 0, 0, 0]);
        face.rgba[..32].copy_from_slice(&[0, 90, 0, 0].repeat(8));
        assert_eq!(body.wear(face), None);
    }

    #[test]
    fn a_skin_gets_smaller() {
        let small = shrink_skin(picture([592, 388], [1, 2, 3, 0]), 1);
        assert_eq!((small.size, small.rgba.len()), ([148, 97], 148 * 97 * 4));
        assert_eq!(small.rgba[..4], [1, 2, 3, 0]);
        let same = picture([10, 10], [1; 4]);
        assert_eq!(shrink_skin(same.clone(), 1), same);
    }
}
