//! The map with all that stands in it: read from the files, handed to the renderer, and looked up for each frame.

use std::collections::HashMap;

use qwcore::client::particles::Particles;
use qwcore::client::scene::{Entity, Light, Scene, Who, dress, held_models};
use qwcore::fs::Vfs;
use qwcore::proto::info;
use qwcore::proto::svc::Parser;
use qwcore::proto::text::readable;
use qwcore::world::bsp::World;
use qwcore::world::collision::Collision;
use qwcore::world::lightmap::{Atlas, FloorLight, Styles, style_scale};
use qwcore::world::mdl::{self, Model};
use qwcore::world::texture::{Palette, read_palette};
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
    /// By model, colours and name.
    skins: HashMap<(Name, [u8; 2], Name), Option<SkinId>>,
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

fn skip(name: &[u8], why: &str) {
    eprintln!("without {}: {why}", readable(name));
}

/// `map` is `maps/NAME.bsp`, `names` all that the server may show, and `vwep` what its players may hold.
pub fn load(
    vfs: Vfs,
    map: &[u8],
    names: &[Name],
    vwep: &[Name],
    colored: bool,
) -> Result<Loaded, String> {
    let vwep = held_models(vwep, |name| vfs.read(name).is_some());
    let palette = palette(&vfs)?;
    let what = readable(map);
    let file = vfs.read(map).ok_or(format!("{what} is not here"))?;
    let bad = |e| format!("{what}: {e}");
    let hulls = Collision::load(&file).map_err(bad)?;
    let mut world = World::load(&file).map_err(bad)?;
    if colored {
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
    Ok(Loaded {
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
            moving: HashMap::new(),
            styles: [1.0; 64],
        };
        for (name, models) in l.models {
            stage.add_model(name, models, r)?;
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
        self.models.insert(name, Some(Known { ids, models }));
        Ok(())
    }

    /// One that the server did not name is read when it is first seen.
    fn know(&mut self, name: &[u8], r: &mut Renderer) -> Result<(), qwrender::Error> {
        if self.models.contains_key(name) {
            return Ok(());
        }
        match read_model(&self.vfs, name) {
            Ok(models) => self.add_model(name.to_vec(), models, r)?,
            Err(why) => {
                skip(name, &why);
                self.models.insert(name.to_vec(), None);
            }
        }
        Ok(())
    }

    /// Lamps that flicker, and those that a button turned off.
    pub fn light(&mut self, patterns: &[Vec<u8>; 64], time: f64, r: &mut Renderer) {
        let mut now = [1.0; 64];
        for (scale, pattern) in now.iter_mut().zip(patterns) {
            *scale = style_scale(pattern, time);
        }
        if now != self.styles {
            let rows = self.atlas.update(&self.world, &now, &self.styles);
            self.styles = now;
            r.update_light(&self.atlas, rows);
        }
    }

    fn skin(
        &mut self,
        e: &Entity,
        colors: [u8; 2],
        p: Option<&Parser>,
        r: &mut Renderer,
    ) -> Result<Option<SkinId>, qwrender::Error> {
        let player = match e.who {
            Who::Player(slot) => p.and_then(|p| p.players.get(slot)),
            _ => None,
        };
        let name = player.map_or(&b""[..], |p| info::get(&p.userinfo, b"skin"));
        let key = (e.model.clone(), colors, name.to_vec());
        if let Some(known) = self.skins.get(&key) {
            return Ok(*known);
        }
        let model = self.models.get(&e.model).and_then(Option::as_ref);
        let Some(model) = model.and_then(|k| k.models.first()) else {
            return Ok(None);
        };
        if self.skins.len() >= MAX_SKINS {
            return Ok(None);
        }
        let file = if name.is_empty() {
            None
        } else {
            self.vfs.read([b"skins/", name, b".pcx"].concat())
        };
        let own = file.and_then(|f| mdl::load_pcx(&f, model.width, model.height));
        let pixels = match own {
            Some(mut pixels) => {
                model.pad_skin(&mut pixels);
                pixels
            }
            None => model.skins[0].clone(),
        };
        let size = [model.width, model.height];
        let made = r.add_skin(size, &pixels, &dress(&self.palette, colors))?;
        self.skins.insert(key, Some(made));
        Ok(Some(made))
    }

    /// The entities as the renderer takes them. What flies leaves its trail in `particles`, and a rocket its light.
    pub fn resolve(
        &mut self,
        scene: &mut Scene,
        time: f64,
        p: Option<&Parser>,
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
            let skin = match e.colors {
                Some(colors) => self.skin(e, colors, p, r)?,
                None => None,
            };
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
                particles.trail(n, m.flags, e.origin, time);
                if m.flags & mdl::ROCKET != 0 {
                    scene.lights.push(Light {
                        origin: e.origin,
                        radius: 200.0,
                        color: [1.35, 0.85, 0.45],
                    });
                }
            }
            let has = |start: &[u8]| e.model.starts_with(start);
            let bright = sprite || has(b"progs/bolt") || has(b"progs/flame");
            let light = if bright {
                1.0
            } else {
                self.floor.at(&self.atlas, e.origin).clamp(0.3, 1.0)
            };
            draw.what = What::Model {
                model,
                skin: skin.map_or(Skin::Own(e.skin.max(0) as usize), Skin::Other),
                poses,
                lerp,
                light,
                bright,
                in_hand: e.who == Who::Hand,
            };
            draws.push(draw);
        }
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
