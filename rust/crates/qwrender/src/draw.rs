//! A frame of the world.

mod particles;
pub(crate) mod post;
use std::ops::Range;

use qwcore::client::camera::{Camera, Mat4, mul, view_projection};
use qwcore::world::bsp::animated_texture;
use qwcore::world::lightmap::LightmapAtlas;
use qwcore::world::sky::{SKY_NOISE, dyed, sky_noise};
use qwcore::world::textures::Skybox;
use qwgpu::{
    Binding, Bindings, Blend, Buffer, Commands, Cull, DepthTest, Drawing, Error, Gpu, HostBuffer,
    Image, ImageDesc, Life, Pipeline, PipelineDesc, Rect, Result, Sampler, SamplerDesc, SetLayout,
    Shape, Slot, Uploads, Use, VertexBuffer, full_mips, vk,
};

use crate::stage::{Batch, Kind, Model, VERTEX, World};
use crate::{
    Entity, Fade, Filter, Flat, FlatStyle, Light, Look, ModelId, Shade, SkinId, Stands, Thing,
};

/// Lights, and shadows, that a frame has at most.
const MOST: usize = 32;
const FRAMES: usize = 3;
const UNIFORMS: usize = 16 * (4 + 3 * MOST);
/// C++ calls the triangles that turn to the right the front; the sides have the other names here.
const BACK: Cull = Cull::Front;
const FRONT: Cull = Cull::Back;

/// What changes with each draw: `PC` of world.vert.
struct Push([u32; 32]);

impl Push {
    const SIZE: usize = 16;
    const LIT: usize = 18;
    const AMBIENT: usize = 19;
    const EYE: usize = 20;
    const TIME: usize = 23;
    const KIND: usize = 24;
    const LERP: usize = 25;
    const SHADE: usize = 26;
    const TINT: usize = 28;

    fn set<const N: usize>(&mut self, at: usize, values: [f32; N]) {
        self.0[at..at + N].copy_from_slice(&values.map(f32::to_bits));
    }

    fn send(&self, d: &mut Drawing<'_>) -> Result<()> {
        let mut bytes = [0; 128];
        for (to, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(self.0) {
            *to = word.to_le_bytes();
        }
        d.push(&bytes)
    }
}

/// Where in the picture a view goes.
pub type PicturePart = Rect;

pub struct View<'a> {
    pub camera: Camera,
    pub entities: &'a [Entity],
    pub part: PicturePart,
}

/// What lights and darkens the world in a frame; what is past 32 of each is left out.
#[derive(Clone, Copy, Default)]
pub struct Dynamic<'a> {
    pub lights: &'a [Light],
    /// Round ones on the floor under these points: x, y, z and the radius.
    pub shadows: &'a [[f32; 4]],
}

/// Rows of the map's light that changed: [`qwcore::world::lightmap::update_lightmap_atlas`] says which.
pub struct Lit<'a> {
    pub atlas: &'a LightmapAtlas,
    pub rows: Range<u32>,
}

struct Skin {
    image: Image,
    bindings: Bindings,
}

/// For one kind of picture to draw into.
struct Pipelines {
    format: vk::Format,
    samples: u32,
    plain: Pipeline,
    /// The same, for walls alone: shorter.
    wall: Pipeline,
    /// See-through.
    water: Pipeline,
    clouds: Pipeline,
    boxed: Pipeline,
}

/// What the processor writes for each of the frames under way.
struct PerFrame {
    uniforms: HostBuffer,
    bindings: Bindings,
    light: Option<HostBuffer>,
}

struct Placed {
    world: World,
    surfaces: Vec<Bindings>,
    lightmap: Bindings,
}

pub struct Renderer {
    gpu: Gpu,
    texture: SetLayout,
    uniforms: SetLayout,
    filter: Filter,
    /// For the map, which may leave out its finest levels, and for everything else.
    samplers: [Sampler; 2],
    flat: Sampler,
    pipelines: Vec<Pipelines>,
    frames: Vec<PerFrame>,
    world: Option<Placed>,
    models: Vec<Option<(Model, SkinId)>>,
    skins: Vec<Option<Skin>>,
    clouds: Option<Skin>,
    boxed: Option<Skin>,
    now: Now,
}

/// Of the frame that [`Renderer::begin`] began.
#[derive(Default)]
struct Now {
    slot: usize,
    pipelines: usize,
    look: Look,
    lights: Vec<Light>,
    jitter: [f32; 2],
}

fn samplers(gpu: &Gpu, f: &Filter) -> Result<[Sampler; 2]> {
    let make = |first| {
        Sampler::new(
            gpu,
            &SamplerDesc {
                smooth: true, // far away squares would only shimmer
                smooth_mips: true,
                repeat: true,
                anisotropy: f.anisotropy,
                bias: f.bias,
                hard: f.hard,
                first,
            },
        )
    };
    Ok([make(f.skip as f32)?, make(0.0)?])
}

pub(crate) fn words(bytes: &[u8]) -> Vec<u32> {
    let words = bytes.as_chunks::<4>().0;
    words.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

macro_rules! shader {
    ($name:literal) => {
        &$crate::draw::words(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/shaders/",
            $name,
            ".spv"
        )))
    };
}
pub(crate) use shader;

fn paint(rgb: u32, gamma: f32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((rgb >> shift & 255) as f32 / 255.0).powf(gamma))
}

/// `R_RotateForEntity` of GLQuake: yaw, then pitch the other way round, then roll, then the place.
fn placed(e: &Entity, angles: [f32; 3]) -> Mat4 {
    let d = std::f32::consts::PI / 180.0;
    let (sy, cy) = (angles[1] * d).sin_cos();
    let (sp, cp) = (-angles[0] * d).sin_cos();
    let (sr, cr) = (angles[2] * d).sin_cos();
    #[rustfmt::skip]
    let (rz, ry, rx) = (
        [cy, sy, 0., 0., -sy, cy, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.],
        [cp, 0., -sp, 0., 0., 1., 0., 0., sp, 0., cp, 0., 0., 0., 0., 1.],
        [1., 0., 0., 0., 0., cr, sr, 0., 0., -sr, cr, 0., 0., 0., 0., 1.],
    );
    let mut m = mul(&rz, &mul(&ry, &rx));
    for k in 0..3 {
        m[k] *= e.length * e.size;
        m[4 + k] *= e.size;
        m[8 + k] *= e.size;
    }
    m[12..15].copy_from_slice(&e.origin);
    m
}

/// The whole box of a model is beyond one side of the picture, with some room for its outline.
fn outside(mvp: &Mat4, m: &Model) -> bool {
    let mut beyond = [0; 4];
    for i in 0..8 {
        let p: [f32; 3] =
            std::array::from_fn(|k| if i >> k & 1 == 1 { m.high[k] } else { m.low[k] });
        let c: [f32; 4] = std::array::from_fn(|k| {
            mvp[k] * p[0] + mvp[4 + k] * p[1] + mvp[8 + k] * p[2] + mvp[12 + k]
        });
        let side = c[3] + 0.05 * c[3].abs();
        let past = [c[0] < -side, c[0] > side, c[1] < -side, c[1] > side];
        for (n, past) in beyond.iter_mut().zip(past) {
            *n += i32::from(past);
        }
    }
    beyond.contains(&8)
}

fn uniforms(look: &Look, hdr: bool, now: &Dynamic<'_>) -> [u8; UNIFORMS] {
    let mut v = [0.0f32; UNIFORMS / 4];
    let lights = &now.lights[..now.lights.len().min(MOST)];
    let shadows = &now.shadows[..now.shadows.len().min(MOST)];
    let (near, far) = match look.fog.map(|f| f.fade) {
        None => (0.0, 0.0),
        Some(Fade::Linear(from, to)) => (from, to.max(1.0)),
        Some(Fade::Exponential(density)) => (density, -1.0),
        Some(Fade::Squared(density)) => (density, -2.0),
    };
    let (glow, most) = if hdr {
        (0.8 * (look.bloom / 0.55).min(1.0), 1.6)
    } else {
        (0.0, 0.0)
    };
    let fog = look.fog.map_or([0.0; 3], |f| paint(f.color, look.gamma));
    let sky = look.fog.map_or(0.0, |f| f.sky.clamp(0.0, 1.0));
    v[..16].copy_from_slice(&[
        lights.len() as f32,
        look.gamma,
        glow,
        most,
        look.contrast,
        look.map_light,
        near,
        far,
        fog[0],
        fog[1],
        fog[2],
        sky,
        shadows.len() as f32,
        look.caustics,
        f32::from(look.refraction > 1),
        look.shadow_dark,
    ]);
    for (i, l) in lights.iter().enumerate() {
        let at = 16 + 4 * i;
        v[at..at + 3].copy_from_slice(&l.origin);
        v[at + 3] = l.radius;
        v[at + 4 * MOST..at + 4 * MOST + 3].copy_from_slice(&l.color);
    }
    for (i, s) in shadows.iter().enumerate() {
        let at = 16 + 4 * (2 * MOST + i);
        v[at..at + 4].copy_from_slice(s);
    }
    let mut bytes = [0; UNIFORMS];
    for (to, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(v) {
        *to = v.to_le_bytes();
    }
    bytes
}

impl Renderer {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let uniforms = SetLayout::new(gpu, &[Slot::Uniforms])?;
        let frames = (0..FRAMES).map(|_| {
            let size = UNIFORMS as u64;
            let buffer = HostBuffer::new(gpu, size, vk::BufferUsageFlags::UNIFORM_BUFFER)?;
            Ok(PerFrame {
                bindings: Bindings::new(gpu, &uniforms, &[Binding::Uniforms(&buffer, 0, size)])?,
                uniforms: buffer,
                light: None,
            })
        });
        let look = Look::default();
        Ok(Self {
            frames: frames.collect::<Result<_>>()?,
            gpu: gpu.clone(),
            texture: SetLayout::new(gpu, &[Slot::Texture])?,
            uniforms,
            filter: look.filter,
            samplers: samplers(gpu, &look.filter)?,
            flat: Sampler::new(gpu, &SamplerDesc::default())?,
            pipelines: Vec::new(),
            world: None,
            models: Vec::new(),
            skins: Vec::new(),
            clouds: None,
            boxed: None,
            now: Now::default(),
        })
    }

    fn bindings(&self, image: &Image, sampler: &Sampler) -> Result<Bindings> {
        Bindings::new(
            &self.gpu,
            &self.texture,
            &[Binding::Texture(image, sampler)],
        )
    }

    /// Takes the place of the map before, with its models and skins: their ids are dead.
    pub fn set_world(&mut self, world: Option<World>) -> Result<()> {
        self.models.clear();
        self.skins.clear();
        for f in &mut self.frames {
            f.light = None;
        }
        self.world = match world {
            None => None,
            Some(world) => Some(Placed {
                surfaces: self.surfaces(&world)?,
                lightmap: self.bindings(&world.lightmap, &self.flat)?,
                world,
            }),
        };
        Ok(())
    }

    fn surfaces(&self, world: &World) -> Result<Vec<Bindings>> {
        let bind = |s: &crate::stage::Surface| self.bindings(&s.image, &self.samplers[0]);
        world.surfaces.iter().map(bind).collect()
    }

    pub fn has_world(&self) -> bool {
        self.world.is_some()
    }

    pub fn add_model(&mut self, model: Model) -> Result<ModelId> {
        let skin = self.add_skin(&model.image)?;
        self.models.push(Some((model, skin)));
        Ok(ModelId(self.models.len() - 1))
    }

    /// For the renderer's next map: nothing is read or copied again.
    pub fn take_model(&mut self, id: ModelId) -> Option<Model> {
        let (model, skin) = self.models.get_mut(id.0)?.take()?;
        self.take_skin(skin);
        Some(model)
    }

    pub fn add_skin(&mut self, image: &Image) -> Result<SkinId> {
        let skin = self.skin(image)?;
        self.skins.push(Some(skin));
        Ok(SkinId(self.skins.len() - 1))
    }

    /// The same id with another picture: the colors of a player who changed them.
    pub fn change_skin(&mut self, id: SkinId, image: &Image) -> Result<()> {
        let skin = self.skin(image)?;
        let old = self.skins.get_mut(id.0);
        *old.ok_or(Error::Invalid("skin of another map"))? = Some(skin);
        Ok(())
    }

    pub fn take_skin(&mut self, id: SkinId) -> Option<Image> {
        Some(self.skins.get_mut(id.0)?.take()?.image)
    }

    fn skin(&self, image: &Image) -> Result<Skin> {
        Ok(Skin {
            bindings: self.bindings(image, &self.samplers[1])?,
            image: image.clone(),
        })
    }

    /// Six pictures in place of the map's sky.
    pub fn set_skybox(&mut self, up: &mut Uploads, sky: Option<&Skybox>) -> Result<()> {
        self.boxed = match sky {
            None => None,
            Some(sky) => {
                let flat = ImageDesc::flat(sky.size, sky.size, vk::Format::R8G8B8A8_UNORM);
                let image = Image::new(
                    &self.gpu,
                    &ImageDesc {
                        shape: Shape::Cube,
                        mips: full_mips(sky.size, sky.size),
                        usage: flat.usage | vk::ImageUsageFlags::TRANSFER_SRC,
                        ..flat
                    },
                )?;
                up.image(&image, &sky.faces)?;
                Some(self.skin(&image)?)
            }
        };
        Ok(())
    }

    fn make_clouds(&self) -> Result<Skin> {
        let side = SKY_NOISE as u32;
        let flat = ImageDesc::flat(side, side, vk::Format::R8G8_UNORM);
        let image = Image::new(
            &self.gpu,
            &ImageDesc {
                depth: side,
                shape: Shape::Volume,
                mips: full_mips(side, side),
                usage: flat.usage | vk::ImageUsageFlags::TRANSFER_SRC,
                life: Life::Long,
                ..flat
            },
        )?;
        let mut up = Uploads::new(&self.gpu);
        up.image(&image, &sky_noise())?;
        up.send()?;
        self.skin(&image)
    }

    fn make_pipelines(&self, format: vk::Format, samples: u32) -> Result<Pipelines> {
        let vertices = world_vertices();
        let make = |fragment: &[u32], variant, blend, test| {
            Pipeline::new(
                &self.gpu,
                &PipelineDesc {
                    vertex: shader!("world.vert"),
                    fragment,
                    variant,
                    sets: &[&self.texture, &self.texture, &self.uniforms],
                    push: 128,
                    vertices: &vertices,
                    colors: &[(format, blend)],
                    depth: Some((self.gpu.depth_format(), test)),
                    samples,
                },
            )
        };
        let solid = |code: &[u32], variant| make(code, variant, Blend::Replace, DepthTest::Write);
        let world = shader!("world.frag");
        Ok(Pipelines {
            format,
            samples,
            plain: solid(world, None)?,
            wall: solid(world, Some(1))?,
            water: make(world, None, Blend::Over, DepthTest::Read)?,
            clouds: solid(shader!("sky.frag"), None)?,
            boxed: solid(shader!("skybox.frag"), None)?,
        })
    }

    /// Everything that has to happen before the pass. `slot`: of [`qwgpu::Frame`]; `to` and `samples`: what the pass draws
    /// into. A setting that changed since the last frame is taken up here.
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        &mut self,
        commands: &mut Commands,
        slot: usize,
        to: vk::Format,
        samples: u32,
        look: &Look,
        now: &Dynamic<'_>,
        lit: Option<Lit<'_>>,
    ) -> Result<()> {
        if look.filter != self.filter {
            self.samplers = samplers(&self.gpu, &look.filter)?;
            self.filter = look.filter;
            if let Some(mut placed) = self.world.take() {
                placed.surfaces = self.surfaces(&placed.world)?;
                self.world = Some(placed);
            }
            for i in 0..self.skins.len() {
                if let Some(old) = &self.skins[i] {
                    self.skins[i] = Some(self.skin(&old.image)?);
                }
            }
            for old in [self.clouds.take(), self.boxed.take()] {
                let Some(old) = old else { continue };
                let fresh = self.skin(&old.image)?;
                if old.image.desc().shape == Shape::Cube {
                    self.boxed = Some(fresh);
                } else {
                    self.clouds = Some(fresh);
                }
            }
        }
        if look.deep_sky && self.clouds.is_none() {
            self.clouds = Some(self.make_clouds()?);
        }
        let known = |p: &Pipelines| (p.format, p.samples) == (to, samples);
        let pipelines = match self.pipelines.iter().position(known) {
            Some(i) => i,
            None => {
                self.pipelines.push(self.make_pipelines(to, samples)?);
                self.pipelines.len() - 1
            }
        };
        let hdr = to == vk::Format::R16G16B16A16_SFLOAT;
        let frame = self.frames.get_mut(slot);
        let frame = frame.ok_or(Error::Invalid("number of a frame"))?;
        frame.uniforms.write(0, &uniforms(look, hdr, now))?;
        if let (Some(lit), Some(placed)) = (lit, &self.world) {
            update_light(&self.gpu, commands, frame, &placed.world.lightmap, &lit)?;
        }
        self.now.jitter = [0.; 2];
        self.now.slot = slot;
        self.now.pipelines = pipelines;
        self.now.look = *look;
        self.now.lights.clear();
        self.now.lights.extend(now.lights.iter().take(MOST));
        Ok(())
    }

    /// Inside a pass whose depth starts at 1. Before any map there is nothing to draw.
    pub fn draw(&self, d: &mut Drawing<'_>, view: &View<'_>) -> Result<()> {
        if let Some(mut scene) = self.scene(view) {
            scene.solid(d)?;
            scene.finish(d, None)?;
        }
        Ok(())
    }

    fn scene<'a>(&'a self, view: &'a View<'a>) -> Option<Scene<'a>> {
        let (Some(placed), Some(pipelines)) = (&self.world, self.pipelines.get(self.now.pipelines))
        else {
            return None;
        };
        let c = &view.camera;

        let mut push = Push([0; 32]);
        push.set(Push::EYE, c.origin);
        push.set(Push::TIME, [c.time]);
        Some(Scene {
            r: self,
            look: &self.now.look,
            p: pipelines,
            world: placed,
            uniforms: &self.frames[self.now.slot].bindings,
            view,
            eye: self.clip(view),
            push,
            water_left: false,
            sky_left: false,
        })
    }

    fn clip(&self, v: &View<'_>) -> Mat4 {
        let mut m = view_projection(&v.camera, v.part.width as f32 / v.part.height as f32);
        if self.now.jitter != [0.; 2] {
            for c in m.as_chunks_mut::<4>().0 {
                for k in 0..2 {
                    c[k] += self.now.jitter[k] * c[3]
                }
            }
        }
        m
    }
}

fn update_light(
    gpu: &Gpu,
    commands: &mut Commands,
    frame: &mut PerFrame,
    to: &Image,
    lit: &Lit<'_>,
) -> Result<()> {
    let (side, rows) = (lit.atlas.size, &lit.rows);
    if rows.is_empty() {
        return Ok(());
    }
    let row = side as usize * lit.atlas.channels as usize;
    let pixels = lit
        .atlas
        .pixels
        .get(rows.start as usize * row..rows.end as usize * row);
    let pixels = pixels.ok_or(Error::Invalid("rows of the light"))?;
    if to.desc().width != side {
        return Err(Error::Invalid("light of another map"));
    }
    if frame.light.is_none() {
        let all = lit.atlas.pixels.len() as u64;
        frame.light = Some(HostBuffer::new(gpu, all, vk::BufferUsageFlags::empty())?);
    }
    let Some(staging) = &mut frame.light else {
        return Ok(());
    };
    staging.write(0, pixels)?;
    commands.transition(to, Use::Sampled, Use::CopyTarget);
    let part = Rect {
        x: 0,
        y: rows.start,
        width: side,
        height: rows.end - rows.start,
    };
    commands.copy_to_image(staging, 0, to, 0, Some(part))?;
    commands.transition(to, Use::CopyTarget, Use::Sampled);
    Ok(())
}

/// One view being drawn.
struct Scene<'a> {
    r: &'a Renderer,
    look: &'a Look,
    p: &'a Pipelines,
    world: &'a Placed,
    uniforms: &'a Bindings,
    view: &'a View<'a>,
    eye: Mat4,
    push: Push,
    water_left: bool,
    sky_left: bool,
}

/// The pipeline, and the depth test of the C++ client: equal is not nearer.
fn set(d: &mut Drawing<'_>, p: &Pipeline, test: DepthTest) -> Result<()> {
    d.pipeline(p)?;
    d.depth(test, vk::CompareOp::LESS);
    Ok(())
}

fn both(d: &mut Drawing<'_>, b: &Buffer, now: u64, before: u64) -> Result<()> {
    d.vertices(0, b, now)?;
    d.vertices(1, b, before)
}

impl<'a> Scene<'a> {
    fn solid(&mut self, d: &mut Drawing<'_>) -> Result<()> {
        d.viewport(self.view.part, 0., 1.)?;
        d.scissor(self.view.part)?;
        set(d, &self.p.plain, DepthTest::Write)?;
        d.cull(Cull::None);
        d.bind(0, &self.world.surfaces[0])?;
        d.bind(1, &self.world.lightmap)?;
        d.bind(2, self.uniforms)?;
        self.map_buffers(d)?;
        self.parts(
            |s, d, part, mvp, pressed| s.batches(d, part, mvp, pressed, false),
            d,
        )?;
        if self.look.world_outline > 0.0 {
            self.lines(d)?;
        }
        if self.view.entities.iter().any(|e| e.xray.is_some()) {
            self.behind_walls(d)?;
        }
        self.models(d, false)?;
        self.push.set(Push::SHADE, [0.0; 2]);
        self.map_buffers(d)?;
        if self.sky_left {
            self.sky(d)?;
        }
        Ok(())
    }

    fn finish(
        &mut self,
        d: &mut Drawing<'_>,
        under: Option<(&Pipeline, &Bindings, &Bindings)>,
    ) -> Result<()> {
        if self.water_left {
            if let Some((pipe, color, depth)) = under {
                set(d, pipe, DepthTest::Read)?;
                d.bind(1, color)?;
                d.bind(2, self.uniforms)?;
                d.bind(3, depth)?;
                self.map_buffers(d)?;
            } else {
                set(d, &self.p.water, DepthTest::Read)?;
            }
            d.cull(BACK); // the map holds each surface twice, once per side: the near one
            self.push.set(Push::LERP, [0.0]);
            self.push.set(Push::TINT, [0.0; 3]);
            self.parts(
                |s, d, part, mvp, pressed| s.batches(d, part, mvp, pressed, true),
                d,
            )?;
        }
        let through = |e: &Entity| matches!(e.thing, Thing::Model(_)) && e.alpha < 1.0;
        if self.view.entities.iter().any(through) {
            set(d, &self.p.water, DepthTest::Read)?;
            d.bind(1, &self.world.lightmap)?;
            self.models(d, true)?;
        }
        Ok(())
    }

    fn map_buffers(&self, d: &mut Drawing<'_>) -> Result<()> {
        both(d, &self.world.world.vertices, 0, 0)?;
        d.indices(&self.world.world.indices, 0, true)
    }

    /// The map, then each door and lift in its place.
    fn parts(
        &mut self,
        mut each: impl FnMut(&mut Self, &mut Drawing<'_>, usize, &Mat4, bool) -> Result<()>,
        d: &mut Drawing<'_>,
    ) -> Result<()> {
        let eye = self.eye;
        each(self, d, 0, &eye, false)?;
        for e in self.view.entities {
            if let Thing::Brush(part @ 1..) = e.thing
                && (part as usize) < self.world.world.parts.len()
            {
                let mvp = mul(&eye, &placed(e, e.angles));
                each(self, d, part as usize, &mvp, e.pose != 0)?;
            }
        }
        Ok(())
    }

    /// The sky of this batch is not what the map's texture shows.
    fn elsewhere(&self, b: &Batch) -> bool {
        let s = &self.world.world.surfaces[b.surface];
        s.kind == Kind::Sky
            && !self.look.fast_sky
            && (self.r.boxed.is_some() || (self.look.deep_sky && s.tones.clouds))
    }

    fn batches(
        &mut self,
        d: &mut Drawing<'_>,
        part: usize,
        mvp: &Mat4,
        pressed: bool,
        water_pass: bool,
    ) -> Result<()> {
        let (look, world) = (self.look, &self.world.world);
        let own_water = look.water > 0.0 && !look.fast_liquids;
        // at 1 it goes with the walls and writes depth: effects under it stay hidden
        let clear = own_water && look.water < 1.0;
        let flat = look.floors.is_some() || look.walls.is_some();
        self.push.set(0, *mvp);
        let (mut culled, mut plain) = (false, false);
        for b in &world.batches[world.parts[part].clone()] {
            let s = &world.surfaces[b.surface];
            let water = own_water && s.dye == Some(0);
            if self.elsewhere(b) {
                self.sky_left = true;
                continue;
            }
            if (water && clear) != water_pass {
                self.water_left = true;
                continue;
            }
            let wall = s.kind == Kind::Wall;
            let kind = match s.kind {
                _ if water => 7.0,
                Kind::Sky if look.fast_sky => 4.0,
                Kind::Wall if flat => 5.0,
                Kind::Liquid if look.fast_liquids => 6.0,
                Kind::Wall => 0.0,
                Kind::Holes => 0.25,
                Kind::Liquid => 1.0,
                Kind::Sky => 2.0,
            };
            let alone = kind == 0.0;
            if alone != plain {
                plain = alone;
                let p = if alone { &self.p.wall } else { &self.p.plain };
                set(d, p, DepthTest::Write)?;
            }
            if wall != culled {
                culled = wall; // a wall has one side; not every map holds both of its liquids
                d.cull(if wall { BACK } else { Cull::None });
            }
            let time = f64::from(self.view.camera.time);
            let shown = animated_texture(&s.anim, b.surface as i32, pressed, time);
            let shown = self.world.surfaces.get(shown as usize);
            d.bind(0, shown.unwrap_or(&self.world.surfaces[b.surface]))?;
            self.push.set(Push::SIZE, s.size);
            self.push.set(Push::LIT, [if b.lit { 1.0 } else { 0.0 }]);
            self.push
                .set(Push::AMBIENT, [if water { look.water } else { 1.0 }]);
            self.push.set(Push::KIND, [kind]);
            let tint = if kind == 5.0 {
                let side = |f: Option<Flat>| match f {
                    None => -2.0,
                    Some(Flat::Average) => -1.0,
                    Some(Flat::Color(rgb)) => rgb as f32,
                };
                let style = match look.flat_style {
                    FlatStyle::Plain => 0.0,
                    FlatStyle::Dyed => 1.0,
                    FlatStyle::Brightness => 2.0,
                };
                [side(look.floors), side(look.walls), style]
            } else {
                s.dye.map_or([0.0; 3], |i| look.dyes[i])
            };
            self.push.set(Push::TINT, tint);
            self.push.send(d)?;
            d.draw_indexed(b.first, b.count, 0, 0..1)?;
        }
        if culled {
            d.cull(Cull::None);
        }
        if plain {
            set(d, &self.p.plain, DepthTest::Write)?;
        }
        Ok(())
    }

    fn lines(&mut self, d: &mut Drawing<'_>) -> Result<()> {
        let Some(lines) = &self.world.world.lines else {
            return Ok(());
        };
        d.vertices(0, &lines.ends[0], 0)?;
        d.vertices(1, &lines.ends[1], 0)?;
        d.indices(&lines.corners, 0, true)?;
        let part = self.view.part;
        let pixel = [2.0 / part.width as f32, 2.0 / part.height as f32];
        self.push.set(Push::KIND, [9.0]);
        self.push
            .set(Push::AMBIENT, [self.look.world_outline / 2.0]);
        self.push.set(Push::SIZE, pixel);
        let color = paint(self.look.world_outline_color, self.look.gamma);
        self.push.set(Push::TINT, color);
        self.parts(
            |s, d, part, mvp, _| {
                let Some(&(first, count @ 1..)) = lines.parts.get(part) else {
                    return Ok(());
                };
                s.push.set(0, *mvp);
                s.push.send(d)?;
                d.draw_indexed(first, count, 0, 0..1)
            },
            d,
        )?;
        self.push.set(Push::TINT, [0.0; 3]);
        Ok(())
    }

    fn model(&self, e: &Entity) -> Option<(&'a Model, &'a Skin)> {
        let Thing::Model(id) = e.thing else {
            return None;
        };
        let (model, own) = self.r.models.get(id.0)?.as_ref()?;
        let skin = |id: SkinId| self.r.skins.get(id.0)?.as_ref();
        let skin = e.skin.and_then(skin).or_else(|| skin(*own))?;
        (e.pose < model.poses).then_some((model, skin))
    }

    fn model_buffers(&self, d: &mut Drawing<'_>, m: &Model, e: &Entity) -> Result<()> {
        let at = |pose: u32| u64::from(pose) * u64::from(m.per_pose) * VERTEX as u64;
        let before = if e.before < m.poses { e.before } else { e.pose };
        both(d, &m.vertices, at(e.pose), at(before))?;
        d.indices(&m.indices, 0, true)
    }

    /// Before any model, so that only the world hides players and their own arms do not.
    fn behind_walls(&mut self, d: &mut Drawing<'_>) -> Result<()> {
        d.pipeline(&self.p.water)?;
        d.depth(DepthTest::Read, vk::CompareOp::GREATER);
        d.cull(BACK);
        let kept = self.push.0;
        for e in self.view.entities {
            let (Some(color), Some((m, skin))) = (e.xray, self.model(e)) else {
                continue;
            };
            if e.in_hand || m.sprite {
                continue;
            }
            self.push.set(0, mul(&self.eye, &placed(e, e.angles)));
            self.push.set(Push::KIND, [9.0]);
            self.push.set(Push::AMBIENT, [0.0]); // no wider than the model
            self.push.set(Push::LERP, [e.lerp]);
            self.push.set(Push::TINT, paint(color, self.look.gamma));
            d.bind(0, &skin.bindings)?;
            self.model_buffers(d, m, e)?;
            self.push.send(d)?;
            d.draw_indexed(0, m.count, 0, 0..1)?;
        }
        self.push.0 = kept;
        set(d, &self.p.plain, DepthTest::Write)
    }

    /// `R_DrawAliasModel`: the light of the floor, and what each light in reach adds.
    fn light(&self, e: &Entity) -> [f32; 3] {
        let mut level = [e.light; 3];
        let lights = if e.full_light {
            &[]
        } else {
            &*self.r.now.lights
        };
        for l in lights {
            let [x, y, z]: [f32; 3] = std::array::from_fn(|k| e.origin[k] - l.origin[k]);
            let add = l.radius - (x * x + y * y + z * z).sqrt();
            if add > 0.0 {
                for (to, color) in level.iter_mut().zip(l.color) {
                    *to += add / 127.5 * color; // luxels to the scale of the lightmap: 128 is normal light
                }
            }
        }
        let mut level = level.map(|l| l.min(1.5)); // GLQuake caps it at 192
        if let (true, Some(shell)) = (e.in_hand, e.shell) {
            // the weapon in hand takes the color of the powerup
            for (to, color) in level.iter_mut().zip(paint(shell, 1.0)) {
                *to *= 0.25 + 1.1 * color;
            }
        }
        level
    }

    fn models(&mut self, d: &mut Drawing<'_>, see_through: bool) -> Result<()> {
        let (cam, part) = (&self.view.camera, self.view.part);
        // how much of the world a pixel covers one unit away
        let half = cam.fov_x * std::f32::consts::PI / 360.0;
        let pixel = 2.0 * half.tan() / part.width as f32;
        for e in self.view.entities {
            if (e.alpha < 1.0) != see_through || e.alpha <= 0.0 {
                continue;
            }
            let Some((m, skin)) = self.model(e) else {
                continue;
            };
            let mut angles = e.angles;
            if m.sprite {
                let yaw = match e.stands {
                    Stands::Facing | Stands::Upright => cam.angles[1],
                    Stands::Turned => {
                        let (x, y) = (e.origin[0] - cam.origin[0], e.origin[1] - cam.origin[1]);
                        y.atan2(x) * 180.0 / std::f32::consts::PI
                    }
                    Stands::Own => e.angles[1],
                };
                angles = if e.stands == Stands::Facing {
                    [-cam.angles[0], yaw, cam.angles[2]]
                } else {
                    [0.0, yaw, 0.0]
                };
            }
            let mvp = mul(&self.eye, &placed(e, angles));
            if !m.sprite && !e.in_hand && outside(&mvp, m) {
                continue;
            }
            let level = self.light(e);
            let shade = match self.look.model_shade {
                // from (1, 0, 1) in the world, as in ezQuake
                s @ (Shade::Smooth | Shade::Facets) if e.shaded && !e.full_light && !m.sprite => {
                    let (sin, cos) = (e.angles[1] * std::f32::consts::PI / 180.0).sin_cos();
                    let reach = if s == Shade::Facets {
                        std::f32::consts::SQRT_2
                    } else {
                        std::f32::consts::FRAC_1_SQRT_2
                    };
                    [cos * reach, -sin * reach]
                }
                _ => [0.0; 2],
            };
            let kind = if m.sprite {
                3.0
            } else if see_through {
                -e.alpha
            } else {
                0.0
            };
            let push = &mut self.push;
            push.set(0, mvp);
            push.set(Push::SIZE, m.skin_size);
            push.set(Push::LIT, [e.glow.clamp(0.0, 1.0) - 1.0]);
            push.set(Push::AMBIENT, [level[0]]);
            push.set(Push::KIND, [kind]);
            push.set(Push::LERP, [e.lerp]);
            push.set(Push::SHADE, shade);
            push.set(Push::TINT, level.map(|l| l - level[0]));
            push.send(d)?;
            // without culling the inside of a model shows where the near plane cuts it: the weapon of the view
            d.cull(if m.sprite { Cull::None } else { BACK });
            d.bind(0, &skin.bindings)?;
            self.model_buffers(d, m, e)?;
            if e.in_hand {
                d.viewport(part, 0.0, 0.3)?;
            }
            if !e.hull {
                d.draw_indexed(0, m.count, 0, 0..1)?;
            }
            let shell = e.shell.map(|color| {
                // 2 pixels at 1080 lines
                let times = match (e.in_hand, e.hull) {
                    (true, _) => 3.0,
                    (_, true) => 1.7321,
                    _ => 1.0,
                };
                (color, part.height as f32 / 540.0 * times)
            });
            let wide = self.look.model_outline;
            let outline = e.outline.filter(|_| wide > 0.0 && !e.in_hand);
            let line = shell.or(outline.map(|color| (color, wide)));
            if let (Some((color, wide)), false, false) = (line, see_through, m.sprite) {
                // its far side, a little larger, in one color
                self.push.set(Push::KIND, [8.0]);
                self.push.set(Push::SHADE, [0.0; 2]);
                self.push
                    .set(Push::AMBIENT, [wide * pixel / e.size.max(0.01)]);
                self.push.set(Push::TINT, paint(color, self.look.gamma));
                // many weapons in hand have no far side: all of it instead, a little deeper than the weapon
                d.cull(if e.in_hand { Cull::None } else { FRONT });
                if e.in_hand {
                    d.viewport(part, 0.0, 0.33)?;
                }
                self.push.send(d)?;
                d.draw_indexed(0, m.count, 0, 0..1)?;
            }
            if e.in_hand {
                d.viewport(part, 0.0, 1.0)?;
            }
        }
        Ok(())
    }

    /// After all that is solid, so that no hidden pixel of it is worked out.
    fn sky(&mut self, d: &mut Drawing<'_>) -> Result<()> {
        let (pipeline, sky, boxed) = match (&self.r.boxed, &self.r.clouds) {
            (Some(sky), _) => (&self.p.boxed, sky, true),
            (None, Some(sky)) => (&self.p.clouds, sky, false),
            (None, None) => return Ok(()),
        };
        set(d, pipeline, DepthTest::Write)?;
        d.cull(Cull::None);
        d.bind(1, &sky.bindings)?;
        self.push.set(Push::KIND, [2.0]); // an outline leaves world.vert in the mode for edges
        self.push.set(Push::LERP, [0.0]);
        self.parts(
            |s, d, part, mvp, _| {
                let world = &s.world.world;
                s.push.set(0, *mvp);
                for b in &world.batches[world.parts[part].clone()] {
                    if !s.elsewhere(b) {
                        continue;
                    }
                    if !boxed {
                        let tone = dyed(world.surfaces[b.surface].tones.tone, s.look.dyes[4]);
                        s.push.0[Push::SIZE..Push::SIZE + 4].copy_from_slice(&tone);
                    }
                    s.push.send(d)?;
                    d.draw_indexed(b.first, b.count, 0, 0..1)?;
                }
                Ok(())
            },
            d,
        )?;
        d.bind(1, &self.world.lightmap)?;
        set(d, &self.p.plain, DepthTest::Write)
    }
}

fn world_vertices() -> [VertexBuffer; 2] {
    let corner = |parts| VertexBuffer {
        stride: VERTEX as u32,
        per_instance: false,
        parts,
    };
    let (two, three) = (vk::Format::R32G32_SFLOAT, vk::Format::R32G32B32_SFLOAT);
    [
        corner(vec![(0, three, 0), (1, two, 12), (2, two, 20)]),
        corner(vec![(3, three, 0)]),
    ]
}
