//! What a scene needs, from the game's folders to the renderer: the map, its light, models on first sight, the clothes of the
//! players. Files are read, unpacked and sent to the card on threads; [`Assets::step`] takes in what is ready.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use qwcore::client::arsenal::weapon_of;
use qwcore::client::art::{
    Art, Body, NewArt, Prepared, SkinLists, crate_box, dress_body, dressed, has_new_box, new_art,
};
use qwcore::client::looks::player_palette;
use qwcore::client::scene::{
    ART_DEFAULT, ART_QUAKE, RD_MAX_EDICTS, Scene, SceneEntity, flame_kind, is_body,
};
use qwcore::client::texcache::TextureCache;
use qwcore::fs::Vfs;
use qwcore::world::Picture;
use qwcore::world::bsp::{BspWorld, Lamp, SkyTriangle};
use qwcore::world::lightmap::{FloorLight, LightmapAtlas, lightstyle_scale, update_lightmap_atlas};
use qwcore::world::mdl::{MdlModel, drop_fullbright, load_spr_frames, mdl_pose, weld};
use qwcore::world::picture::palette_to_rgba;
use qwcore::world::textures::shrink;
use qwgpu::{Gpu, Image, Uploads};

use crate::{
    Entity, Light, Lit, Model, ModelId, Renderer, SkinId, Stands, Thing, World, picture, texture,
};

/// The torch of Quake without its fire, which the particles make.
const STICK: &str = "progs/flame.mdl without fire";

/// What all maps are read from.
pub struct Files {
    pub vfs: Vfs,
    pub palette: [u8; 768],
    /// Of the weapons and the bodies.
    pub skins: SkinLists,
    pub cache: Option<TextureCache>,
}

/// How things of a scene are shown. May change from one frame to the next.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Items that spin also rise and fall; if not, they stand `item_height` higher.
    pub item_bob: bool,
    pub item_height: f32,
    /// Half the side of the pictures in place of items, 0 = models.
    pub simple_items: f32,
    pub simple_stands: Stands,
    /// 0 the player's own pictures, 1 our signs, 2 our little models, 3 those of nQuake.
    pub simple_ours: i32,
    /// 0 players lit by the place, 1 fully lit.
    pub skin_light: f32,
    /// The flames of the map are particles: left out here.
    pub own_fire: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            item_bob: false,
            item_height: 0.0,
            simple_items: 0.0,
            simple_stands: Stands::Facing,
            simple_ours: 1,
            skin_light: 1.0,
            own_fire: false,
        }
    }
}

/// What [`Assets::lights`] makes of a scene's.
#[derive(Clone, Copy, Debug)]
pub struct LightOptions {
    pub colored: bool,
    /// Of a rocket, 0 to 1.
    pub rocket: f32,
    /// `r_rockettrail`: 8 is blue and 10 green.
    pub trail: i32,
    pub scale: f32,
}

impl Default for LightOptions {
    fn default() -> Self {
        Self {
            colored: false,
            rocket: 1.0,
            trail: 1,
            scale: 1.0,
        }
    }
}

/// The pictures of a remade body: as it is, and in grey what takes the color of the shirt and of the trousers.
#[derive(PartialEq)]
struct Clothes {
    base: Picture,
    shirt: Option<Picture>,
    pants: Option<Picture>,
}

impl Clothes {
    fn body(&self) -> Body<'_> {
        Body {
            base: Some(&self.base),
            shirt: self.shirt.as_ref(),
            pants: self.pants.as_ref(),
        }
    }
}

/// A model on the card, before the renderer has it.
struct Ready {
    model: Model,
    /// Its skins from the second on.
    more: Vec<Option<Image>>,
    /// Only the first pose is left.
    mdl: Arc<MdlModel>,
    clothes: Option<Arc<Clothes>>,
}

#[derive(Clone)]
struct Shown {
    id: ModelId,
    more: Vec<Option<SkinId>>,
    mdl: Arc<MdlModel>,
    clothes: Option<Arc<Clothes>>,
}

struct Place {
    world: World,
    prepared: Prepared,
    floor: FloorLight,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SkinKey {
    /// A file of `skins/`, for the game's own body or for a remade one.
    Worn(String, Option<usize>),
    Body(i32, usize),
    Tint(i32, i32, String, i32, ModelId),
    Small(String, i32, ModelId),
}

/// Model, skin, size in bits, whose.
type SimpleKey = (Arc<str>, i32, u32, i32);

enum Arrived {
    Place(Result<Box<Place>, String>),
    Model(String, Result<Box<Ready>, String>),
    Sprite(Arc<str>, Result<Vec<Model>, String>),
    Simple(SimpleKey, Option<(Model, [f32; 2])>),
    Skin(SkinKey, Option<Image>),
    /// A thread left, whatever became of it.
    End,
}

#[derive(Clone)]
struct Reader {
    gpu: Gpu,
    files: Arc<Files>,
    art: Arc<NewArt>,
    stop: Arc<AtomicBool>,
    /// What comes from the load before this one is thrown away.
    load: u64,
    send: Sender<(u64, Arrived)>,
}

impl Reader {
    fn art(&self) -> Art<'_> {
        Art {
            vfs: &self.files.vfs,
            palette: &self.files.palette,
            settings: &self.art,
            skins: &self.files.skins,
            cache: self.files.cache.as_ref(),
        }
    }

    fn give(&self, what: Arrived) {
        // nobody listens once `Assets` is gone
        let _ = self.send.send((self.load, what));
    }

    fn up<T>(&self, work: impl FnOnce(&mut Uploads) -> qwgpu::Result<T>) -> Result<T, String> {
        let mut up = Uploads::new(&self.gpu);
        let made = work(&mut up).and_then(|made| up.send().map(|_| made));
        made.map_err(|e| e.to_string())
    }

    fn model(&self, key: &str, fire: bool) -> Result<Ready, String> {
        let loaded = self.art().read_model(key);
        let mut mdl = loaded.mdl.ok_or("missing or not a valid MDL")?;
        weld(&mut mdl);
        if !fire {
            drop_fullbright(&mut mdl);
        }
        let mut skins = loaded.skins;
        let palette = &self.files.palette;
        let (model, more) = self.up(|up| {
            let first = skins.first().and_then(Option::as_ref);
            let model = Model::new(&self.gpu, up, &mdl, palette, first)?;
            let more = mdl.more_skins.iter().enumerate().map(|(i, own)| {
                if let Some(Some(p)) = skins.get(i + 1) {
                    return picture(&self.gpu, up, p).ok();
                }
                let p = Picture {
                    w: mdl.skin_width,
                    h: mdl.skin_height,
                    rgba: palette_to_rgba(own, palette),
                    packed: None,
                };
                picture(&self.gpu, up, &p).ok()
            });
            let more = more.collect();
            Ok((model, more))
        })?;
        let name = key.split_once('|').map_or(key, |k| k.0);
        let clothes = if is_body(name) && skins.len() == 3 {
            let (pants, shirt) = (skins.pop().flatten(), skins.pop().flatten());
            let base = skins.pop().flatten();
            base.map(|base| Arc::new(Clothes { base, shirt, pants }))
        } else {
            None
        };
        mdl.poses.truncate(mdl.verts_per_pose as usize); // the first stays for the skins of players
        mdl.poses.shrink_to_fit();
        Ok(Ready {
            model,
            more,
            mdl: Arc::new(mdl),
            clothes,
        })
    }

    fn sprite(&self, name: &str) -> Result<Vec<Model>, String> {
        let bytes = self.files.vfs.read(name, false, 0);
        let frames = bytes.and_then(|b| load_spr_frames(&b));
        let frames = frames.ok_or("missing or not a valid SPR")?;
        self.up(|up| {
            let model = |m| Model::new(&self.gpu, up, m, &self.files.palette, None);
            frames.iter().map(model).collect()
        })
    }

    fn place(&self, map: &str, precache: &[String]) -> Result<Box<Place>, String> {
        let ready = Mutex::new(Vec::new());
        let palette = &self.files.palette;
        let prepared = self.art().prepare(map, precache, &self.stop, |i, t| {
            let image = self.up(|up| texture(&self.gpu, up, t, palette)).ok();
            if let Ok(mut ready) = ready.lock() {
                if ready.len() <= i {
                    ready.resize(i + 1, None);
                }
                ready[i] = image; // without it, `World::new` tries again and tells why
            }
        })?;
        let mut prepared = prepared.ok_or("left for another map")?;
        let ready = ready.into_inner().unwrap_or_default();
        let (w, atlas) = (&prepared.world, &prepared.atlas);
        let world = self.up(|up| World::new(&self.gpu, up, w, atlas, palette, ready))?;
        for t in &mut prepared.world.textures {
            t.picture = Picture::default(); // the card has it
        }
        Ok(Box::new(Place {
            world,
            floor: FloorLight::new(&prepared.world),
            prepared,
        }))
    }

    fn skin(&self, p: Option<Picture>) -> Option<Image> {
        let mut p = p?;
        if self.art.player_mip > 0 {
            // counted from the size of Quake's own skin
            let width = 296u32.checked_shr(self.art.player_mip as u32);
            p = shrink(&p, width.unwrap_or(0).max(1));
        }
        self.up(|up| picture(&self.gpu, up, &p)).ok()
    }
}

/// Of what entity a pose is remembered.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Who {
    Number(usize),
    Slot(i32),
    HeldBy(i32),
    /// The weapon of the view.
    Hand(Arc<str>),
}

/// The last change of pose, and the light of the floor at a place.
struct Lasting {
    model: ModelId,
    pose: u32,
    before: u32,
    since: f64,
    at: [f32; 3],
    light: f32,
    /// [`Assets::lit`] of that light, 0 = to be looked up.
    lit: u32,
}

struct SlotSkin {
    colors: i32,
    name: String,
    skin: Option<SkinId>,
}

struct Crate {
    bounds: [f32; 6],
    hull: Option<ModelId>,
}

/// One per renderer.
pub struct Assets {
    pub options: Options,
    reader: Reader,
    receive: Receiver<(u64, Arrived)>,
    threads: Vec<JoinHandle<()>>,
    /// Threads of this load that have not ended.
    busy: usize,
    problems: Vec<String>,

    next: String,
    names: Vec<String>,
    /// Of the map that is loading, and not here yet.
    pending: HashSet<String>,
    /// What came before the map itself.
    early: Vec<Arrived>,

    map: String,
    prepared: Option<Prepared>,
    floor: FloorLight,
    /// Another number whenever the light of the map changes.
    lit: u32,
    styles: [f32; 64],
    fullbright: Option<Box<LightmapAtlas>>,
    relight: Option<Range<u32>>,

    models: HashMap<String, Option<Shown>>,
    /// Looks that were changed for another on this map, by [`named`].
    spare: HashMap<String, Shown>,
    /// The one of `spare` that a model had last.
    before: HashMap<String, String>,
    clothes: Vec<Arc<Clothes>>,
    sprites: HashMap<Arc<str>, Option<Vec<ModelId>>>,
    simple: HashMap<SimpleKey, Option<(ModelId, [f32; 2])>>,
    crates: HashMap<Arc<str>, Crate>,
    skins: HashMap<SkinKey, Option<SkinId>>,
    slots: HashMap<(i32, ModelId), SlotSkin>,
    /// Asked of a thread: models, sprites, simple items and skins that no map announced.
    asked: HashSet<String>,
    asked_simple: HashSet<SimpleKey>,
    asked_skins: HashSet<SkinKey>,
    lasting: HashMap<Who, Lasting>,
}

/// A model as these settings give it.
fn named(model: &str, a: &NewArt) -> String {
    let file = model.rsplit('/').next().unwrap_or(model);
    let stem = file.rsplit_once('.').map_or(file, |f| f.0);
    let skin = a.skins.get(weapon_of(model));
    let skin = skin.filter(|_| !a.models.contains_key(stem));
    let skin = skin.map_or("", String::as_str);
    format!("{model}|{}|{skin}", new_art(model, a))
}

/// On a wall of the museum: its middle at the place, no larger than [`SceneEntity::hang`].
fn hang(se: &SceneEntity, b: [f32; 6], e: &mut Entity) {
    let [x, y, z] = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
    let side = match (se.sideways, y > x) {
        (false, _) => 0.0,
        (true, true) => 180.0,
        (true, false) => -90.0,
    };
    let yaw = se.angles[1] + side + se.turned;
    let (wide, deep) = if se.turns {
        (x.hypot(y), 0.0)
    } else if se.sideways {
        (x.max(y), x.min(y))
    } else {
        (y, x)
    };
    let size = (se.hang[0] / wide.max(1.0)).min(se.hang[1] / z.max(1.0));
    e.size = size.min(36.0 / deep.max(1.0)).min(4.0);
    e.angles = [0.0, yaw, 0.0];
    let (sin, cos) = (yaw * std::f32::consts::PI / 180.0).sin_cos();
    let mid: [f32; 3] = std::array::from_fn(|k| (b[k] + b[k + 3]) / 2.0 * e.size);
    e.origin[0] -= mid[0] * cos - mid[1] * sin;
    e.origin[1] -= mid[0] * sin + mid[1] * cos;
    e.origin[2] -= mid[2];
}

fn color(c: i32) -> Option<u32> {
    u32::try_from(c).ok()
}

impl Assets {
    pub fn new(gpu: &Gpu, files: Files, art: NewArt) -> Self {
        let (send, receive) = channel();
        Self {
            options: Options::default(),
            reader: Reader {
                gpu: gpu.clone(),
                files: Arc::new(files),
                art: Arc::new(art),
                stop: Arc::default(),
                load: 0,
                send,
            },
            receive,
            threads: Vec::new(),
            busy: 0,
            problems: Vec::new(),
            next: String::new(),
            names: Vec::new(),
            pending: HashSet::new(),
            early: Vec::new(),
            map: String::new(),
            prepared: None,
            floor: FloorLight::default(),
            lit: 1,
            styles: [1.0; 64],
            fullbright: None,
            relight: None,
            models: HashMap::new(),
            spare: HashMap::new(),
            before: HashMap::new(),
            clothes: Vec::new(),
            sprites: HashMap::new(),
            simple: HashMap::new(),
            crates: HashMap::new(),
            skins: HashMap::new(),
            slots: HashMap::new(),
            asked: HashSet::new(),
            asked_simple: HashSet::new(),
            asked_skins: HashSet::new(),
            lasting: HashMap::new(),
        }
    }

    pub fn files(&self) -> &Files {
        &self.reader.files
    }

    pub fn art(&self) -> &NewArt {
        &self.reader.art
    }

    /// Empty until the map is up.
    pub fn map(&self) -> &str {
        &self.map
    }

    pub fn world(&self) -> Option<&BspWorld> {
        self.prepared.as_ref().map(|p| &p.world)
    }

    /// For rain.
    pub fn sky(&self) -> &[SkyTriangle] {
        self.prepared.as_ref().map_or(&[], |p| &p.sky)
    }

    pub fn lamps(&self) -> &[Lamp] {
        self.prepared.as_ref().map_or(&[], |p| &p.lamps)
    }

    /// Something is still on its way: a map, or what a scene met for the first time.
    pub fn busy(&self) -> bool {
        self.busy > 0
    }

    /// The map that [`Assets::begin`] asked for, or one of its models, is not here yet.
    pub fn loading(&self) -> bool {
        (self.map.is_empty() && !self.next.is_empty()) || !self.pending.is_empty()
    }

    /// Files that could not be used, each told once.
    pub fn take_problems(&mut self) -> Vec<String> {
        std::mem::take(&mut self.problems)
    }

    fn start(&mut self, work: impl FnOnce(&Reader) + Send + 'static) {
        struct End(Reader);
        impl Drop for End {
            fn drop(&mut self) {
                self.0.give(Arrived::End);
            }
        }
        self.threads.retain(|t| !t.is_finished());
        let end = End(self.reader.clone());
        self.busy += 1; // a thread that does not start drops `end` too
        match std::thread::Builder::new().spawn(move || work(&end.0)) {
            Ok(thread) => self.threads.push(thread),
            Err(e) => self.problems.push(format!("assets: no thread: {e}")),
        }
    }

    /// Loads a map while frames go on, and forgets the one before. `precache` is the server's list of models.
    pub fn begin(
        &mut self,
        renderer: &mut Renderer,
        map: &str,
        precache: &[String],
        art: NewArt,
    ) -> qwgpu::Result<()> {
        self.reader.stop.store(true, Ordering::Relaxed);
        self.reader.stop = Arc::default();
        self.reader.load += 1;
        self.busy = 0;

        // what the next map shows too stays on the card
        let same = art == *self.reader.art;
        self.reader.art = Arc::new(art);
        let mut kept = HashMap::new();
        for (key, shown) in self.models.drain().filter(|_| same) {
            if let Some(shown) = shown
                && let Some(model) = renderer.take_model(shown.id)
            {
                let more = shown.more.into_iter();
                let ready = Ready {
                    model,
                    more: more
                        .map(|s| s.and_then(|s| renderer.take_skin(s)))
                        .collect(),
                    mdl: shown.mdl,
                    clothes: shown.clothes,
                };
                kept.insert(key, Box::new(ready));
            }
        }
        renderer.set_world(None)?;
        self.spare.clear();
        self.before.clear();
        self.clothes.clear();
        self.sprites.clear();
        self.simple.clear();
        self.crates.clear();
        self.skins.clear();
        self.slots.clear();
        self.asked.clear();
        self.asked_simple.clear();
        self.asked_skins.clear();
        self.lasting.clear();
        self.early.clear();
        self.map.clear();
        self.prepared = None;
        self.fullbright = None;
        self.relight = None;
        self.next = map.to_owned();

        self.names.clear();
        let mut wanted = Vec::new();
        for n in precache {
            let model = n.len() > 4 && (n.ends_with(".mdl") || n.ends_with(".spr"));
            if (model || has_new_box(&self.reader.files.vfs, n, &self.reader.art))
                && !self.names.contains(n)
            {
                self.names.push(n.clone());
                match kept.remove(n) {
                    Some(ready) => self.early.push(Arrived::Model(n.clone(), Ok(ready))),
                    None => wanted.push(n.clone()),
                }
            }
        }
        self.pending = self.names.iter().cloned().collect();

        let (map, precache) = (map.to_owned(), precache.to_vec());
        self.start(move |r| r.give(Arrived::Place(r.place(&map, &precache))));
        let count = std::thread::available_parallelism().map_or(1, usize::from);
        let count = (count / 2).clamp(1, 8).min(wanted.len());
        let wanted = Arc::new(Mutex::new(wanted));
        for _ in 0..count {
            let wanted = wanted.clone();
            self.start(move |r| {
                while !r.stop.load(Ordering::Relaxed)
                    && let Some(name) = wanted.lock().ok().and_then(|mut w| w.pop())
                {
                    if name.ends_with(".spr") {
                        let frames = r.sprite(&name);
                        r.give(Arrived::Sprite(name.into(), frames));
                    } else {
                        let model = r.model(&name, true).map(Box::new);
                        r.give(Arrived::Model(name, model));
                    }
                }
            });
        }
        Ok(())
    }

    /// Gives the renderer what came since the last time; with `wait`, all that was asked for. An error is about the map,
    /// and there is none then.
    pub fn step(&mut self, renderer: &mut Renderer, wait: bool) -> Result<(), String> {
        loop {
            let next = if wait && self.busy > 0 {
                self.receive.recv().ok()
            } else {
                self.receive.try_recv().ok()
            };
            let Some((load, what)) = next else {
                return Ok(());
            };
            if load == self.reader.load {
                self.take_in(renderer, what)?;
            }
        }
    }

    fn take_in(&mut self, renderer: &mut Renderer, what: Arrived) -> Result<(), String> {
        match what {
            Arrived::End => self.busy = self.busy.saturating_sub(1),
            Arrived::Place(place) => {
                let map = std::mem::take(&mut self.next);
                let place = place.map_err(|e| format!("{map}: {e}"))?;
                let put = renderer.set_world(Some(place.world));
                put.map_err(|e| format!("{map}: {e}"))?;
                self.map = map;
                self.prepared = Some(place.prepared);
                self.floor = place.floor;
                self.styles = [1.0; 64];
                self.lit = self.lit.wrapping_add(1).max(1);
                for early in std::mem::take(&mut self.early) {
                    self.take_in(renderer, early)?;
                }
            }
            Arrived::Model(..) | Arrived::Sprite(..) if self.map.is_empty() => {
                self.early.push(what);
            }
            Arrived::Model(key, model) => self.add(renderer, key, model),
            Arrived::Sprite(key, frames) => self.add_sprite(renderer, key, frames),
            Arrived::Simple(key, made) => {
                self.asked_simple.remove(&key);
                let made = made.and_then(|(m, center)| Some((renderer.add_model(m).ok()?, center)));
                self.simple.insert(key, made);
            }
            Arrived::Skin(key, image) => {
                self.asked_skins.remove(&key);
                let skin = image.and_then(|i| renderer.add_skin(&i).ok());
                self.skins.insert(key, skin);
            }
        }
        Ok(())
    }

    fn add(&mut self, r: &mut Renderer, key: String, ready: Result<Box<Ready>, String>) {
        self.pending.remove(&key);
        self.asked.remove(&key);
        let shown = ready.and_then(|ready| {
            let clothes = ready.clothes.map(|new| {
                // both bodies of a player wear the same
                if let Some(old) = self.clothes.iter().find(|old| ***old == *new) {
                    return old.clone();
                }
                self.clothes.push(new.clone());
                new
            });
            let more = ready.more.into_iter();
            Ok(Shown {
                id: r.add_model(ready.model).map_err(|e| e.to_string())?,
                more: more.map(|image| r.add_skin(&image?).ok()).collect(),
                mdl: ready.mdl,
                clothes,
            })
        });
        let shown = shown.map_err(|e| self.problems.push(format!("assets: skipping {key}: {e}")));
        self.models.insert(key, shown.ok());
    }

    fn add_sprite(&mut self, r: &mut Renderer, key: Arc<str>, f: Result<Vec<Model>, String>) {
        self.pending.remove(&*key);
        self.asked.remove(&*key);
        let frames = f.and_then(|frames| {
            let ids = frames.into_iter().map(|m| r.add_model(m));
            ids.collect::<qwgpu::Result<_>>().map_err(|e| e.to_string())
        });
        let frames = frames.map_err(|e| self.problems.push(format!("assets: skipping {key}: {e}")));
        self.sprites.insert(key, frames.ok());
    }

    /// Other looks for models alone are put on at once, on the same map. False: they take [`Assets::begin`].
    pub fn wear(&mut self, next: &NewArt) -> bool {
        if self.loading() || self.map.is_empty() {
            return false;
        }
        let was = self.reader.art.clone();
        let same = NewArt {
            models: was.models.clone(),
            skins: was.skins.clone(),
            body: was.body.clone(),
            ..next.clone()
        };
        if same != *was {
            return false;
        }
        let changed = |model: &str| {
            named(model, &was) != named(model, next) || (is_body(model) && was.body != next.body)
        };
        let boxes = self.prepared.iter().flat_map(|p| p.item_brushes.keys());
        let named_boxes = self.names.iter().filter(|n| n.starts_with("maps/"));
        if self.map != "maps/museum.bsp" && boxes.chain(named_boxes).any(|n| changed(n)) {
            return false; // these are part of the world
        }
        // what threads still read is of the old look
        self.reader.stop.store(true, Ordering::Relaxed);
        self.reader.stop = Arc::default();
        self.reader.load += 1;
        self.reader.art = Arc::new(next.clone());
        self.busy = 0;
        self.asked.clear();
        self.asked_simple.clear();
        self.asked_skins.clear();
        self.simple.clear();
        let gone: Vec<String> = self.models.keys().cloned().collect();
        for key in gone.into_iter().filter(|k| !k.contains('|') && changed(k)) {
            // ponytail: the renderer keeps the old one until the next map
            let (old, new) = (named(&key, &was), named(&key, next));
            let model = self.models.remove(&key).flatten();
            if is_body(&key) {
                continue;
            }
            if let Some(model) = model {
                self.spare.insert(old.clone(), model);
                self.before.insert(key.clone(), old);
            }
            if let Some(back) = self.spare.get(&new) {
                self.models.insert(key, Some(back.clone()));
            }
        }
        true
    }

    /// A file of `skins/` arrived: who wears it is dressed again.
    pub fn skin_arrived(&mut self, name: &str) {
        self.slots.retain(|_, s| s.name != name); // ponytail: the old one waits in the renderer for the next map
        self.skins.retain(|k, _| match k {
            SkinKey::Worn(n, _) | SkinKey::Tint(_, _, n, ..) | SkinKey::Small(n, ..) => n != name,
            SkinKey::Body(..) => true,
        });
    }

    /// The server's patterns of light, at a time in seconds. [`Assets::relight`] then has what changed.
    pub fn animate(&mut self, patterns: &[Vec<u8>; 64], t: f64, fullbright: bool) {
        let Some(p) = &mut self.prepared else { return };
        if fullbright != self.fullbright.is_some() {
            self.lit = self.lit.wrapping_add(1).max(1);
            self.relight = Some(0..p.atlas.size);
            self.fullbright = None;
            if fullbright {
                let mut flat = p.atlas.clone();
                flat.pixels.fill(128);
                self.fullbright = Some(Box::new(flat));
            }
        }
        if fullbright {
            return;
        }
        let scale = |i: usize| lightstyle_scale(&String::from_utf8_lossy(&patterns[i]), t);
        let now: [f32; 64] = std::array::from_fn(scale);
        if now == self.styles {
            return;
        }
        let (first, last) = update_lightmap_atlas(&mut p.atlas, &p.world, &now, Some(&self.styles));
        self.styles = now;
        self.lit = self.lit.wrapping_add(1).max(1);
        if first < last {
            let old = self.relight.take().unwrap_or(first..last);
            self.relight = Some(old.start.min(first)..old.end.max(last));
        }
    }

    /// For [`Renderer::begin`]: what [`Assets::animate`] changed since the last time.
    pub fn relight(&mut self) -> Option<Lit<'_>> {
        let rows = self.relight.take()?;
        let atlas = match &self.fullbright {
            Some(flat) => flat,
            None => &self.prepared.as_ref()?.atlas,
        };
        Some(Lit { atlas, rows })
    }

    /// The scene's lights, and one on every rocket.
    pub fn lights(&self, scene: &Scene, o: &LightOptions) -> Vec<Light> {
        let mut out = Vec::new();
        for l in scene.lights.iter().filter(|l| o.colored || !l.extra) {
            out.push(Light {
                origin: l.origin,
                radius: l.radius,
                color: if o.colored { l.color } else { [1.0; 3] },
            });
        }
        let rockets = scene.entities.iter().filter(|e| {
            let model = self.models.get(&*e.model).and_then(Option::as_ref);
            o.rocket > 0.0 && e.art == ART_DEFAULT && model.is_some_and(|m| m.mdl.flags & 1 != 0)
        });
        out.extend(rockets.map(|e| Light {
            origin: e.origin,
            radius: 200.0 * o.rocket,
            color: match o.trail {
                _ if !o.colored => [1.0; 3],
                8 => [0.45, 0.85, 1.35],
                10 => [0.45, 1.35, 0.45],
                _ => [1.35, 0.85, 0.45],
            },
        }));
        for l in &mut out {
            l.color = l.color.map(|c| c * o.scale);
        }
        out
    }

    /// `None`: not here yet, or there is none.
    fn skin(
        &mut self,
        key: SkinKey,
        make: impl FnOnce(&Reader) -> Option<Picture> + Send + 'static,
    ) -> Option<Option<SkinId>> {
        if let Some(known) = self.skins.get(&key) {
            return Some(*known);
        }
        if self.asked_skins.insert(key.clone()) {
            self.start(move |r| r.give(Arrived::Skin(key, r.skin(make(r)))));
        }
        None
    }

    /// Quake's own body in the colors of a player: one picture for each player and body, made anew when they change.
    fn player_skin(
        &mut self,
        renderer: &mut Renderer,
        se: &SceneEntity,
        shown: &Shown,
    ) -> Option<SkinId> {
        let (colors, name, mdl) = (se.colors, se.skin.clone(), shown.mdl.clone());
        let dress = move |r: &Reader| Picture {
            w: mdl.skin_width,
            h: mdl.skin_height,
            rgba: palette_to_rgba(
                &dressed(&r.files.vfs, &mdl, &name),
                &player_palette(&r.files.palette, colors),
            ),
            packed: None,
        };
        if self.reader.art.player_mip > 0 {
            let key = SkinKey::Small(se.skin.clone(), colors, shown.id);
            return self.skin(key, move |r| Some(dress(r))).flatten();
        }
        let old = self.slots.get(&(se.slot, shown.id));
        if let Some(old) = old.filter(|s| s.colors == colors && s.name == se.skin) {
            return old.skin;
        }
        let old = old.and_then(|s| s.skin);
        let r = &self.reader;
        let image = r.up(|up| picture(&r.gpu, up, &dress(r)));
        let skin = image.and_then(|image| {
            let made = match old {
                Some(id) => renderer.change_skin(id, &image).map(|()| id),
                None => renderer.add_skin(&image),
            };
            made.map_err(|e| e.to_string())
        });
        let skin = skin.map_err(|e| {
            let told = format!("assets: colors of player {}: {e}", se.slot);
            self.problems.push(told);
        });
        let slot = SlotSkin {
            colors,
            name: se.skin.clone(),
            skin: skin.ok(),
        };
        self.slots.insert((se.slot, shown.id), slot);
        self.slots.get(&(se.slot, shown.id))?.skin
    }

    fn worn(&mut self, renderer: &mut Renderer, se: &SceneEntity, shown: &Shown) -> Option<SkinId> {
        let clothes = shown.clothes.clone();
        let body = clothes
            .as_ref()
            .and_then(|c| self.clothes.iter().position(|k| Arc::ptr_eq(k, c)));
        let tint = u32::try_from(se.tint).ok();
        // those two modes leave the skin as it is
        if let Some(tint) = tint.filter(|_| se.tint_mode != 1 && se.tint_mode != 3) {
            let mode = se.tint_mode;
            let (name, colors) = match mode {
                0 => (String::new(), 0), // the color alone
                _ => (se.skin.clone(), se.colors),
            };
            let key = SkinKey::Tint(se.tint, mode, name.clone(), colors, shown.id);
            let (mdl, clothes) = (shown.mdl.clone(), clothes.clone());
            let made = self.skin(key, move |r| {
                let body = clothes.as_ref().map(|c| c.body());
                r.art().tinted_skin(&mdl, &name, colors, tint, mode, body)
            });
            match made {
                None => return None, // on its way
                Some(Some(id)) => return Some(id),
                Some(None) => {}
            }
        }
        if is_body(&se.model) && !se.skin.is_empty() {
            let (name, clothes) = (se.skin.clone(), clothes.clone());
            let made = self.skin(SkinKey::Worn(name.clone(), body), move |r| {
                r.art()
                    .skin_picture(&name, clothes.as_ref().map(|c| c.body()))
            });
            match made {
                None => return None,
                Some(Some(id)) => return Some(id),
                Some(None) => {}
            }
        }
        if se.colors < 0 {
            return None;
        }
        if let (Some(c), Some(body)) = (clothes, body) {
            let colors = se.colors;
            let dress = move |r: &Reader| {
                let (shirt, pants) = (c.shirt.as_ref(), c.pants.as_ref());
                let palette = &r.files.palette;
                Some(dress_body(c.base.clone(), shirt, pants, colors, palette))
            };
            return self.skin(SkinKey::Body(colors, body), dress).flatten();
        }
        if (0..32).contains(&se.slot) {
            return self.player_skin(renderer, se, shown);
        }
        None
    }

    /// The model to show for a key, or the look it had until the new one is here: a hand is never empty.
    fn find(&mut self, key: &str, fire: bool) -> Option<Shown> {
        let name = if fire { key } else { STICK };
        if let Some(known) = self.models.get(name)
            && let Some(shown) = known
        {
            return Some(shown.clone());
        }
        if !self.models.contains_key(name)
            && !self.pending.contains(name)
            && self.asked.insert(name.to_owned())
        {
            // The server never named it: a gun of ours, a torch without its fire.
            let (key, name) = (key.to_owned(), name.to_owned());
            self.start(move |r| {
                let model = r.model(&key, fire).map(Box::new);
                r.give(Arrived::Model(name, model));
            });
        }
        let had = self.before.get(key).filter(|_| fire)?;
        self.spare.get(had).cloned()
    }

    fn simple_item(&mut self, se: &SceneEntity) -> Option<(ModelId, [f32; 2])> {
        let (size, ours) = (self.options.simple_items, self.options.simple_ours);
        let skin = i32::from(se.skinnum.max(0));
        let key = (se.model.clone(), skin, size.to_bits(), ours);
        if let Some(known) = self.simple.get(&key) {
            return *known;
        }
        if self.asked_simple.insert(key.clone()) {
            self.start(move |r| {
                let made = r.art().simple(&key.0, skin, size, ours).and_then(|s| {
                    let palette = &r.files.palette;
                    let model = |up: &mut Uploads| {
                        Model::new(&r.gpu, up, &s.model, palette, Some(&s.picture))
                    };
                    Some((r.up(model).ok()?, s.center))
                });
                r.give(Arrived::Simple(key, made));
            });
        }
        None // its model until then
    }

    fn crate_of(
        &mut self,
        renderer: &mut Renderer,
        model: &Arc<str>,
    ) -> ([f32; 6], Option<ModelId>) {
        if let Some(c) = self.crates.get(model) {
            return (c.bounds, c.hull);
        }
        let r = &self.reader;
        let made = crate_box(&r.files.vfs, model);
        let hull = r.up(|up| Model::new(&r.gpu, up, &made.hull, &r.files.palette, None));
        let hull = hull.ok().and_then(|hull| renderer.add_model(hull).ok());
        let bounds = made.bounds;
        self.crates.insert(model.clone(), Crate { bounds, hull });
        (bounds, hull)
    }

    /// Scene entities into what the renderer draws, at the time `t`. What is not on the card yet is left out, and asked for.
    pub fn resolve(&mut self, renderer: &mut Renderer, scene: &Scene, t: f64) -> Vec<Entity> {
        let mut out = Vec::with_capacity(scene.entities.len());
        if self.map.is_empty() {
            return out;
        }
        let turn = (t * 100.0) % 360.0;
        let lift = if self.options.item_bob {
            ((turn / 90.0 * std::f64::consts::PI).sin() * 5.0 + 5.0) as f32
        } else {
            self.options.item_height.clamp(0.0, 10.0)
        };
        for se in &scene.entities {
            let mut e = Entity {
                origin: se.origin,
                angles: se.angles,
                in_hand: se.in_hand,
                length: se.length,
                alpha: se.alpha,
                glow: se.glow,
                outline: color(se.outline),
                xray: color(se.xray),
                shell: color(se.shell),
                ..Entity::new(Thing::Brush(0))
            };
            if let Some(number) = se.model.strip_prefix('*') {
                if let Ok(part) = number.parse() {
                    e.thing = Thing::Brush(part);
                    e.pose = se.frame as u32;
                    out.push(e);
                }
                continue;
            }
            // the plates of the museum come with it, in a later stage
            if !se.plate.is_empty() || se.model.len() < 4 {
                continue;
            }
            let plain = se.art == ART_DEFAULT;
            if self.options.simple_items > 0.0
                && !se.in_hand
                && plain
                && let Some((sprite, middle)) = self.simple_item(se)
            {
                e.thing = Thing::Model(sprite);
                e.stands = self.options.simple_stands;
                if e.stands == Stands::Own {
                    e.angles[1] = turn as f32;
                }
                e.origin[0] += middle[0];
                e.origin[1] += middle[1];
                // as in ezQuake, where only a box drawn as a model stays still
                if self.options.item_bob || !se.model.starts_with("maps/") {
                    e.origin[2] += lift;
                }
                out.push(e);
                continue;
            }
            let with_art;
            let key = if plain {
                &*se.model
            } else {
                with_art = format!("{}|{}", se.model, se.art);
                &with_art
            };
            let brushes = self.prepared.as_ref().map(|p| &p.item_brushes);
            let brush = if se.art <= ART_QUAKE { &*se.model } else { key };
            if let Some(&part) = brushes.and_then(|b| b.get(brush)) {
                e.thing = Thing::Brush(part);
                e.pose = se.frame as u32;
                let shell = e.shell.is_some();
                let (bounds, hull) = if shell || se.hang[0] > 0.0 {
                    self.crate_of(renderer, &se.model)
                } else {
                    Default::default()
                };
                if se.hang[0] > 0.0 {
                    hang(se, bounds, &mut e);
                }
                out.push(e);
                if let Some(hull) = hull.filter(|_| shell) {
                    // the world has no outline to draw
                    out.push(Entity {
                        thing: Thing::Model(hull),
                        pose: 0,
                        hull: true,
                        ..e
                    });
                }
                continue;
            }
            if se.model.ends_with(".spr") {
                if let Some(frames) = self.sprites.get(&se.model) {
                    let frame = usize::try_from(se.frame).ok();
                    if let Some(&id) = frame.and_then(|f| frames.as_ref()?.get(f)) {
                        e.thing = Thing::Model(id);
                        out.push(e);
                    }
                } else if !self.pending.contains(&*se.model)
                    && self.asked.insert(se.model.to_string())
                {
                    let name = se.model.clone();
                    self.start(move |r| {
                        let frames = r.sprite(&name);
                        r.give(Arrived::Sprite(name, frames));
                    });
                }
                continue;
            }
            if !se.model.ends_with(".mdl") && !self.models.contains_key(key) {
                continue;
            }
            let flame = if self.options.own_fire {
                flame_kind(se)
            } else {
                0
            };
            if flame > 1 {
                continue; // nothing but fire
            }
            let Some(shown) = self.find(key, flame == 0) else {
                continue;
            };
            e.thing = Thing::Model(shown.id);
            // static things that share a model (torches) do not flicker as one
            let apart = if se.number >= RD_MAX_EDICTS {
                (se.number % 17) as f64 * 0.37
            } else {
                0.0
            };
            e.pose = mdl_pose(&shown.mdl, se.frame, t + apart);
            let who = if se.number > 0 {
                Who::Number(se.number)
            } else if se.slot >= 0 {
                Who::Slot(se.slot)
            } else if se.holder >= 0 {
                Who::HeldBy(se.holder)
            } else {
                Who::Hand(se.model.clone())
            };
            let lasting = self.lasting.entry(who).or_insert(Lasting {
                model: shown.id,
                pose: e.pose,
                before: e.pose,
                since: t,
                at: se.origin,
                light: 1.0,
                lit: 0,
            });
            if lasting.lit != self.lit || lasting.at != se.origin {
                lasting.lit = 0;
            }
            if lasting.model != shown.id || t < lasting.since {
                lasting.model = shown.id;
                (lasting.pose, lasting.before, lasting.since) = (e.pose, e.pose, t);
            } else if e.pose != lasting.pose {
                lasting.before = lasting.pose;
                (lasting.pose, lasting.since) = (e.pose, t);
            }
            e.before = lasting.before;
            e.lerp = ((t - lasting.since) / 0.1).min(1.0) as f32; // Quake animates ten times a second
            if se.hang[0] > 0.0 {
                let mut b = [1e9, 1e9, 1e9, -1e9, -1e9, -1e9f32];
                for p in &shown.mdl.poses {
                    for k in 0..3 {
                        b[k] = b[k].min(p.pos[k]);
                        b[k + 3] = b[k + 3].max(p.pos[k]);
                    }
                }
                hang(se, b, &mut e);
            } else if shown.mdl.flags & 8 != 0 {
                e.angles[1] = turn as f32;
                e.origin[2] += lift;
            }
            // R_AliasModelStandardLighting: the light of the floor below. Fire and lightning shine; nothing goes fully dark.
            let fire = se.model.starts_with("progs/bolt") || se.model.starts_with("progs/flame");
            if se.shines {
                e.full_light = true;
            } else if !fire && self.fullbright.is_none() {
                if lasting.lit == 0 {
                    let atlas = self.prepared.as_ref().map(|p| &p.atlas);
                    let light = atlas.map_or(1.0, |a| self.floor.at(a, e.origin));
                    lasting.light = light.clamp(0.3, 1.0);
                    (lasting.lit, lasting.at) = (self.lit, se.origin);
                }
                e.light = if se.hang[0] > 0.0 { 1.0 } else { lasting.light };
                e.shaded = true;
            }
            if is_body(&se.model) && se.colors >= 0 {
                e.light = e.light.max((8.0 + 120.0 * self.options.skin_light) / 128.0);
                e.full_light |= self.options.skin_light >= 1.0;
            }
            let number = usize::try_from(se.skinnum)
                .ok()
                .and_then(|n| n.checked_sub(1));
            let more = number.and_then(|n| *shown.more.get(n)?); // past the last: the first, as in QuakeWorld
            e.skin = self.worn(renderer, se, &shown).or(more);
            out.push(e);
        }
        out
    }
}

impl Drop for Assets {
    fn drop(&mut self) {
        self.reader.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
