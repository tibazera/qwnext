//! CPU side of client/assets.cpp. All inputs can be shared by map and model workers.
use super::{
    arsenal::{WeaponSkin, fit_model, parse_skin, skin_id, weapon_of},
    looks::*,
    texcache::TextureCache,
};
use crate::{
    fs::Vfs,
    world::{
        Picture,
        bsp::*,
        collision::{CONTENTS_SLIME, CONTENTS_SOLID, CONTENTS_WATER, Collision},
        lightmap::{LightmapAtlas, build_lightmap_atlas},
        mdl::*,
        textures::*,
    },
};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewArt {
    pub world: i32,
    pub weapons: i32,
    pub items: i32,
    pub players: i32,
    pub pack: bool,
    pub skins: BTreeMap<String, String>,
    pub max_size: u32,
    pub texture_pack: String,
    pub models: BTreeMap<String, i32>,
    pub body: String,
    pub color_light: bool,
    pub lumas: bool,
    pub player_mip: i32,
    pub cached: bool,
}
impl Default for NewArt {
    fn default() -> Self {
        Self {
            world: 0,
            weapons: 0,
            items: 0,
            players: 0,
            pack: true,
            skins: BTreeMap::new(),
            max_size: 8192,
            texture_pack: String::new(),
            models: BTreeMap::new(),
            body: String::new(),
            color_light: true,
            lumas: true,
            player_mip: 0,
            cached: false,
        }
    }
}
pub fn own_bodies(vfs: &Vfs) -> Vec<WeaponSkin> {
    let mut names: Vec<_> = vfs
        .folders("progs/players", true)
        .into_iter()
        .filter_map(|s| {
            let (stem, ext) = s.rsplit_once('.')?;
            (matches!(ext, "mdl" | "md3") && skin_id(stem)).then(|| stem.to_owned())
        })
        .collect();
    names.sort();
    names.dedup();
    let mut out = vec![];
    for n in names {
        let bytes = vfs
            .read(&format!("progs/players/{n}.txt"), true, 0)
            .unwrap_or_default();
        let mut skin = parse_skin("player", &n, &String::from_utf8_lossy(&bytes));
        if skin.name == n {
            skin.name[..1].make_ascii_uppercase();
        }
        out.push(skin);
    }
    out.sort_by_key(|s| s.frags);
    out
}
fn basename(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or_default()
}
pub fn new_art(model: &str, art: &NewArt) -> i32 {
    let n = basename(model);
    if n.starts_with("eyes.") || (!art.pack && n.starts_with("backpack.")) {
        return 0;
    }
    if let Some(&which) = art.models.get(n.split_once('.').map_or(n, |p| p.0)) {
        return which;
    }
    if let Some(s) = art.skins.get(weapon_of(model))
        && let Some(i) = [
            "quake",
            "remastered",
            "new",
            "nquake",
            "camquake",
            "faithful",
        ]
        .iter()
        .position(|&name| name == s)
    {
        return i as i32;
    }
    if art.items == 5 && (n.starts_with("h_player.") || n.starts_with("gib")) {
        return 5;
    }
    let starts = |list: &[&str]| list.iter().any(|&s| n.starts_with(s));
    if starts(&["player.", "vwplayer.", "h_player.", "gib"]) {
        0
    } else if starts(&[
        "v_", "g_", "w_", "missile.", "grenade.", "spike.", "s_spike.", "bolt",
    ]) {
        art.weapons
    } else {
        art.items
    }
}
pub fn find_md3(vfs: &Vfs, stem: &str, which: i32) -> Option<(Vec<u8>, &'static str)> {
    art_folders(which)
        .iter()
        .find_map(|&f| vfs.read(&format!("{f}{stem}.md3"), true, 0).map(|b| (b, f)))
}
pub fn has_new_box(vfs: &Vfs, name: &str, art: &NewArt) -> bool {
    let fresh = new_art(name, art);
    fresh != 0
        && name.starts_with("maps/b_")
        && name.len() > 11
        && name
            .strip_suffix(".bsp")
            .is_some_and(|stem| find_md3(vfs, stem, fresh).is_some())
}
pub type SkinLists = BTreeMap<String, Vec<WeaponSkin>>;
pub fn art_of(art: &NewArt, which: i32, skins: &SkinLists) -> NewArt {
    let n = match which {
        ART_DEFAULT => return art.clone(),
        ART_QUAKE => 0,
        ART_REMASTER => 1,
        ART_NQUAKE => 3,
        ART_CAMQUAKE => 4,
        ART_FAITHFUL => 5,
        _ => 2,
    };
    let mut a = NewArt {
        world: n,
        weapons: n,
        items: n,
        players: n,
        ..Default::default()
    };
    if which >= ART_SKIN {
        for (weapon, all) in skins {
            if let Some(s) = all.get((which - ART_SKIN) as usize) {
                if weapon == "player" {
                    a.body = s.id.clone()
                } else {
                    a.skins.insert(weapon.clone(), s.id.clone());
                }
            }
        }
    }
    a
}
#[derive(Default, Debug)]
pub struct Loaded {
    pub mdl: Option<MdlModel>,
    pub skins: Vec<Option<Picture>>,
}

pub struct Art<'a> {
    pub vfs: &'a Vfs,
    pub palette: &'a [u8; 768],
    pub settings: &'a NewArt,
    pub skins: &'a SkinLists,
    pub cache: Option<&'a TextureCache>,
}
impl Art<'_> {
    fn pictures(&self) -> Pictures<'_> {
        Pictures {
            vfs: self.vfs,
            limit: self.settings.max_size,
            cache: self.cache.filter(|_| self.settings.cached),
        }
    }

    pub fn read_model(&self, key: &str) -> Loaded {
        let mut l = self.read_art(key);
        let Some(md) = &mut l.mdl else { return l };
        if key.contains("/v_") && key.contains('|') {
            drop_flash(md);
        }
        if self.settings.lumas || is_body(key.split_once('|').map_or(key, |p| p.0)) {
            return l;
        }
        for (k, own) in std::iter::once(&md.skin).chain(&md.more_skins).enumerate() {
            if l.skins.get(k).is_some_and(Option::is_some)
                || own.len() as u64 != u64::from(md.skin_width) * u64::from(md.skin_height)
                || !own.iter().any(|c| (224..255).contains(c))
            {
                continue;
            }
            l.skins.resize(l.skins.len().max(k + 1), None);
            let mut p = indexed(md, own, self.palette);
            for c in p.rgba.as_chunks_mut::<4>().0 {
                c[3] = 0
            }
            l.skins[k] = Some(p);
        }
        l
    }

    pub fn read_art(&self, key: &str) -> Loaded {
        if key.starts_with(OWN_BOLT) {
            return Loaded {
                mdl: Some(own_bolt()),
                skins: vec![Some(Picture {
                    w: 2,
                    h: 1,
                    rgba: vec![176, 218, 255, 255, 88, 168, 255, 255],
                    packed: None,
                })],
            };
        }
        let selected;
        let (name, art) = if let Some((name, suffix)) = key.split_once('|') {
            let which = super::number::integer_prefix(suffix.trim_ascii_start())
                .parse()
                .unwrap_or_default();
            selected = art_of(self.settings, which, self.skins);
            (name, &selected)
        } else {
            (key, self.settings)
        };
        let vfs = self.vfs;
        let pics = self.pictures();
        let mdl = |path: &str, packs| vfs.read(path, packs, 0).and_then(|b| load_mdl(&b));
        let layers = |base: &str, glow: bool| {
            ["", "_shirt", "_pants"]
                .map(|layer| {
                    pics.load(&[format!("{base}{layer}")], glow && layer.is_empty(), false)
                })
                .to_vec()
        };
        if !art.body.is_empty() && is_body(name) {
            let own = format!("progs/players/{}", art.body);
            if let Some((m, _)) = vfs
                .read(&format!("{own}.md3"), true, 0)
                .and_then(|b| load_md3(&b))
                && m.frame_first_pose.len() >= 143
            {
                let skins = layers(&format!("{own}_0"), false);
                if skins[0].is_some() {
                    return Loaded {
                        mdl: Some(m),
                        skins,
                    };
                }
            }
            if let Some(m) = mdl(&format!("{own}.mdl"), true)
                && m.frame_first_pose.len() >= 143
            {
                return Loaded {
                    mdl: Some(m),
                    skins: vec![],
                };
            }
        }
        let fresh = new_art(name, art);
        let mut l = Loaded {
            mdl: mdl(name, false),
            skins: vec![],
        };
        if fresh == 0 {
            return l;
        }
        let stem = name.get(..name.len().saturating_sub(4)).unwrap_or(name);
        let folders = art_folders(fresh);
        let mut file = String::new();
        let mut folder = "";
        if fresh >= 3 {
            for f in folders {
                let mut imported = mdl(&format!("{f}{name}"), true);
                if let Some((md, texture)) = vfs
                    .read(&format!("{f}{stem}.md3"), true, 0)
                    .and_then(|b| load_md3(&b))
                {
                    imported = Some(md);
                    file = texture;
                }
                if let Some(mut m) = imported {
                    if let Some(old) = &l.mdl {
                        m.flags = old.flags
                    }
                    l.mdl = Some(m);
                    break;
                }
            }
        } else {
            let weapon = weapon_of(name);
            if let Some(id) = art.skins.get(weapon)
                && !art.models.contains_key(basename(stem))
            {
                let own = format!("arsenal/{weapon}/{id}/{}", basename(stem));
                let mut replacement = if let Some(b) = vfs.read(&format!("{own}.md3"), false, 0) {
                    load_md3(&b).map(|p| p.0)
                } else {
                    mdl(&format!("{own}.mdl"), false)
                };
                let picture = pics.load(&[format!("{own}_0")], art.lumas, true);
                let fits = match (&l.mdl, &mut replacement) {
                    (Some(old), Some(m)) => fit_model(old, m),
                    _ => true,
                };
                if fits {
                    if replacement.is_none() && picture.is_some() {
                        replacement = find_md3(vfs, stem, fresh)
                            .and_then(|(b, _)| load_md3(&b))
                            .map(|p| p.0);
                    }
                    if let Some(mut m) = replacement {
                        if let Some(old) = &l.mdl {
                            m.flags = old.flags
                        }
                        return Loaded {
                            mdl: Some(m),
                            skins: vec![picture],
                        };
                    }
                }
            }
            if let Some((bytes, f)) = find_md3(vfs, stem, fresh)
                && let Some((mut m, texture)) = load_md3(&bytes)
            {
                folder = f;
                file = texture;
                if !is_body(name)
                    || l.mdl
                        .as_ref()
                        .is_some_and(|old| old.frame_num_poses.len() == m.frame_num_poses.len())
                {
                    if let Some(old) = &l.mdl {
                        if m.flags == 0 {
                            m.flags = old.flags
                        }
                        m.more_skins.resize(old.more_skins.len(), vec![]);
                    }
                    l.mdl = Some(m);
                }
            }
            if is_body(name) {
                if l.mdl.is_some() && !file.is_empty() {
                    l.skins = layers(&format!("{folder}textures/models/player_0"), true);
                    if l.skins[0].is_none() {
                        l = Loaded {
                            mdl: mdl(name, true),
                            skins: vec![],
                        }
                    }
                }
                return l;
            }
        }
        let Some(m) = &l.mdl else { return l };
        let asked = file.rsplit_once('.').map_or(file.as_str(), |p| p.0);
        for i in 0..=m.more_skins.len() {
            let mut own = skin_names(name, i as i32);
            if i == 0 && !file.is_empty() {
                if fresh >= 3 {
                    own.insert(0, format!("progs/{}", basename(asked)));
                } else {
                    own.insert(0, stem.into());
                    own.push(format!("textures/models/{}", basename(asked)));
                }
                own.insert(0, asked.into());
            }
            let first = (fresh < 3 && !file.is_empty()).then_some(folder);
            let mut names = vec![];
            for f in first.into_iter().chain(folders.iter().copied()) {
                names.extend(own.iter().map(|n| format!("{f}{n}")));
            }
            let glow = art.lumas && (fresh >= 3 || name != "progs/backpack.mdl");
            l.skins.push(pics.load(&names, glow, !is_body(name)));
        }
        l
    }
}

fn indexed(md: &MdlModel, skin: &[u8], pal: &[u8; 768]) -> Picture {
    let mut rgba = Vec::with_capacity(skin.len() * 4);
    for &c in skin {
        let at = usize::from(c) * 3;
        rgba.extend_from_slice(&pal[at..at + 3]);
        rgba.push(if (224..255).contains(&c) { 255 } else { 0 });
    }
    Picture {
        w: md.skin_width,
        h: md.skin_height,
        rgba,
        packed: None,
    }
}

pub fn dressed(vfs: &Vfs, md: &MdlModel, name: &str) -> Vec<u8> {
    if !name.is_empty()
        && let Some(bytes) = vfs.read(&format!("skins/{name}.pcx"), false, 0)
        && let Some(mut skin) = load_pcx_skin(&bytes, md.skin_width, md.skin_height)
    {
        pad_skin(md, &mut skin);
        return skin;
    }
    md.skin.clone()
}

pub fn dress_body(
    mut p: Picture,
    shirt: Option<&Picture>,
    pants: Option<&Picture>,
    colors: i32,
    palette: &[u8; 768],
) -> Picture {
    for (layer, color) in [(shirt, top_of(colors)), (pants, bottom_of(colors))] {
        let Some(layer) = layer.filter(|l| l.rgba.len() == p.rgba.len()) else {
            continue;
        };
        let shade: [[u8; 3]; 256] = std::array::from_fn(|g| {
            let at = g as f32 / 255. * 15.;
            let a = at as usize;
            let low = color_shade(color, a, palette);
            let high = color_shade(color, (a + 1).min(15), palette);
            std::array::from_fn(|k| {
                (low[k] as f32 + (high[k] as f32 - low[k] as f32) * (at - a as f32)).round() as u8
            })
        });
        for (c, l) in p
            .rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(layer.rgba.as_chunks::<4>().0)
        {
            if l[0] != 0 {
                for k in 0..3 {
                    c[k] = c[k].saturating_add(shade[l[0] as usize][k]);
                }
            }
        }
    }
    p
}

#[derive(Default, Clone, Copy)]
pub struct Body<'a> {
    pub base: Option<&'a Picture>,
    pub shirt: Option<&'a Picture>,
    pub pants: Option<&'a Picture>,
}

impl Art<'_> {
    pub fn skin_picture(&self, name: &str, own_layout: Option<Body<'_>>) -> Option<Picture> {
        let p = self
            .pictures()
            .load(&[format!("skins/{name}")], true, false)?;
        let Some(body) = own_layout else {
            return Some(p);
        };
        let mut sum = [0f64; 3];
        let mut square = 0.;
        let mut n = 0usize;
        let mut hue = [0; 3];
        for c in p.rgba.as_chunks::<4>().0 {
            let top = c[0].max(c[1]).max(c[2]);
            let low = c[0].min(c[1]).min(c[2]);
            if top < 48 {
                continue;
            }
            n += 1;
            for k in 0..3 {
                sum[k] += f64::from(c[k]);
            }
            square += f64::from(top) * f64::from(top);
            if top - low > top / 3 {
                hue[if c[0] == top {
                    0
                } else if c[1] == top {
                    1
                } else {
                    2
                }] += 1;
            }
        }
        if n == 0 {
            return None;
        }
        let sum = sum.map(|v| v / n as f64);
        let most = sum.into_iter().fold(0., f64::max);
        if n > p.rgba.len() / 4 * 9 / 10 && square / n as f64 - most * most < 400. {
            return Some(p);
        }
        if !hue.iter().any(|&h| h > n * 8 / 10) {
            return None;
        }
        let mut p = body.base?.clone();
        let len = p.rgba.len();
        for (i, c) in p.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut grey = c[0].max(c[1]).max(c[2]);
            for l in [body.shirt, body.pants].into_iter().flatten() {
                if l.rgba.len() == len {
                    grey = grey.max(l.rgba[i * 4]);
                }
            }
            let shade = (0.45 + 0.75 * f64::from(grey) / 255.) * 255. / most;
            for k in 0..3 {
                c[k] = (sum[k] * shade.min(255. / most)).min(255.) as u8
            }
            c[3] = 0;
        }
        Some(p)
    }
    pub fn tinted_skin(
        &self,
        md: &MdlModel,
        skin: &str,
        colors: i32,
        tint: u32,
        mode: i32,
        own_layout: Option<Body<'_>>,
    ) -> Option<Picture> {
        let mut p = if mode == 0 {
            Picture {
                w: 1,
                h: 1,
                rgba: vec![0; 4],
                packed: None,
            }
        } else if let Some(body) = own_layout {
            body.base?.clone()
        } else if !skin.is_empty()
            && let Some(p) = self.skin_picture(skin, None)
        {
            p
        } else {
            let plain = dressed(self.vfs, md, skin);
            if plain.len() as u64 != u64::from(md.skin_width) * u64::from(md.skin_height) {
                return None;
            }
            indexed(md, &plain, &player_palette(self.palette, colors))
        };
        for px in p.rgba.as_chunks_mut::<4>().0 {
            for (k, v) in px[..3].iter_mut().enumerate() {
                let c = tint >> (16 - 8 * k) & 255;
                let was = u32::from(*v);
                *v = match mode {
                    0 => c,
                    2 => c * (255 - was) / 255,
                    4 => (was + c).min(255),
                    _ => c * was / 255,
                } as u8;
            }
        }
        Some(p)
    }
}

fn vertex(pos: [f32; 3], st: [f32; 2]) -> MdlVertex {
    MdlVertex {
        pos,
        st,
        ..Default::default()
    }
}
pub fn own_bolt() -> MdlModel {
    let mut m = MdlModel {
        skin_width: 2,
        skin_height: 1,
        skin: vec![0, 0],
        frame_first_pose: vec![0],
        frame_num_poses: vec![1],
        frame_times: vec![vec![]],
        ..Default::default()
    };
    let mut tube = |path: &[[f32; 3]], thick: f32, u: f32| {
        for pair in path.windows(2) {
            for k in 0..5 {
                for (i, j) in [(0, k), (0, k + 1), (1, k), (1, k), (0, k + 1), (1, k + 1)] {
                    let [x, y, z] = pair[i];
                    let a = (j % 5) as f32 * std::f32::consts::TAU / 5.;
                    let r = thick
                        * if x <= 0. || x >= 30. || thick > 0.3 {
                            1.
                        } else {
                            0.8
                        };
                    m.poses
                        .push(vertex([x, y + r * a.cos(), z + r * a.sin()], [u, x / 30.]));
                }
            }
        }
    };
    tube(
        &[
            [0., 0., 0.],
            [3., 0.9, -0.5],
            [7., -0.8, 0.6],
            [11., 0.5, 1.2],
            [15., 1.1, -0.7],
            [19., -0.9, -0.9],
            [23., -0.4, 1.],
            [27., 0.8, 0.3],
            [30., 0., 0.],
        ],
        0.5,
        0.5,
    );
    tube(
        &[
            [0., 0., 0.],
            [4., -1.6, 1.8],
            [9., -2.7, 0.4],
            [13., -1.2, 2.3],
            [18., -2.4, 1.],
            [24., -0.9, 2.],
            [30., 0., 0.],
        ],
        0.18,
        1.5,
    );
    tube(
        &[
            [0., 0., 0.],
            [5., 2., -1.2],
            [10., 1.1, -2.6],
            [16., 2.7, -1.4],
            [21., 1.3, -2.2],
            [26., 1.8, -0.6],
            [30., 0., 0.],
        ],
        0.18,
        1.5,
    );
    m.verts_per_pose = m.poses.len() as u32;
    m
}

fn bounds(vfs: &Vfs, model: &str) -> Option<[f32; 6]> {
    let b = vfs.read(model, false, 0)?;
    let header = b.get(..124)?;
    let at = u32::from_le_bytes(header[116..120].try_into().ok()?) as usize;
    let values = b.get(at..)?.get(..24)?.as_chunks::<4>().0;
    Some(std::array::from_fn(|i| f32::from_le_bytes(values[i])))
}

pub struct Simple {
    pub model: MdlModel,
    pub picture: Picture,
    pub center: [f32; 2],
}
const QUAD: [usize; 6] = [0, 1, 2, 0, 2, 3];
impl Art<'_> {
    pub fn simple(&self, model: &str, skin: i32, s: f32, ours: i32) -> Option<Simple> {
        let mode = if ours == 3 || new_art(model, self.settings) != 0 {
            ours
        } else {
            0
        };
        let picture = load_simple(self.vfs, model, skin, mode)?;
        let (w, h) = (picture.w as f32 - 0.5, picture.h as f32 - 0.5);
        let c = [
            vertex([0., s, 2. * s], [0.5, 0.5]),
            vertex([0., -s, 2. * s], [w, 0.5]),
            vertex([0., -s, 0.], [w, h]),
            vertex([0., s, 0.], [0.5, h]),
        ];
        let mut center = [0.; 2];
        if model.starts_with("maps/")
            && let Some(b) = bounds(self.vfs, model)
        {
            for k in 0..2 {
                let sum = b[k] + b[k + 3];
                if sum.is_finite() {
                    center[k] = sum / 2.;
                }
            }
        }
        let model = MdlModel {
            flags: MDL_SPRITE_FLAG,
            skin_width: picture.w,
            skin_height: picture.h,
            poses: QUAD.map(|i| c[i]).into(),
            verts_per_pose: 6,
            ..Default::default()
        };
        Some(Simple {
            model,
            picture,
            center,
        })
    }
}

pub struct Crate {
    pub bounds: [f32; 6],
    pub hull: MdlModel,
}
pub fn crate_box(vfs: &Vfs, model: &str) -> Crate {
    let mut b = [0., 0., 0., 32., 32., 32.];
    if let Some(real) = bounds(vfs, model)
        && (0..3).all(|k| {
            let d = real[k + 3] - real[k];
            real[k].is_finite() && d > 4. && d < 256.
        })
    {
        for k in 0..3 {
            b[k] = real[k] - 1.;
            b[k + 3] = real[k + 3] + 1.;
        }
    }
    let mut hull = MdlModel {
        skin_width: 1,
        skin_height: 1,
        skin: vec![0],
        verts_per_pose: 36,
        ..Default::default()
    };
    for axis in 0..3 {
        for high in [false, true] {
            let c = [(false, false), (true, false), (true, true), (false, true)].map(|(a, d)| {
                let mut p = [0.; 3];
                for (k, hi) in [(axis, high), ((axis + 1) % 3, a), ((axis + 2) % 3, d)] {
                    p[k] = if hi { b[k + 3] - 0.1 } else { b[k] + 0.1 };
                }
                vertex(p, [0.5; 2])
            });
            for i in [0, 2, 1, 0, 3, 2] {
                hull.poses.push(c[if high { i } else { (4 - i) % 4 }])
            }
        }
    }
    weld(&mut hull);
    Crate { bounds: b, hull }
}

pub fn mark_wet(w: &mut BspWorld, hulls: &Collision, stop: &AtomicBool) {
    parallel(w.faces.chunks_mut(256), stop, |faces| {
        for f in faces {
            if f.tex_flags & 1 != 0 || f.lm_w == 0 {
                continue;
            }
            let (mut wet, mut dry) = (0usize, 0usize);
            let Some(indices) = w
                .indices
                .get(f.first_index as usize..)
                .and_then(|v| v.get(..f.index_count as usize))
            else {
                continue;
            };
            for tri in indices.as_chunks::<3>().0 {
                let [Some(a), Some(b), Some(c)] =
                    tri.map(|i| w.vertices.get(i as usize).map(|v| v.pos))
                else {
                    continue;
                };
                let mut normal = [0.; 3];
                let mut mid = [0.; 3];
                let mut len = 0.;
                for k in 0..3 {
                    let i = (k + 1) % 3;
                    let j = (k + 2) % 3;
                    normal[k] = (b[i] - a[i]) * (c[j] - a[j]) - (b[j] - a[j]) * (c[i] - a[i]);
                    mid[k] = (a[k] + b[k] + c[k]) / 3.;
                    len += normal[k] * normal[k];
                }
                if len <= 0. || len.is_nan() {
                    continue;
                }
                for corner in [Some(a), Some(b), Some(c), None] {
                    for side in [2., -2.] {
                        let p = std::array::from_fn(|k| {
                            mid[k]
                                + corner.map_or(0., |v| (v[k] - mid[k]) * 0.8)
                                + normal[k] / len.sqrt() * side
                        });
                        match hulls.point_contents(&p) {
                            CONTENTS_WATER | CONTENTS_SLIME => wet += 1,
                            CONTENTS_SOLID => {}
                            _ => dry += 1,
                        }
                    }
                }
            }
            f.wet = wet > 0 && wet >= dry;
        }
    });
}

pub struct Prepared {
    pub world: BspWorld,
    pub item_brushes: BTreeMap<String, u32>,
    pub atlas: LightmapAtlas,
    pub sky: Vec<SkyTriangle>,
    pub lamps: Vec<Lamp>,
}
impl Art<'_> {
    /// The callback runs concurrently, including for unchanged textures. None means cancelled.
    pub fn prepare(
        &self,
        map: &str,
        precache: &[String],
        stop: &AtomicBool,
        then: impl Fn(usize, &WorldTexture) + Sync,
    ) -> Result<Option<Prepared>, String> {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let vfs = self.vfs;
        let art = self.settings;
        let bsp = vfs
            .read(map, false, 0)
            .ok_or_else(|| format!("cannot read {map}"))?;
        let mut world = load_bsp_world(&bsp).ok_or_else(|| {
            format!("{map} is not a loadable BSP (truncated, corrupt or Half-Life format)")
        })?;
        if !art.color_light {
            world.colors.clear();
        } else if let Some(stem) = map.get(..map.len().saturating_sub(4))
            && let Some(lit) = vfs.read(&format!("{stem}.lit"), false, 0)
        {
            read_lit(&mut world, &lit);
        }
        if let Ok(hulls) = Collision::load(&bsp) {
            mark_wet(&mut world, &hulls, stop);
        }
        drop(bsp);
        let sky = sky_triangles(&world);
        fill_blank_textures(vfs, map, &mut world.textures);
        let gallery = map == "maps/museum.bsp";
        let mut item_brushes = BTreeMap::new();
        for name in precache {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            if name == map
                || name.len() < 5
                || !name.ends_with(".bsp")
                || item_brushes.contains_key(name)
                || (!gallery && has_new_box(vfs, name, art))
            {
                continue;
            }
            let Some(item) = vfs
                .read(name, false, 0)
                .and_then(|b| load_bsp_world(&b))
                .filter(|w| !w.faces.is_empty())
            else {
                continue;
            };
            item_brushes.insert(name.clone(), append_bsp_model(&mut world, &item));
            if gallery {
                for look in [ART_NQUAKE, ART_CAMQUAKE, ART_FAITHFUL] {
                    let start = world.textures.len();
                    item_brushes.insert(
                        format!("{name}|{look}"),
                        append_bsp_model(&mut world, &item),
                    );
                    for t in &mut world.textures[start..] {
                        t.look = look - ART_QUAKE;
                    }
                }
            }
        }
        let settings = Replacements {
            world: art.world,
            items: i32::from(art.items != 0 && !gallery),
            pack: &art.texture_pack,
            glow: art.lumas,
        };
        replace_textures(
            self.pictures(),
            map,
            &mut world.textures,
            settings,
            stop,
            then,
        );
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let lamps = lamps(&world, self.palette);
        let atlas = build_lightmap_atlas(&mut world, &[1.; 64]);
        if atlas.size == 0 {
            return Err(format!("{map}: lightmaps do not fit a 4096 atlas"));
        }
        for m in &world.models {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            world.creases.push(world_creases(&world, m));
        }
        Ok(Some(Prepared {
            world,
            item_brushes,
            atlas,
            sky,
            lamps,
        }))
    }
}
