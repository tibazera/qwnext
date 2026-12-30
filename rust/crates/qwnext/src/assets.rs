//! The map with all that stands in it: read from the files, handed to the renderer, and looked up for each frame.

use std::collections::HashMap;

use qwcore::client::camera::axes;
use qwcore::client::look::{Look, Rgb, dress};
use qwcore::client::particles::Particles;
use qwcore::client::scene::{Entity, Scene, Who, held_models};
use qwcore::fs::Vfs;
use qwcore::proto::text::readable;
use qwcore::world::bsp::World;
use qwcore::world::collision::Collision;
use qwcore::world::extras::{Extras, mark_wet};
use qwcore::world::image::{self, Picture};
use qwcore::world::lightmap::{Atlas, FloorLight, Styles, style_scale};
use qwcore::world::made;
use qwcore::world::mdl::{self, Model};
use qwcore::world::texture::{Palette, read_palette, rgba};
use qwrender::{Draw, ModelId, Renderer, Skin, SkinId, What};

type Name = Vec<u8>;

/// The colours and names of players come from the server: no more skins than this for each map.
const MAX_SKINS: usize = 256;
/// Seconds from one pose to the next: Quake animates ten times a second.
const POSE: f64 = 0.1;

/// What can be made without the GPU, so also in another thread.
pub struct Loaded {
    vfs: Vfs,
    palette: Palette,
    world: World,
    atlas: Atlas,
    floor: FloorLight,
    hulls: Collision,
    /// Boxes of ammo and health, by the model of the map that each became.
    items: HashMap<Name, usize>,
    models: HashMap<Name, Vec<Model>>,
    vwep: Vec<Name>,
    /// Those of players that the look names. `None`: no such picture.
    pictures: HashMap<String, Option<Picture>>,
}

struct Known {
    ids: Vec<ModelId>,
    models: Vec<Model>,
}

/// The poses between which an entity is.
struct Moving {
    model: ModelId,
    from: u32,
    to: u32,
    since: f64,
}

/// What a body or a thing that flies has on.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Worn {
    /// `skins/NAME`, a picture that keeps its colours.
    Picture(String),
    /// The skin of a model or `skins/NAME.pcx`, in the colours of shirt and trousers.
    Dressed(Name, String, [u8; 2]),
    /// One colour, alone or over one of those.
    Plain(Rgb),
    Tinted(Rgb, u8, Name, String, [u8; 2]),
}

/// A picture in place of an item, by the size that it was made for; and where the middle of the item is.
struct Sign {
    size: f32,
    ours: u8,
    model: Option<ModelId>,
    middle: [f32; 2],
}

pub struct Stage {
    vfs: Vfs,
    palette: Palette,
    world: World,
    atlas: Atlas,
    floor: FloorLight,
    pub hulls: Collision,
    items: HashMap<Name, usize>,
    /// The bodies and weapons that are here, for [`qwcore::client::scene::build`].
    pub vwep: Vec<Name>,
    /// `None`: missing or damaged, said once.
    models: HashMap<Name, Option<Known>>,
    /// `None`: no such picture.
    skins: HashMap<Worn, Option<SkinId>>,
    /// By model and number of its skin.
    signs: HashMap<(Name, i32), Sign>,
    /// `r_fullbright`: the light of the map is not shown.
    fullbright: bool,
    moving: HashMap<Who, Moving>,
    styles: Styles,
}

pub fn palette(vfs: &Vfs) -> Result<Palette, String> {
    let file = vfs.read("gfx/palette.lmp");
    let palette = file.and_then(|f| read_palette(&f));
    palette.ok_or_else(|| "id1/pak0.pak of Quake is not in the folder of the game".to_owned())
}

/// A model, or a sprite as one model per frame.
fn read_model(vfs: &Vfs, name: &[u8]) -> Result<Vec<Model>, String> {
    let file = vfs.read(name).ok_or("missing")?;
    let read = if name.ends_with(b".spr") {
        mdl::load_sprite(&file)
    } else {
        Model::load(&file).map(|m| vec![m])
    };
    read.map_err(|e| e.to_string())
}

/// The picture of a name without its ending, those of the player's packs first.
fn read_picture(vfs: &Vfs, stem: &str) -> Option<Picture> {
    let read = |end: &str| image::load(&vfs.read_pack_first(format!("{stem}{end}"))?);
    [".tga", ".png"].into_iter().find_map(read)
}

/// A player's: worn as it is, and nothing of it shines.
fn read_skin(vfs: &Vfs, name: &str) -> Option<Picture> {
    let mut picture = read_picture(vfs, &format!("skins/{name}"))?;
    let texels = picture.rgba.as_chunks_mut::<4>().0;
    texels.iter_mut().for_each(|t| t[3] = 0);
    Some(picture)
}

/// `R_DrawTrySimpleItem` of ezQuake: which picture stands for an item.
fn read_sign(vfs: &Vfs, model: &[u8], skin: i32, ours: u8) -> Option<Picture> {
    let model = std::str::from_utf8(model).ok()?;
    let (stem, _) = model.rsplit('/').next()?.rsplit_once('.')?;
    if stem.is_empty() || stem == "player" || stem == "eyes" {
        return None;
    }
    let folder = if stem.starts_with("b_") {
        "bmodels"
    } else {
        "models"
    };
    let end = format!("{stem}_{}", skin.max(0));
    let mut places = [
        format!("textures/{folder}/simple_{end}"),
        format!("textures/simple_{end}"),
        format!("textures/qwnext/sign_{end}"),
        format!("textures/qwnext/simple_{end}"),
    ];
    if ours == 2 {
        places.swap(2, 3);
    }
    places.iter().find_map(|place| read_picture(vfs, place))
}

/// The middle of a model of a map from above, of the first box in it.
fn middle(vfs: &Vfs, name: &[u8]) -> Option<[f32; 2]> {
    let file = vfs.read(name)?;
    let number = |at: usize| Some(*file.get(at..)?.first_chunk::<4>()?);
    let at = u32::from_le_bytes(number(4 + 14 * 8)?) as usize;
    let edge = |k: usize| Some(f32::from_le_bytes(number(at.checked_add(k * 4)?)?));
    let middle = [(edge(0)? + edge(3)?) / 2.0, (edge(1)? + edge(4)?) / 2.0];
    middle.iter().all(|v| v.is_finite()).then_some(middle)
}

/// `Skin_ApplyRGBColor` of ezQuake: a colour over a skin.
fn tint(texels: &mut [u8], color: Rgb, mode: u8) {
    for texel in texels.as_chunks_mut::<4>().0 {
        for (v, c) in texel.iter_mut().zip(color) {
            let (was, c) = (u16::from(*v), u16::from(c));
            *v = match mode {
                2 => c * (255 - was) / 255,
                4 => (was + c).min(255),
                _ => c * was / 255,
            } as u8;
        }
    }
}

fn skip(name: &[u8], why: &str) {
    eprintln!("without {}: {why}", readable(name));
}

/// `map` is `maps/NAME.bsp`, `names` all that the server may show, and `vwep` what its players may hold.
pub fn load(
    vfs: Vfs,
    map: &[u8],
    names: &[Name],
    vwep: &[Name],
    look: &Look,
) -> Result<Loaded, String> {
    let vwep = held_models(vwep, |name| vfs.read(name).is_some());
    let palette = palette(&vfs)?;
    let what = readable(map);
    let file = vfs.read(map).ok_or(format!("{what} is not here"))?;
    let bad = |e| format!("{what}: {e}");
    let hulls = Collision::load(&file).map_err(bad)?;
    let mut world = World::load(&file).map_err(bad)?;
    if look.lit_files {
        let lit = map.strip_suffix(b".bsp").map(|m| [m, b".lit"].concat());
        if let Some(lit) = lit.and_then(|l| vfs.read(l)) {
            world.read_lit(&lit);
        }
    } else {
        world.colors.clear();
    }
    let mut items = HashMap::new();
    let mut models = HashMap::new();
    for name in names.iter().chain(&vwep) {
        if name.ends_with(b".bsp") {
            if name == map || items.contains_key(name) {
                continue;
            }
            let item = vfs.read(name).ok_or("missing".to_owned());
            match item.and_then(|f| World::load(&f).map_err(|e| e.to_string())) {
                Ok(item) => _ = items.insert(name.clone(), world.append(&item)),
                Err(why) => skip(name, &why),
            }
        } else if !name.is_empty() && name[0] != b'*' && name != b"-" {
            match read_model(&vfs, name) {
                Ok(m) => _ = models.insert(name.clone(), m),
                Err(why) => skip(name, &why),
            }
        }
    }
    let atlas = Atlas::build(&mut world, &[1.0; 64]);
    let atlas = atlas.ok_or(format!("{what}: too much light for one picture"))?;
    let floor = FloorLight::new(&world);
    world.extras = Extras::of(&world, &palette);
    mark_wet(&mut world, &hulls);
    let names = look.skin_names();
    let pictures = names.map(|n| (n.clone(), read_skin(&vfs, n))).collect();
    Ok(Loaded {
        pictures,
        floor,
        vfs,
        palette,
        world,
        atlas,
        hulls,
        items,
        models,
        vwep,
    })
}

impl Stage {
    /// Gives it all to the renderer, in place of the last map.
    pub fn new(l: Loaded, r: &mut Renderer) -> Result<Stage, qwrender::Error> {
        r.load_world(&l.world, &l.atlas, &l.palette)?;
        let mut stage = Stage {
            vfs: l.vfs,
            palette: l.palette,
            world: l.world,
            atlas: l.atlas,
            floor: l.floor,
            hulls: l.hulls,
            items: l.items,
            vwep: l.vwep,
            models: HashMap::new(),
            skins: HashMap::new(),
            signs: HashMap::new(),
            fullbright: false,
            moving: HashMap::new(),
            styles: [1.0; 64],
        };
        for (name, models) in l.models {
            stage.add_model(name, models, r)?;
        }
        for (name, picture) in l.pictures {
            let made = picture.map(|p| r.add_skin(p.size, p.rgba)).transpose()?;
            stage.skins.insert(Worn::Picture(name), made);
        }
        Ok(stage)
    }

    /// The lamps and the sky of the map, and the six pictures that it asks for.
    pub fn extras(&self) -> (&Extras, &[u8]) {
        (&self.world.extras, &self.world.sky)
    }

    /// Where the camera is when there is nobody to look through: the eyes at the first place to appear.
    pub fn spawn(&self) -> ([f32; 3], [f32; 3]) {
        let Some(s) = &self.world.spawn else {
            return Default::default();
        };
        let [x, y, z] = s.origin;
        ([x, y, z + qwcore::client::scene::EYES], [0.0, s.yaw, 0.0])
    }

    fn add_model(
        &mut self,
        name: Name,
        models: Vec<Model>,
        r: &mut Renderer,
    ) -> Result<(), qwrender::Error> {
        let sprite = name.ends_with(b".spr");
        let ids = models
            .iter()
            .map(|m| r.load_model(m, &self.palette, sprite))
            .collect::<Result<_, _>>()?;
        self.models.insert(name, Some(Known { ids, models }));
        Ok(())
    }

    /// One that the server did not name is read when it is first seen.
    fn know(&mut self, name: &[u8], r: &mut Renderer) -> Result<(), qwrender::Error> {
        if self.models.contains_key(name) {
            return Ok(());
        }
        if name == made::BOLT {
            let (model, size, skin) = made::bolt();
            let id = r.load_dressed(&model, size, vec![skin], false)?;
            let (ids, models) = (vec![id], vec![model]);
            self.models
                .insert(name.to_vec(), Some(Known { ids, models }));
            return Ok(());
        }
        let read = if name == made::TORCH {
            read_model(&self.vfs, b"progs/flame.mdl").map(|mut all| {
                all.iter_mut().for_each(made::without_fire);
                all
            })
        } else {
            read_model(&self.vfs, name)
        };
        match read {
            Ok(models) => self.add_model(name.to_vec(), models, r)?,
            Err(why) => {
                skip(name, &why);
                self.models.insert(name.to_vec(), None);
            }
        }
        Ok(())
    }

    /// Lamps that flicker, and those that a button turned off.
    pub fn light(&mut self, patterns: &[Vec<u8>; 64], time: f64, look: &Look, r: &mut Renderer) {
        let mut now = [1.0; 64];
        for (scale, pattern) in now.iter_mut().zip(patterns) {
            *scale = style_scale(pattern, time);
        }
        let mut rows = 0..0;
        if now != self.styles {
            rows = self.atlas.update(&self.world, &now, &self.styles);
            self.styles = now;
        }
        if look.fullbright != self.fullbright {
            self.fullbright = look.fullbright;
            let mut shown = self.atlas.clone();
            if self.fullbright {
                shown.pixels.fill(128);
            }
            r.update_light(&shown, 0..shown.size);
        } else if !self.fullbright {
            r.update_light(&self.atlas, rows);
        }
    }

    /// The skin of a model or of a file, cut to it, in the colours of a player.
    fn dressed(&self, model: &[u8], name: &str, colors: [u8; 2]) -> Option<Picture> {
        let known = self.models.get(model).and_then(Option::as_ref);
        let model = known.and_then(|k| k.models.first())?;
        let file = (!name.is_empty()).then(|| self.vfs.read(format!("skins/{name}.pcx")));
        let own = file.flatten();
        let own = own.and_then(|f| mdl::load_pcx(&f, model.width, model.height));
        let pixels = match own {
            Some(mut pixels) => {
                model.pad_skin(&mut pixels);
                pixels
            }
            None => model.skins.first()?.clone(),
        };
        Some(Picture {
            size: [model.width, model.height],
            rgba: rgba(&pixels, &dress(&self.palette, colors)),
        })
    }

    fn make(&self, worn: &Worn) -> Option<Picture> {
        match worn {
            Worn::Picture(name) => read_skin(&self.vfs, name),
            Worn::Dressed(model, name, colors) => self.dressed(model, name, *colors),
            Worn::Plain([r, g, b]) => Some(Picture {
                size: [1; 2],
                rgba: vec![*r, *g, *b, 0],
            }),
            Worn::Tinted(color, mode, model, name, colors) => {
                let own = (!name.is_empty()).then(|| read_skin(&self.vfs, name));
                let own = own.flatten();
                let mut picture = own.or_else(|| self.dressed(model, name, *colors))?;
                tint(&mut picture.rgba, *color, *mode);
                Some(picture)
            }
        }
    }

    fn wear(&mut self, worn: Worn, r: &mut Renderer) -> Result<Option<SkinId>, qwrender::Error> {
        if let Some(known) = self.skins.get(&worn) {
            return Ok(*known);
        }
        if self.skins.len() >= MAX_SKINS {
            return Ok(None);
        }
        let picture = self
            .make(&worn)
            .filter(|p| p.size.iter().all(|&n| n <= r.longest_side()));
        let made = picture.map(|p| r.add_skin(p.size, p.rgba)).transpose()?;
        self.skins.insert(worn, made);
        Ok(made)
    }

    fn skin(&mut self, e: &Entity, r: &mut Renderer) -> Result<Option<SkinId>, qwrender::Error> {
        let name = || e.skin_name.clone();
        if let Some((color, mode)) = e.tint {
            let worn = match e.colors {
                Some(colors) if mode != 0 => {
                    Worn::Tinted(color, mode, e.model.clone(), name(), colors)
                }
                _ => Worn::Plain(color),
            };
            return self.wear(worn, r);
        }
        let Some(colors) = e.colors else {
            return Ok(None);
        };
        if !e.skin_name.is_empty()
            && let Some(skin) = self.wear(Worn::Picture(name()), r)?
        {
            return Ok(Some(skin));
        }
        self.wear(Worn::Dressed(e.model.clone(), name(), colors), r)
    }

    /// The picture that stands for an item, and where.
    fn sign(
        &mut self,
        e: &Entity,
        look: &Look,
        r: &mut Renderer,
    ) -> Result<Option<(ModelId, [f32; 2])>, qwrender::Error> {
        let (size, ours) = (look.simple_size, look.simple_ours);
        let key = (e.model.clone(), e.skin);
        if let Some(sign) = self.signs.get(&key)
            && (sign.size, sign.ours) == (size, ours)
        {
            return Ok(sign.model.map(|m| (m, sign.middle)));
        }
        let picture = read_sign(&self.vfs, &e.model, e.skin, ours);
        let picture = picture.filter(|p| p.size.iter().all(|&n| n <= r.longest_side()));
        let mut sign = Sign {
            size,
            ours,
            model: None,
            middle: [0.0; 2],
        };
        if let Some(p) = picture {
            let quad = mdl::standing(p.size, size);
            sign.model = Some(r.load_dressed(&quad, p.size, vec![p.rgba], true)?);
            if e.model.starts_with(b"maps/") {
                sign.middle = middle(&self.vfs, &e.model).unwrap_or_default();
            }
        }
        let found = sign.model.map(|m| (m, sign.middle));
        self.signs.insert(key, sign);
        Ok(found)
    }

    /// The entities as the renderer takes them. What flies leaves its trail in `particles`, and a rocket its light.
    pub fn resolve(
        &mut self,
        scene: &mut Scene,
        time: f64,
        look: &Look,
        particles: &mut Particles,
        r: &mut Renderer,
    ) -> Result<Vec<Draw>, qwrender::Error> {
        let turn = (time * 100.0 % 360.0) as f32;
        let mut draws = Vec::with_capacity(scene.entities.len());
        for e in &scene.entities {
            let mut draw = Draw {
                what: What::Brush {
                    model: 0,
                    pressed: e.frame != 0,
                },
                origin: e.origin,
                angles: e.angles,
            };
            if look.simple_items
                && e.who != Who::Hand
                && !e.model.starts_with(b"*")
                && let Some((model, [x, y])) = self.sign(e, look, r)?
            {
                draw.origin[0] += x;
                draw.origin[1] += y;
                draw.what = What::Model {
                    model,
                    skin: Skin::Own(0),
                    poses: [0; 2],
                    lerp: 1.0,
                    light: 1.0,
                    bright: true,
                    in_hand: false,
                    alpha: 1.0,
                    length: 1.0,
                    line: None,
                    xray: None,
                    glow: 1.0,
                };
                draws.push(draw);
                continue;
            }
            let own = e.model.strip_prefix(b"*");
            let own = own.and_then(|n| std::str::from_utf8(n).ok()?.parse().ok());
            if let Some(model) = own.or(self.items.get(&e.model).copied()) {
                let pressed = e.frame != 0;
                draw.what = What::Brush { model, pressed };
                draws.push(draw);
                continue;
            }
            if e.model.ends_with(b".bsp") {
                continue;
            }
            self.know(&e.model, r)?;
            let skin = self.skin(e, r)?;
            let Some(Some(known)) = self.models.get(&e.model) else {
                continue;
            };
            let sprite = e.model.ends_with(b".spr");
            let which = if sprite { e.frame } else { 0 };
            let which = usize::try_from(which).unwrap_or(usize::MAX);
            let (Some(&model), Some(m)) = (known.ids.get(which), known.models.get(which)) else {
                continue;
            };
            // the torches of a map do not flicker as one
            let late = match e.who {
                Who::Static(i) => (i % 17) as f64 * 0.37,
                _ => 0.0,
            };
            let pose = m.pose(e.frame, time + late);
            let (poses, lerp) = if sprite || e.who == Who::Nobody {
                ([pose; 2], 1.0)
            } else {
                self.moving
                    .entry(e.who)
                    .and_modify(|m| m.go(model, pose, time))
                    .or_insert(Moving::at(model, pose, time))
                    .between(time)
            };
            if m.flags & mdl::ROTATE != 0 {
                draw.angles[1] = turn;
            }
            if let Who::Entity(n) = e.who {
                if look.particles != 0 {
                    particles.trail(n, look.trail_of(m.flags), e.origin, time);
                }
                if m.flags & mdl::ROCKET != 0 {
                    scene.lights.extend(look.rocket_shine(e.origin));
                }
            }
            let has = |start: &[u8]| e.model.starts_with(start);
            let mut bright = sprite || e.shines || has(b"progs/bolt") || has(b"progs/flame");
            let mut light = if bright || self.fullbright {
                1.0
            } else {
                self.floor.at(&self.atlas, e.origin).clamp(0.3, 1.0)
            };
            if e.is_body() && e.colors.is_some() {
                light = light.max((8.0 + 120.0 * look.bright_skins) / 128.0);
                bright |= look.bright_skins >= 1.0;
            }
            let in_hand = e.who == Who::Hand;
            let bolt = has(b"progs/bolt");
            if in_hand {
                let [pitch, yaw, roll] = e.angles;
                let [forward, right, up] = axes([-pitch, yaw, roll]);
                let [to_right, down, ahead] = look.hand_offset;
                for k in 0..3 {
                    draw.origin[k] += right[k] * to_right - up[k] * down + forward[k] * ahead;
                }
            }
            draw.what = What::Model {
                model,
                skin: skin.map_or(Skin::Own(e.skin.max(0) as usize), Skin::Other),
                poses,
                lerp,
                light,
                bright,
                in_hand,
                alpha: match in_hand {
                    true => look.hand_alpha,
                    false if bolt => look.finish.bolt_alpha,
                    false => 1.0,
                },
                length: if in_hand { look.hand_length() } else { 1.0 },
                line: e.line,
                xray: e.xray,
                glow: if bolt { look.shaft_glow } else { 1.0 },
            };
            draws.push(draw);
        }
        look.settle(&mut scene.lights);
        Ok(draws)
    }
}

impl Moving {
    fn at(model: ModelId, pose: u32, since: f64) -> Moving {
        Moving {
            model,
            from: pose,
            to: pose,
            since,
        }
    }

    fn go(&mut self, model: ModelId, pose: u32, time: f64) {
        if self.model != model || time < self.since {
            *self = Moving::at(model, pose, time);
        } else if pose != self.to {
            self.from = self.to;
            self.to = pose;
            self.since = time;
        }
    }

    fn between(&self, time: f64) -> ([u32; 2], f32) {
        let part = ((time - self.since) / POSE).min(1.0);
        ([self.from, self.to], part as f32)
    }
}
