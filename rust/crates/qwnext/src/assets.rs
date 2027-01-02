//! The map with all that stands in it: read from the files, handed to the renderer, and looked up for each frame.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use qwcore::client::art::{Art, limit};
use qwcore::client::camera::axes;
use qwcore::client::look::{Look, Rgb, dress};
use qwcore::client::particles::Particles;
use qwcore::client::scene::{Entity, Scene, Who, held_models};
use qwcore::client::wardrobe::{Body, read_picture, shrink_skin};
use qwcore::fs::Vfs;
use qwcore::proto::text::readable;
use qwcore::world::bsp::World;
use qwcore::world::collision::Collision;
use qwcore::world::image::{Levels, Picture};
use qwcore::world::lightmap::{Atlas, FloorLight, Styles, style_scale};
use qwcore::world::mdl::{self, Model};
use qwcore::world::texture::{Palette, read_palette, rgba};
use qwrender::{Draw, ModelId, Renderer, Skin, SkinId, What};

use crate::dress::{Arrival, Dressing, New};

type Name = Vec<u8>;

/// The colours and names of players come from the server: no more skins than this for each map.
const MAX_SKINS: usize = 256;
/// Seconds from one pose to the next: Quake animates ten times a second.
const POSE: f64 = 0.1;
/// No more pictures are taken from the threads while this much waits for the GPU.
const ENOUGH: usize = 8 << 20;

/// What can be made without the GPU, so also in another thread.
pub struct Loaded {
    vfs: Arc<Vfs>,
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
    /// Those that stand for the items.
    signs: HashMap<(Name, i32), Option<Picture>>,
    /// As the player wants it, and what of it is here.
    wanted: Art,
    art: Art,
    dressing: Option<Dressing>,
}

struct Known {
    ids: Vec<ModelId>,
    models: Vec<Arc<Model>>,
    /// Of the new players, who take the colours in their own way.
    body: Option<Arc<Body>>,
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
    /// `skins/NAME`, a picture that keeps its colours. True: on the body of the packs.
    Picture(String, bool),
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

/// What the skins are made of.
struct Tailor {
    vfs: Arc<Vfs>,
    palette: Palette,
    /// Whose skin it is.
    model: Option<Arc<Model>>,
    body: Option<Arc<Body>>,
    mip: u8,
}

pub struct Stage {
    vfs: Arc<Vfs>,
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
    /// Those that a thread makes.
    sewn: Vec<(Worn, Receiver<Option<Levels>>)>,
    /// By model and number of its skin.
    signs: HashMap<(Name, i32), Sign>,
    /// Read with the map, for the first time that each is seen.
    ready_signs: HashMap<(Name, i32), Option<Picture>>,
    pub wanted: Art,
    art: Art,
    dressings: Vec<Dressing>,
    /// Models on their way to the GPU.
    fresh: Vec<(Name, Known)>,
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

/// A player's: worn as it is, and nothing of it shines.
fn read_skin(vfs: &Vfs, name: &str) -> Option<Picture> {
    let mut picture = read_picture(vfs, format!("skins/{name}").as_bytes())?;
    let texels = picture.rgba.as_chunks_mut::<4>().0;
    texels.iter_mut().for_each(|t| t[3] = 0);
    Some(picture)
}

/// `R_DrawTrySimpleItem` of ezQuake: which picture stands for an item. `ours`: 0 those of the player first, 1 our signs, 2 our
/// small models.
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
        format!("textures/qwnext/sign_{end}"),
        format!("textures/qwnext/simple_{end}"),
        format!("textures/{folder}/simple_{end}"),
        format!("textures/simple_{end}"),
    ];
    match ours {
        0 => places.rotate_left(2),
        2 => places.swap(0, 1),
        _ => {}
    }
    let mut places = places.iter();
    places.find_map(|place| read_picture(vfs, place.as_bytes()))
}

/// The pictures of the items that the server named, in a few threads.
fn read_signs(
    vfs: &Vfs,
    art: &Art,
    ours: u8,
    names: &[Name],
) -> HashMap<(Name, i32), Option<Picture>> {
    let mut keys = Vec::new();
    for name in names {
        let armor = name == b"progs/armor.mdl";
        if name.ends_with(b".mdl") || name.starts_with(b"maps/b_") {
            keys.extend((0..if armor { 3 } else { 1 }).map(|skin| (name.clone(), skin)));
        }
    }
    let read = |(name, skin): &(Name, i32)| {
        let picture = read_sign(vfs, name, *skin, art.signs(name, ours));
        ((name.clone(), *skin), picture)
    };
    std::thread::scope(|scope| {
        let parts = keys.chunks(keys.len().div_ceil(4).max(1));
        let parts: Vec<_> = parts
            .map(|part| scope.spawn(move || part.iter().map(read).collect::<Vec<_>>()))
            .collect();
        let done = parts.into_iter().filter_map(|p| p.join().ok());
        done.flatten().collect()
    })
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

/// `map` is `maps/NAME.bsp`, `names` all that the server may show, and `vwep` what its players may hold. The last says how much
/// memory the graphics card has, and the longest side of its pictures.
pub fn load(
    vfs: Vfs,
    map: &[u8],
    names: &[Name],
    vwep: &[Name],
    look: &Look,
    (video_memory, longest): (u64, u32),
) -> Result<Loaded, String> {
    let vfs = Arc::new(vfs);
    let mut art = look.art.here(&vfs);
    art.longest = limit(art.longest, video_memory).min(longest);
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
    let skins = look.skin_names();
    let pictures = skins.map(|n| (n.clone(), read_skin(&vfs, n))).collect();
    let shown = names.iter().chain(&vwep);
    let dressing = Dressing::start(&vfs, &art, &palette, &what, &world.textures, shown);
    let signs = if look.simple_items {
        read_signs(&vfs, &art, look.simple_ours, names)
    } else {
        HashMap::new()
    };
    Ok(Loaded {
        signs,
        wanted: look.art.clone(),
        art,
        dressing,
        pictures,
        floor: FloorLight::new(&world),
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
            sewn: Vec::new(),
            signs: HashMap::new(),
            ready_signs: l.signs,
            wanted: l.wanted,
            art: l.art,
            dressings: l.dressing.into_iter().collect(),
            fresh: Vec::new(),
            fullbright: false,
            moving: HashMap::new(),
            styles: [1.0; 64],
        };
        for (name, models) in l.models {
            stage.add_model(name, models, r)?;
        }
        for (name, picture) in l.pictures {
            let made = picture.map(|p| r.add_skin(p.size, p.rgba)).transpose()?;
            stage.skins.insert(Worn::Picture(name, false), made);
        }
        Ok(stage)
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
        let known = Known {
            ids,
            models: models.into_iter().map(Arc::new).collect(),
            body: None,
        };
        self.models.insert(name, Some(known));
        Ok(())
    }

    /// One that the server did not name is read when it is first seen.
    fn know(&mut self, name: &[u8], r: &mut Renderer) -> Result<(), qwrender::Error> {
        if self.models.contains_key(name) {
            return Ok(());
        }
        match read_model(&self.vfs, name) {
            Ok(models) => {
                self.add_model(name.to_vec(), models, r)?;
                let name = [name.to_vec()];
                let new =
                    Dressing::start(&self.vfs, &self.art, &self.palette, "", &[], name.iter());
                self.dressings.extend(new);
            }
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

    /// Takes what the threads have made, as much as the GPU can have at once.
    pub fn arrive(&mut self, r: &mut Renderer) -> Result<(), qwrender::Error> {
        while r.arriving() < ENOUGH
            && let Some(dressing) = self.dressings.first()
        {
            match dressing.take() {
                Ok(None) => break,
                Err(()) => _ = self.dressings.remove(0),
                Ok(Some(new)) => {
                    let taken = match new {
                        Arrival::Texture(at, picture) => r.bring_texture(at, picture),
                        Arrival::Model(name, new) => self.expect(name, *new, r),
                    };
                    if let Err(e) = taken {
                        // the rest stays as the game has it
                        eprintln!("without the rest of the art: {e}");
                        self.dressings.clear();
                    }
                }
            }
        }
        let mut i = 0;
        while i < self.fresh.len() {
            if !self.fresh[i].1.ids.iter().all(|&id| r.is_here(id)) {
                i += 1;
                continue;
            }
            let (name, known) = self.fresh.remove(i);
            // a box is not of the map any more; and what was made for the old skin is of no use
            self.items.remove(&name);
            self.skins.retain(|worn, _| worn.model() != Some(&name));
            self.sewn.retain(|(worn, _)| worn.model() != Some(&name));
            self.models.insert(name, Some(known));
        }
        let mut i = 0;
        while i < self.sewn.len() {
            match self.sewn[i].1.try_recv() {
                Err(TryRecvError::Empty) => i += 1,
                made => {
                    let (worn, _) = self.sewn.remove(i);
                    if let Ok(Some(picture)) = made {
                        let id = r.bring_skin(picture)?;
                        self.skins.insert(worn, Some(id));
                    }
                }
            }
        }
        Ok(())
    }

    /// All the art that there is for what was seen is drawn.
    pub fn is_dressed(&self, r: &Renderer) -> bool {
        let done = self.dressings.is_empty() && self.fresh.is_empty();
        done && self.sewn.is_empty() && r.arriving() == 0
    }

    fn expect(&mut self, name: Name, new: New, r: &mut Renderer) -> Result<(), qwrender::Error> {
        let id = r.bring_model(&new.model, new.skins)?;
        let known = Known {
            ids: vec![id],
            models: vec![Arc::new(new.model)],
            body: new.body.map(Arc::new),
        };
        self.fresh.push((name, known));
        Ok(())
    }

    /// A skin that was not here came from the server.
    pub fn look_again(&mut self, name: &str) {
        self.skins.retain(|worn, _| match worn {
            Worn::Picture(n, _) | Worn::Dressed(_, n, _) | Worn::Tinted(_, _, _, n, _) => n != name,
            Worn::Plain(_) => true,
        });
        self.sewn.retain(|(worn, _)| self.skins.contains_key(worn));
    }

    /// `name`: the model that wears it.
    fn wear(
        &mut self,
        worn: Worn,
        name: &[u8],
        r: &mut Renderer,
    ) -> Result<Option<SkinId>, qwrender::Error> {
        if let Some(known) = self.skins.get(&worn) {
            return Ok(*known);
        }
        if self.skins.len() >= MAX_SKINS {
            return Ok(None);
        }
        let known = self.models.get(name).and_then(Option::as_ref);
        let tailor = Tailor {
            vfs: self.vfs.clone(),
            palette: self.palette,
            model: known.and_then(|k| k.models.first().cloned()),
            body: known.and_then(|k| k.body.clone()),
            mip: self.art.player_mip,
        };
        let longest = r.longest_side();
        let fits = move |p: &Picture| p.size.iter().all(|&n| n <= longest);
        let small = match &worn {
            Worn::Picture(..) => false,
            Worn::Plain(_) => true,
            Worn::Tinted(..) => false,
            Worn::Dressed(..) => tailor.body.is_none(),
        };
        if small {
            let picture = tailor.make(&worn).filter(fits);
            let made = picture.map(|p| r.add_skin(p.size, p.rgba)).transpose()?;
            self.skins.insert(worn, made);
            return Ok(made);
        }
        // a large one takes 30 ms, and is first asked for when an enemy comes into view
        let (sender, receiver) = channel();
        self.skins.insert(worn.clone(), None);
        self.sewn.push((worn.clone(), receiver));
        std::thread::spawn(move || {
            let made = tailor.make(&worn).filter(fits);
            sender.send(made.map(Levels::from))
        });
        Ok(None)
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
            return self.wear(worn, &e.model, r);
        }
        let Some(colors) = e.colors else {
            return Ok(None);
        };
        let known = self.models.get(&e.model).and_then(Option::as_ref);
        let new = known.is_some_and(|k| k.body.is_some());
        if !e.skin_name.is_empty()
            && let Some(skin) = self.wear(Worn::Picture(name(), new), &e.model, r)?
        {
            return Ok(Some(skin));
        }
        self.wear(Worn::Dressed(e.model.clone(), name(), colors), &e.model, r)
    }

    /// The picture that stands for an item, and where.
    fn sign(
        &mut self,
        e: &Entity,
        look: &Look,
        r: &mut Renderer,
    ) -> Result<Option<(ModelId, [f32; 2])>, qwrender::Error> {
        let (size, ours) = (look.simple_size, self.art.signs(&e.model, look.simple_ours));
        let key = (e.model.clone(), e.skin);
        if let Some(sign) = self.signs.get(&key)
            && (sign.size, sign.ours) == (size, ours)
        {
            return Ok(sign.model.map(|m| (m, sign.middle)));
        }
        let picture = match self.ready_signs.remove(&key) {
            Some(picture) => picture,
            None => read_sign(&self.vfs, &e.model, e.skin, ours),
        };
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
        self.arrive(r)?;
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
                    shell: None,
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
            let known = self.models.contains_key(&e.model);
            if !known && e.model.ends_with(b".bsp") {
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
                alpha: if in_hand { look.hand_alpha } else { 1.0 },
                length: if in_hand { look.hand_length() } else { 1.0 },
                shell: e.shell,
            };
            draws.push(draw);
        }
        look.settle(&mut scene.lights);
        Ok(draws)
    }
}

impl Worn {
    /// The model that it was made for.
    fn model(&self) -> Option<&Name> {
        match self {
            Worn::Dressed(model, ..) | Worn::Tinted(_, _, model, ..) => Some(model),
            Worn::Picture(..) | Worn::Plain(_) => None,
        }
    }
}

impl Tailor {
    /// The skin of a model or of a file, cut to it, in the colours of a player.
    fn dressed(&self, name: &str, colors: [u8; 2]) -> Option<Picture> {
        if let Some(body) = &self.body {
            return Some(body.dress(&self.palette, colors));
        }
        let model = self.model.as_ref()?;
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
        let made = match worn {
            Worn::Picture(name, new) => {
                let own = read_skin(&self.vfs, name)?;
                match &self.body {
                    Some(body) if *new => body.wear(own)?,
                    _ => own,
                }
            }
            Worn::Dressed(_, name, colors) => self.dressed(name, *colors)?,
            Worn::Plain([r, g, b]) => {
                return Some(Picture {
                    size: [1; 2],
                    rgba: vec![*r, *g, *b, 0],
                });
            }
            Worn::Tinted(color, mode, _, name, colors) => {
                let picture = !name.is_empty() && self.body.is_none();
                let own = picture.then(|| read_skin(&self.vfs, name)).flatten();
                let mut picture = own.or_else(|| self.dressed(name, *colors))?;
                tint(&mut picture.rgba, *color, *mode);
                picture
            }
        };
        Some(shrink_skin(made, self.mip))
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
