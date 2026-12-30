//! What is on the GPU, and the recording of a frame.
#![allow(unsafe_code)]

use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use ash::vk;
use qwcore::client::camera::{Camera, FAR, Mat4, NEAR, axes, mul, placed};
use qwcore::client::effects::Piece;
use qwcore::client::finish::MOST_SHADOWS;
use qwcore::client::look::{Dyed, Look};
use qwcore::client::scene::{Light, Line};
use qwcore::world::bsp::{Vertex, World};
use qwcore::world::lightmap::Atlas;
use qwcore::world::mdl;
use qwcore::world::sky::{Tones, dyed, tones};
use qwcore::world::texture::{Animation, Palette, Surface, animations, picture, rgba, surface};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::fx::{Ring, Seen};
use crate::gpu::{
    Buffer, During, Gpu, Image, Store, Uploads, image_copy, part_copy, settle, turn, write_picture,
};
use crate::pipeline::{Kind, Pipelines, Push, STAGES, Style, corner_bytes, vertex_bytes};
use crate::post::Wanted;
use crate::skies::{Box6, Skies};
use crate::target::{Canvas, FRAMES, Next, Shape, Target};
use crate::{Draw, Error, Frame, ModelId, Mood, PictureId, Skin, SkinId, What};

/// `Lights` of `world.frag`: four vectors, then three lists.
const MAX_LIGHTS: usize = 32;
const LIGHTS_SIZE: usize = (4 + 3 * MAX_LIGHTS) * 16;
const MAX_PARTICLES: usize = 4096;
const MAX_CORNERS: usize = 65536;
/// Bytes of changed pictures that go with one frame. More than that waits for the GPU.
const MAX_PATCHES: usize = 1 << 20;
/// GLQuake stops the light of a model here (192 of 128).
const LIGHTEST: f32 = 1.5;
/// Of the depth: what is held in the hand goes before the rest (`R_DrawViewModel`).
const HAND: f32 = 0.3;

struct Batch {
    indices: Range<u32>,
    texture: usize,
    lit: bool,
}

struct Texture {
    set: vk::DescriptorSet,
    /// What the coordinates of the map count.
    size: [f32; 2],
    kind: f32,
    dyed: Option<Dyed>,
    /// Of a sky: what its clouds with volume are coloured by.
    tones: Option<Tones>,
}

/// The edges of the map as lines: both ends of each at its four corners, and those of each model in the indices.
struct Edges {
    ends: [Buffer; 2],
    indices: Buffer,
    models: Vec<Range<u32>>,
}

/// How a picture of the map is read: the sampler changes with the options.
#[derive(Clone, Copy)]
enum Read {
    Repeat,
    Walls,
    Light,
}

impl Read {
    fn of(self, p: &Pipelines) -> vk::Sampler {
        match self {
            Read::Repeat => p.repeat,
            Read::Walls => p.walls,
            Read::Light => p.light,
        }
    }
}

/// One of the overlay.
struct Picture {
    set: vk::DescriptorSet,
    image: Image,
    size: [u32; 2],
}

struct Model {
    vertices: Buffer,
    indices: Buffer,
    index_count: u32,
    pose_size: u32,
    poses: u32,
    skins: Vec<vk::DescriptorSet>,
    skin_size: [f32; 2],
}

/// The map and all that came with it.
struct Loaded {
    vertices: Buffer,
    indices: Buffer,
    batches: Vec<Batch>,
    /// Of each model of the map, in `batches`.
    models: Vec<Range<usize>>,
    /// Those of the map, then the palette in a row and the one for what is missing.
    textures: Vec<Texture>,
    animations: Vec<Animation>,
    palette: usize,
    light: Image,
    light_set: vk::DescriptorSet,
    atlas: [u32; 2],
    /// A place for each frame to send the light that changes.
    light_staging: Buffer,
    edges: Option<Edges>,
}

/// What a frame needs for itself while it is on its way.
struct Flight {
    commands: vk::CommandBuffer,
    over: vk::Fence,
    ready: vk::Semaphore,
    lights: vk::DescriptorSet,
}

pub struct Renderer {
    // in the order they go; the device is last
    target: Option<Target>,
    /// `None`: to be made for the target and the look.
    canvas: Option<Canvas>,
    flights: Vec<Flight>,
    pipelines: Pipelines,
    /// Lives as long as the renderer.
    own: Store,
    pictures: Vec<Picture>,
    /// New pixels for them: which, where (x, y, width, height) and what.
    patches: Vec<(usize, [u32; 4], Vec<u8>)>,
    patch_staging: Buffer,
    lights: Buffer,
    particles: Buffer,
    corners: Buffer,
    /// Goes with each map.
    store: Store,
    loaded: Option<Loaded>,
    models: Vec<Model>,
    skins: Vec<vk::DescriptorSet>,
    /// All the pictures of `store`, for when the samplers change.
    sampled: Vec<(vk::DescriptorSet, vk::ImageView, Read)>,
    uploads: Uploads,
    /// Rows of the lightmap to send with the next frame.
    light_rows: Option<(u32, Vec<u8>)>,
    size: [u32; 2],
    wants_shot: bool,
    shot: Option<([u32; 2], Vec<u8>)>,
    vsync: bool,
    stale: bool,
    look: Look,
    /// What `pipelines` are made for.
    style: Style,
    /// What `canvas` is made for.
    shape: Option<Shape>,
    mood: Mood,
    ring: Ring,
    skies: Skies,
    count: usize,
    gpu: Gpu,
    /// The surface of the GPU is of it.
    _window: Option<Arc<dyn Any>>,
}

/// All the levels of a picture, each the mean of the one before.
fn levels(mut size: [u32; 2], base: Vec<u8>) -> Vec<Vec<u8>> {
    let mut all = vec![base];
    while size[0] > 1 || size[1] > 1 {
        let next = size.map(|n| (n / 2).max(1));
        let from = &all[all.len() - 1];
        let texel = |x: u32, y: u32, k: usize| {
            let (x, y) = (x.min(size[0] - 1), y.min(size[1] - 1));
            u32::from(from[(y * size[0] + x) as usize * 4 + k])
        };
        let mut out = Vec::with_capacity((next[0] * next[1] * 4) as usize);
        for y in 0..next[1] {
            for x in 0..next[0] {
                for k in 0..4 {
                    let two = |y| texel(2 * x, y, k) + texel(2 * x + 1, y, k);
                    out.push(((two(2 * y) + two(2 * y + 1) + 2) / 4) as u8);
                }
            }
        }
        all.push(out);
        size = next;
    }
    all
}

fn style(gpu: &Gpu, look: &Look) -> Style {
    Style {
        samples: gpu.samples(look.msaa),
        anisotropy: look.anisotropy.max(1),
        level: look.texture_level,
        hot: look.finish.after.bloom,
        squares: look.finish.squares,
    }
}

fn shape(look: &Look, style: Style) -> Shape {
    let after = look.finish.after;
    Shape {
        scale: look.render_scale,
        samples: style.samples,
        effects: look.particles == 2,
        after: Wanted {
            bloom: after.bloom,
            fxaa: after.fxaa,
            fsr: after.fsr > 0 && look.render_scale < 100,
        },
    }
}

/// `r_bloom_scale` as the shaders take it.
fn bloom(look: &Look) -> f32 {
    let after = look.finish.after;
    if after.bloom {
        0.55 * after.bloom_scale
    } else {
        0.0
    }
}

/// Each line as a strip of its own, that the shader makes wide.
fn edges(
    gpu: &Gpu,
    store: &mut Store,
    uploads: &mut Uploads,
    creases: &[Vec<[[f32; 3]; 2]>],
) -> Result<Option<Edges>, Error> {
    let (mut near, mut far, mut indices, mut models) = (vec![], vec![], vec![], vec![]);
    for lines in creases {
        let start = indices.len() as u32;
        for &[a, b] in lines {
            let first = near.len() as u32;
            for (at, other, side) in [(a, b, 1.0), (a, b, -1.0), (b, a, -1.0), (b, a, 1.0)] {
                let end = |at| Vertex {
                    at,
                    texel: [side, 0.0],
                    ..Default::default()
                };
                near.push(end(at));
                far.push(end(other));
            }
            indices.extend([0, 1, 2, 2, 1, 3].map(|i| first + i));
        }
        models.push(start..indices.len() as u32);
    }
    if indices.is_empty() {
        return Ok(None);
    }
    let vertex = vk::BufferUsageFlags::VERTEX_BUFFER;
    let index = vk::BufferUsageFlags::INDEX_BUFFER;
    Ok(Some(Edges {
        ends: [
            upload_buffer(gpu, store, uploads, vertex_bytes(&near), vertex)?,
            upload_buffer(gpu, store, uploads, vertex_bytes(&far), vertex)?,
        ],
        indices: upload_buffer(gpu, store, uploads, &index_bytes(&indices), index)?,
        models,
    }))
}

fn upload_picture(
    gpu: &Gpu,
    store: &mut Store,
    uploads: &mut Uploads,
    size: [u32; 2],
    levels: &[Vec<u8>],
    sampler: vk::Sampler,
) -> Result<Picture, Error> {
    let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
    let format = vk::Format::R8G8B8A8_UNORM;
    let image = store.image(gpu, size, levels.len() as u32, format, usage)?;
    uploads.image(image, size, levels);
    let set = store.picture_set(gpu, image.view, sampler)?;
    Ok(Picture { set, image, size })
}

/// A buffer that only the GPU reads.
fn upload_buffer(
    gpu: &Gpu,
    store: &mut Store,
    uploads: &mut Uploads,
    bytes: &[u8],
    usage: vk::BufferUsageFlags,
) -> Result<Buffer, Error> {
    let buffer = store.buffer(gpu, bytes.len() as u64, usage, false)?;
    uploads.buffer(buffer, bytes);
    Ok(buffer)
}

fn index_bytes(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|i| i.to_ne_bytes()).collect()
}

/// A grey chequer, for a texture that the map does not have.
fn missing() -> Vec<u8> {
    let texel = |i: usize| {
        if (i / 8 + i).is_multiple_of(2) {
            90
        } else {
            120
        }
    };
    (0..64)
        .flat_map(|i| [texel(i), texel(i), texel(i), 0])
        .collect()
}

impl Renderer {
    /// On a window, which stays open while the renderer lives.
    pub fn new<W: HasDisplayHandle + HasWindowHandle + 'static>(
        window: Arc<W>,
        size: [u32; 2],
        vsync: bool,
    ) -> Result<Renderer, Error> {
        let handles = window.display_handle().and_then(|display| {
            let window = window.window_handle()?;
            Ok((display.as_raw(), window.as_raw()))
        });
        let gpu = Gpu::new(Some(handles.map_err(|e| Error::NoVulkan(e.to_string()))?))?;
        let target = Target::window(&gpu, size, vsync, None)?;
        let mut r = Renderer::with(gpu, target, size, vsync)?;
        r._window = Some(window);
        Ok(r)
    }

    /// Without a window: [`Renderer::pixels`] has the picture.
    pub fn offscreen(size: [u32; 2]) -> Result<Renderer, Error> {
        let gpu = Gpu::new(None)?;
        let target = Target::offscreen(&gpu, size)?;
        Renderer::with(gpu, Some(target), size, false)
    }

    fn with(
        gpu: Gpu,
        mut target: Option<Target>,
        size: [u32; 2],
        vsync: bool,
    ) -> Result<Renderer, Error> {
        // a window that starts without a size: the format that nearly all of them have
        let format = vk::Format::B8G8R8A8_UNORM;
        let format = target.as_ref().map_or(format, |t| t.format);
        let look = Look::default();
        let style = style(&gpu, &look);
        let pipelines = match Pipelines::new(&gpu, format, style) {
            Ok(pipelines) => pipelines,
            Err(e) => {
                if let Some(t) = &mut target {
                    t.destroy(&gpu);
                }
                return Err(e);
            }
        };
        let mut r = Renderer {
            target,
            canvas: None,
            flights: Vec::new(),
            pipelines,
            own: Store::default(),
            pictures: Vec::new(),
            patches: Vec::new(),
            patch_staging: Buffer::NONE,
            lights: Buffer::NONE,
            particles: Buffer::NONE,
            corners: Buffer::NONE,
            store: Store::default(),
            loaded: None,
            models: Vec::new(),
            skins: Vec::new(),
            sampled: Vec::new(),
            uploads: Uploads::default(),
            light_rows: None,
            size,
            wants_shot: false,
            shot: None,
            vsync,
            stale: false,
            look,
            style,
            shape: None,
            mood: Mood::default(),
            ring: Ring::default(),
            skies: Skies::default(),
            count: 0,
            gpu,
            _window: None,
        };
        r.prepare()?;
        Ok(r)
    }

    fn prepare(&mut self) -> Result<(), Error> {
        let frames = FRAMES as u64;
        let lights = LIGHTS_SIZE as u64;
        // each part begins where the device can bind it: 256 is the most that any asks for
        let part = lights.next_multiple_of(256);
        let vertices = vk::BufferUsageFlags::VERTEX_BUFFER;
        let gpu = &self.gpu;
        let uniform = vk::BufferUsageFlags::UNIFORM_BUFFER;
        self.lights = self.own.buffer(gpu, part * frames, uniform, true)?;
        let size = (MAX_PARTICLES * 6 * size_of::<Vertex>()) as u64;
        self.particles = self.own.buffer(gpu, size * frames, vertices, true)?;
        let size = (MAX_CORNERS * size_of::<crate::Corner>()) as u64;
        self.corners = self.own.buffer(gpu, size * frames, vertices, true)?;
        let (size, usage) = (MAX_PATCHES as u64, vk::BufferUsageFlags::TRANSFER_SRC);
        self.patch_staging = self.own.buffer(gpu, size * frames, usage, true)?;
        for i in 0..frames {
            let lights = self.own.uniform_set(gpu, self.lights, part * i, lights)?;
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(gpu.commands)
                .command_buffer_count(1);
            // the first wait for it returns at once
            let over = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
            // SAFETY: the pool is alive; all three are destroyed with the renderer.
            let flight = unsafe {
                Flight {
                    commands: gpu
                        .device
                        .allocate_command_buffers(&info)
                        .during("a command buffer")?[0],
                    over: gpu.device.create_fence(&over, None).during("a fence")?,
                    ready: gpu
                        .device
                        .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                        .during("a semaphore")?,
                    lights,
                }
            };
            self.flights.push(flight);
        }
        Ok(())
    }

    /// The name of the graphics card.
    pub fn gpu(&self) -> &str {
        &self.gpu.name
    }

    pub fn size(&self) -> [u32; 2] {
        self.target.as_ref().map_or(self.size, |t| t.size)
    }

    /// The window has another size.
    pub fn resize(&mut self, size: [u32; 2]) {
        self.stale |= size != self.size;
        self.size = size;
    }

    /// How the world is drawn from the next frame on. Of [`Look`] this is what the renderer does by itself; what stands in the
    /// world and the gamma come with each [`Frame`].
    pub fn set_look(&mut self, look: &Look) {
        if self.look != *look {
            self.look = look.clone();
        }
    }

    /// Other pipelines, samplers and pictures to draw on, when the look asks for them.
    fn restyle(&mut self) -> Result<(), Error> {
        let style = style(&self.gpu, &self.look);
        let shape = shape(&self.look, style);
        let Some(target) = &self.target else {
            return Ok(());
        };
        if style != self.style {
            self.gpu.wait();
            let made = Pipelines::new(&self.gpu, target.format, style)?;
            std::mem::replace(&mut self.pipelines, made).destroy(&self.gpu);
            self.style = style;
            self.shape = None;
            self.skies.restyle(&self.gpu, &self.pipelines);
            for &(set, view, read) in &self.sampled {
                write_picture(&self.gpu, set, view, read.of(&self.pipelines));
            }
            for p in &self.pictures {
                write_picture(&self.gpu, p.set, p.image.view, self.pipelines.exact);
            }
        }
        for (wanted, kind) in [
            (shape.effects, Kind::Effects),
            (shape.after.bloom, Kind::Shrink),
            (shape.after.bloom, Kind::Spread),
            (shape.after.bloom, Kind::Composite),
            (shape.after.fxaa, Kind::Smooth),
            (shape.after.fsr, Kind::Enlarge),
            (self.look.finish.xray, Kind::Behind),
            (self.skies.boxed().is_some(), Kind::Boxed),
            (self.skies.clouds().is_some(), Kind::Clouds),
        ] {
            if wanted {
                self.pipelines.need(&self.gpu, kind)?;
            }
        }
        if self.shape != Some(shape) || self.canvas.is_none() {
            self.gpu.wait();
            if let Some(mut old) = self.canvas.take() {
                old.destroy(&self.gpu);
            }
            let made = Canvas::new(&self.gpu, target, shape, &self.pipelines)?;
            (self.canvas, self.shape) = (Some(made), Some(shape));
        }
        Ok(())
    }

    /// The pieces of effects that begin now, on their clock. `clear`: those that are there go first.
    pub fn add_effects(&mut self, new: &[Piece], clock: f32, clear: bool) -> Result<(), Error> {
        self.ring.add(&self.gpu, &mut self.own, new, clock, clear)
    }

    /// From the next frame on.
    pub fn set_mood(&mut self, mood: Mood) {
        self.mood = mood;
    }

    /// Six pictures in place of the sky of the map, or that again.
    pub fn set_sky(&mut self, sky: Option<Box6>) -> Result<(), Error> {
        let (gpu, p, uploads) = (&self.gpu, &self.pipelines, &mut self.uploads);
        self.skies.set_box(gpu, p, uploads, sky, levels)
    }

    /// For the overlay: red, green, blue (already multiplied) and opacity.
    pub fn add_picture(&mut self, size: [u32; 2], rgba: Vec<u8>) -> Result<PictureId, Error> {
        let made = upload_picture(
            &self.gpu,
            &mut self.own,
            &mut self.uploads,
            size,
            &[rgba],
            self.pipelines.exact,
        )?;
        self.pictures.push(made);
        Ok(PictureId(self.pictures.len() - 1))
    }

    /// Other pixels in a part of a picture (x, y, width, height), from the next frame on. A part that does not fit in the
    /// picture, or has not four bytes for each pixel, changes nothing.
    pub fn update_picture(&mut self, picture: PictureId, rect: [u32; 4], rgba: &[u8]) {
        let Some(p) = self.pictures.get(picture.0) else {
            return;
        };
        let [x, y, w, h] = rect.map(u64::from);
        let inside = x + w <= u64::from(p.size[0]) && y + h <= u64::from(p.size[1]);
        if inside && w * h > 0 && rgba.len() as u64 == w * h * 4 {
            self.patches.push((picture.0, rect, rgba.to_vec()));
        }
    }

    /// Those that do not go together with the next frame: at once, and the GPU stops for them.
    fn patch_many(&mut self) -> Result<(), Error> {
        let all: usize = self.patches.iter().map(|p| p.2.len()).sum();
        if all <= MAX_PATCHES {
            return Ok(());
        }
        let mut store = Store::default();
        let usage = vk::BufferUsageFlags::TRANSFER_SRC;
        let made = store.buffer(&self.gpu, all as u64, usage, true);
        let done = made.and_then(|staging| self.gpu.run(|cmd| self.patch(cmd, staging, 0)));
        self.gpu.wait();
        store.destroy(&self.gpu);
        self.patches.clear();
        done
    }

    /// Writes the new pixels to `staging`, from `at` on, and records their copy.
    fn patch(&self, cmd: vk::CommandBuffer, staging: Buffer, mut at: u64) {
        use vk::ImageLayout as Layout;
        let (read, write) = (
            Layout::SHADER_READ_ONLY_OPTIMAL,
            Layout::TRANSFER_DST_OPTIMAL,
        );
        let color = vk::ImageAspectFlags::COLOR;
        for (which, rect, bytes) in &self.patches {
            let image = self.pictures[*which].image.image;
            staging.write(at, bytes);
            turn(&self.gpu, cmd, image, color, read, write);
            // SAFETY: the part is within the image, as `update_picture` saw, and the caller has room for the bytes.
            unsafe {
                let copy = [part_copy(at, *rect)];
                let device = &self.gpu.device;
                device.cmd_copy_buffer_to_image(cmd, staging.buffer, image, write, &copy);
            }
            turn(&self.gpu, cmd, image, color, write, read);
            at += bytes.len() as u64;
        }
    }

    /// Lets go of the last map with its models and skins, and takes another. `world` must have its places in `atlas`.
    pub fn load_world(
        &mut self,
        world: &World,
        atlas: &Atlas,
        palette: &Palette,
    ) -> Result<(), Error> {
        self.gpu.wait();
        // those that wait for the next frame may be of the old map
        self.uploads.flush(&self.gpu)?;
        self.loaded = None;
        self.models.clear();
        self.skins.clear();
        self.sampled.clear();
        self.light_rows = None;
        self.store.destroy(&self.gpu);

        let mut textures = Vec::new();
        for t in &world.textures {
            let given = picture(t, palette);
            let (size, base) = given.map_or(([8; 2], missing()), |p| ([t.width, t.height], p));
            let kind = surface(&t.name);
            // the sky keeps its clouds
            let read = if kind == Surface::Sky {
                Read::Repeat
            } else {
                Read::Walls
            };
            textures.push(Texture {
                set: self.map_picture(size, base, read)?,
                dyed: Dyed::of(&t.name),
                tones: (kind == Surface::Sky).then(|| tones(t, palette)).flatten(),
                size: [t.width, t.height].map(|n| if n == 0 { 64.0 } else { n as f32 }),
                kind: match kind {
                    Surface::Wall => 0.0,
                    Surface::Holed => 0.25,
                    Surface::Liquid => 1.0,
                    Surface::Sky => 2.0,
                },
            });
        }
        let row: Vec<u8> = (0..=255).collect();
        let others = [
            ([256, 1], rgba(&row, palette), [256.0, 1.0]),
            ([8, 8], missing(), [64.0; 2]),
        ];
        for (size, base, count) in others {
            textures.push(Texture {
                set: self.map_picture(size, base, Read::Repeat)?,
                size: count,
                kind: 0.0,
                dyed: None,
                tones: None,
            });
        }
        let last = textures.len() - 1;

        // each texture of a model at once, with and without light
        let (mut indices, mut batches, mut models) = (Vec::new(), Vec::new(), Vec::new());
        for faces in &world.models {
            let mut groups: BTreeMap<(usize, bool), Vec<u32>> = BTreeMap::new();
            for f in &world.faces[faces.clone()] {
                let key = (f.texture.unwrap_or(last), f.lightmap[0] > 0);
                let own = f.indices.start as usize..f.indices.end as usize;
                let group = groups.entry(key).or_default();
                group.extend(&world.indices[own]);
            }
            let first = batches.len();
            for ((texture, lit), own) in groups {
                let start = indices.len() as u32;
                indices.extend(own);
                batches.push(Batch {
                    indices: start..indices.len() as u32,
                    texture,
                    lit,
                });
            }
            models.push(first..batches.len());
        }
        if indices.is_empty() {
            return Err(Error::EmptyMap);
        }
        let (gpu, store, uploads) = (&self.gpu, &mut self.store, &mut self.uploads);
        let (vertex, index) = (
            vk::BufferUsageFlags::VERTEX_BUFFER,
            vk::BufferUsageFlags::INDEX_BUFFER,
        );
        let vertices = vertex_bytes(&world.vertices);
        let format = if atlas.channels == 4 {
            vk::Format::R8G8B8A8_UNORM
        } else {
            vk::Format::R8_UNORM
        };
        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        let side = [atlas.size; 2];
        let light = store.image(gpu, side, 1, format, usage)?;
        uploads.image(light, side, std::slice::from_ref(&atlas.pixels));
        let light_set = store.picture_set(gpu, light.view, self.pipelines.light)?;
        self.sampled.push((light_set, light.view, Read::Light));
        let all = (atlas.pixels.len() * FRAMES) as u64;
        self.loaded = Some(Loaded {
            vertices: upload_buffer(gpu, store, uploads, vertices, vertex)?,
            indices: upload_buffer(gpu, store, uploads, &index_bytes(&indices), index)?,
            batches,
            models,
            animations: animations(&world.textures),
            palette: last - 1,
            textures,
            light,
            light_set,
            atlas: [atlas.size, atlas.channels as u32],
            light_staging: store.buffer(gpu, all, vk::BufferUsageFlags::TRANSFER_SRC, true)?,
            edges: edges(gpu, store, uploads, &world.extras.creases)?,
        });
        Ok(())
    }

    fn map_picture(
        &mut self,
        size: [u32; 2],
        base: Vec<u8>,
        read: Read,
    ) -> Result<vk::DescriptorSet, Error> {
        let made = upload_picture(
            &self.gpu,
            &mut self.store,
            &mut self.uploads,
            size,
            &levels(size, base),
            read.of(&self.pipelines),
        )?;
        self.sampled.push((made.set, made.image.view, read));
        Ok(made.set)
    }

    /// The rows of the atlas that changed, with the next frame.
    pub fn update_light(&mut self, atlas: &Atlas, mut rows: Range<u32>) {
        let Some(l) = &self.loaded else { return };
        if rows.is_empty() || l.atlas != [atlas.size, atlas.channels as u32] {
            return;
        }
        let row = atlas.size as usize * atlas.channels;
        if let Some((first, bytes)) = &self.light_rows {
            // not sent yet: both together
            let end = first + (bytes.len() / row) as u32;
            rows = rows.start.min(*first)..rows.end.max(end);
        }
        let bytes = &atlas.pixels[rows.start as usize * row..rows.end as usize * row];
        self.light_rows = Some((rows.start, bytes.to_vec()));
    }

    /// `sprite`: turned to the camera, and see-through where it has colour 255.
    pub fn load_model(
        &mut self,
        model: &mdl::Model,
        palette: &Palette,
        sprite: bool,
    ) -> Result<ModelId, Error> {
        let mut skins = Vec::new();
        for skin in &model.skins {
            let mut base = rgba(skin, palette);
            if sprite {
                let there = skin.iter().map(|&c| if c == 255 { 0 } else { 255 });
                for (texel, a) in base.as_chunks_mut::<4>().0.iter_mut().zip(there) {
                    texel[3] = a;
                }
            }
            skins.push(base);
        }
        let size = [model.width, model.height];
        self.load_dressed(model, size, skins, sprite)
    }

    /// With skins of a size of their own (red, green, blue, and how much it shines) in place of those it has. `sprite`:
    /// turned to the camera, and see-through where the last of the four is 0.
    pub fn load_dressed(
        &mut self,
        model: &mdl::Model,
        size: [u32; 2],
        pictures: Vec<Vec<u8>>,
        sprite: bool,
    ) -> Result<ModelId, Error> {
        let mut skins = Vec::new();
        for picture in pictures {
            skins.push(self.map_picture(size, picture, Read::Repeat)?);
        }
        let (gpu, store, uploads) = (&self.gpu, &mut self.store, &mut self.uploads);
        let vertices = vertex_bytes(&model.vertices);
        let indices = index_bytes(&model.indices);
        let vertex = vk::BufferUsageFlags::VERTEX_BUFFER;
        let index = vk::BufferUsageFlags::INDEX_BUFFER;
        self.models.push(Model {
            vertices: upload_buffer(gpu, store, uploads, vertices, vertex)?,
            indices: upload_buffer(gpu, store, uploads, &indices, index)?,
            index_count: model.indices.len() as u32,
            pose_size: model.pose_size as u32,
            poses: if sprite { 0 } else { model.poses() },
            skins,
            skin_size: [model.width, model.height].map(|n| n as f32),
        });
        Ok(ModelId(self.models.len() - 1))
    }

    /// Another skin for models: red, green, blue, and how much it shines. It may have any size.
    pub fn add_skin(&mut self, size: [u32; 2], rgba: Vec<u8>) -> Result<SkinId, Error> {
        let set = self.map_picture(size, rgba, Read::Repeat)?;
        self.skins.push(set);
        Ok(SkinId(self.skins.len() - 1))
    }

    /// The longest side that a picture can have.
    pub fn longest_side(&self) -> u32 {
        self.gpu.longest
    }

    /// Draws and shows a frame. A window without a size shows nothing.
    pub fn draw(&mut self, frame: &Frame<'_>) -> Result<(), Error> {
        if self.look.finish.clouds && !self.look.fast_sky {
            // a picture for a file cannot come out without them
            let wait = self.target.as_ref().is_some_and(|t| t.copy.is_some());
            let (gpu, p) = (&self.gpu, &self.pipelines);
            self.skies.need_clouds(gpu, p, &mut self.uploads, wait)?;
        }
        self.uploads.flush(&self.gpu)?;
        self.patch_many()?;
        if self.stale || self.target.is_none() {
            self.remake()?;
        }
        self.restyle()?;
        let which = self.count % FRAMES;
        self.ring.hold(which);
        let flight = &self.flights[which];
        let (over, ready, cmd) = (flight.over, flight.ready, flight.commands);
        // SAFETY: the fence is of the last frame that used these, which was submitted (or it was made signalled).
        unsafe { self.gpu.device.wait_for_fences(&[over], true, u64::MAX) }
            .during("waiting for a frame")?;
        let (Some(target), Some(canvas)) = (&self.target, &self.canvas) else {
            return Ok(());
        };
        let Next::Image(index) = target.next(&self.gpu, ready)? else {
            self.stale = true;
            return Ok(());
        };
        let begin = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        let device = &self.gpu.device;
        // SAFETY: the frame that used this buffer is over.
        unsafe { device.begin_command_buffer(cmd, &begin) }.during("a frame")?;
        let mut store = Store::default();
        let shot = if std::mem::take(&mut self.wants_shot) && target.copy.is_none() && target.reads
        {
            let bytes = u64::from(target.size[0]) * u64::from(target.size[1]) * 4;
            let usage = vk::BufferUsageFlags::TRANSFER_DST;
            // without memory for it there is no shot, and the game goes on
            store.buffer(&self.gpu, bytes, usage, true).ok()
        } else {
            None
        };
        let to = shot.or(target.copy);
        self.record(cmd, which, index, (target, canvas), to, frame);
        // SAFETY: it is being recorded; the fence was waited for.
        unsafe {
            device.end_command_buffer(cmd).during("a frame")?;
            device.reset_fences(&[over]).during("a frame")?;
        }
        let shown = target.submit(&self.gpu, index, cmd, ready, over);
        if let Some(shot) = shot {
            self.gpu.wait();
            let mut pixels = shot.read();
            if matches!(
                target.format,
                vk::Format::B8G8R8A8_UNORM | vk::Format::B8G8R8A8_SRGB
            ) {
                pixels
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .for_each(|p| p.swap(0, 2));
            }
            self.shot = Some((target.size, pixels));
        }
        store.destroy(&self.gpu);
        self.stale |= !shown?;
        self.light_rows = None;
        self.patches.clear();
        self.count += 1;
        Ok(())
    }

    /// Keeps a copy of the next frame that is drawn, for [`Renderer::take_shot`].
    pub fn want_shot(&mut self) {
        self.wants_shot = true;
    }

    /// Its size, and its pixels as in [`Renderer::pixels`]. `None`: not wanted, or the window does not let it be read.
    pub fn take_shot(&mut self) -> Option<([u32; 2], Vec<u8>)> {
        self.shot.take()
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.stale |= self.vsync != vsync;
        self.vsync = vsync;
    }

    fn remake(&mut self) -> Result<(), Error> {
        if self.target.as_ref().is_some_and(|t| t.copy.is_some()) {
            return Ok(());
        }
        self.gpu.wait();
        if let Some(mut canvas) = self.canvas.take() {
            canvas.destroy(&self.gpu);
        }
        let mut old = self.target.take();
        let made = Target::window(&self.gpu, self.size, self.vsync, old.as_mut());
        if let Some(old) = &mut old {
            old.destroy(&self.gpu);
        }
        self.target = made?;
        self.stale = false;
        Ok(())
    }

    /// The picture without a window, once drawn: rows from the top, four bytes a pixel.
    pub fn pixels(&self) -> Vec<u8> {
        self.gpu.wait();
        let copy = self.target.as_ref().and_then(|t| t.copy);
        copy.map(|c| c.read()).unwrap_or_default()
    }

    fn record(
        &self,
        cmd: vk::CommandBuffer,
        which: usize,
        index: usize,
        (target, canvas): (&Target, &Canvas),
        copy: Option<Buffer>,
        frame: &Frame<'_>,
    ) {
        use vk::ImageLayout as Layout;
        let gpu = &self.gpu;
        if let (Some(l), Some((first, bytes))) = (&self.loaded, &self.light_rows) {
            let at = l.light_staging.size / FRAMES as u64 * which as u64;
            l.light_staging.write(at, bytes);
            let rows = bytes.len() as u32 / (l.atlas[0] * l.atlas[1]);
            let copy = [image_copy(at, [l.atlas[0], rows], 0, *first)];
            let (read, write) = (
                Layout::SHADER_READ_ONLY_OPTIMAL,
                Layout::TRANSFER_DST_OPTIMAL,
            );
            let color = vk::ImageAspectFlags::COLOR;
            turn(gpu, cmd, l.light.image, color, read, write);
            // SAFETY: the rows are within the image, and the bytes within this frame's part of the buffer.
            unsafe {
                let from = l.light_staging.buffer;
                gpu.device
                    .cmd_copy_buffer_to_image(cmd, from, l.light.image, write, &copy);
            }
            turn(gpu, cmd, l.light.image, color, write, read);
        }
        self.patch(cmd, self.patch_staging, (MAX_PATCHES * which) as u64);
        let image = target.image(index);
        let color = vk::ImageAspectFlags::COLOR;
        let drawn = Layout::COLOR_ATTACHMENT_OPTIMAL;
        let whole = Image {
            image,
            view: target.views[index],
        };
        let mut first = true;
        if let (Some(l), Some(camera)) = (&self.loaded, &frame.camera) {
            first = false;
            let to = canvas.own.unwrap_or(whole);
            for image in [Some(to), canvas.many].into_iter().flatten() {
                turn(gpu, cmd, image.image, color, Layout::UNDEFINED, drawn);
            }
            let (aspect, deep) = (
                vk::ImageAspectFlags::DEPTH,
                Layout::DEPTH_ATTACHMENT_OPTIMAL,
            );
            let flat = canvas.flat.filter(|_| canvas.many.is_some());
            for image in [Some(canvas.depth), flat].into_iter().flatten() {
                turn(gpu, cmd, image.image, aspect, Layout::UNDEFINED, deep);
            }
            self.begin(cmd, canvas.size, to.view, Some(canvas), true);
            let pen = Pen {
                r: self,
                cmd,
                size: canvas.size.map(|n| n as f32),
                which,
            };
            pen.depth_up_to(1.0);
            pen.world(l, camera, frame);
            // SAFETY: it began above.
            unsafe { gpu.device.cmd_end_rendering(cmd) };
            if let Some(flat) = canvas.flat.filter(|_| !self.ring.is_empty()) {
                let read = Layout::DEPTH_READ_ONLY_OPTIMAL;
                turn(gpu, cmd, flat.image, aspect, deep, read);
                turn(gpu, cmd, to.image, color, drawn, drawn);
                self.effects(cmd, which, canvas, to, camera);
            }
            let done = self.after(cmd, which, canvas, whole);
            if canvas.own.is_none() || done.is_none() {
                turn(gpu, cmd, image, color, drawn, drawn);
            } else if let Some((own, was)) = done {
                let (read, write) = (Layout::TRANSFER_SRC_OPTIMAL, Layout::TRANSFER_DST_OPTIMAL);
                turn(gpu, cmd, own.image, color, was, read);
                turn(gpu, cmd, image, color, Layout::UNDEFINED, write);
                let layers = vk::ImageSubresourceLayers::default()
                    .aspect_mask(color)
                    .layer_count(1);
                let corners = |[w, h]: [u32; 2]| {
                    let (x, y) = (w as i32, h as i32);
                    [vk::Offset3D::default(), vk::Offset3D { x, y, z: 1 }]
                };
                let part = [vk::ImageBlit::default()
                    .src_subresource(layers)
                    .src_offsets(corners(canvas.size))
                    .dst_subresource(layers)
                    .dst_offsets(corners(target.size))];
                // a smaller picture shows its pixels, a larger one is made smooth
                let filter = if canvas.size[0] > target.size[0] {
                    vk::Filter::LINEAR
                } else {
                    vk::Filter::NEAREST
                };
                // SAFETY: both images are whole, in these layouts, and were made for being copied.
                unsafe {
                    gpu.device
                        .cmd_blit_image(cmd, own.image, read, image, write, &part, filter);
                }
                turn(gpu, cmd, image, color, write, drawn);
            }
        }
        if first {
            turn(gpu, cmd, image, color, Layout::UNDEFINED, drawn);
        }
        if first || !frame.overlay.corners.is_empty() {
            self.begin(cmd, target.size, whole.view, None, first);
            let pen = Pen {
                r: self,
                cmd,
                size: target.size.map(|n| n as f32),
                which,
            };
            pen.depth_up_to(1.0);
            pen.overlay(frame);
            // SAFETY: it began above.
            unsafe { gpu.device.cmd_end_rendering(cmd) };
        }
        let mut last = drawn;
        if let Some(copy) = &copy {
            let read = Layout::TRANSFER_SRC_OPTIMAL;
            turn(gpu, cmd, image, color, drawn, read);
            let whole = [image_copy(0, target.size, 0, 0)];
            settle(gpu, cmd);
            // SAFETY: the buffer was made with room for the whole image.
            unsafe {
                gpu.device
                    .cmd_copy_image_to_buffer(cmd, image, read, copy.buffer, &whole);
            }
            settle(gpu, cmd);
            last = read;
        }
        if target.copy.is_none() {
            turn(gpu, cmd, image, color, last, Layout::PRESENT_SRC_KHR);
        }
    }

    /// The pieces of the effects, over the world and hidden by it, with one sample for each pixel.
    fn effects(
        &self,
        cmd: vk::CommandBuffer,
        which: usize,
        canvas: &Canvas,
        to: Image,
        camera: &Camera,
    ) {
        let (Some(flat), Some(pieces)) = (canvas.flat, self.ring.buffer()) else {
            return;
        };
        let Some(pipeline) = self.pipelines.get(Kind::Effects) else {
            return;
        };
        let color = [vk::RenderingAttachmentInfo::default()
            .image_view(to.view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)];
        let depth = vk::RenderingAttachmentInfo::default()
            .image_view(flat.view)
            .image_layout(vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::NONE);
        self.render(cmd, canvas.size, &color, Some(&depth));
        let pen = Pen {
            r: self,
            cmd,
            size: canvas.size.map(|n| n as f32),
            which,
        };
        pen.depth_up_to(1.0);
        pen.pipeline(pipeline);
        pen.cull(vk::CullModeFlags::NONE);
        pen.set(0, canvas.flat_set);
        let [_, right, up] = axes(camera.angles);
        let water = self.look.water_alpha;
        let matrix = camera.matrix(pen.size[0] / pen.size[1]);
        // the numbers of `Camera::matrix`: the depth of a point is the first plus the second by its distance
        let (near, far) = (NEAR, FAR);
        let seen = Seen {
            right,
            clock: self.ring.clock(),
            up,
            wet: f32::from(u8::from(self.mood.wet)),
            eye: camera.origin,
            depth: [far / (far - near), -near * far / (far - near)],
            boost: 1.0 + 0.7 * (bloom(&self.look) / 0.55).min(1.0),
            pixel: (camera.fov / 2.0).to_radians().tan() / pen.size[0],
            through: if water < 1.0 && !self.look.fast_turb {
                1.0 - water
            } else {
                1.0
            },
        };
        pen.push(&seen.bytes(&matrix));
        // SAFETY: the parts are within the buffer, which has a piece for each instance; the pass began above.
        unsafe {
            let device = &self.gpu.device;
            device.cmd_bind_vertex_buffers(cmd, 0, &[pieces.buffer], &[0]);
            for (first, count) in self.ring.parts() {
                if count > 0 {
                    device.cmd_draw(cmd, 6, count, 0, first);
                }
            }
            device.cmd_end_rendering(cmd);
        }
    }

    /// The steps from the picture of the world to the target. Returns the picture that is still to be copied there, and its
    /// layout.
    fn after(
        &self,
        cmd: vk::CommandBuffer,
        which: usize,
        canvas: &Canvas,
        target: Image,
    ) -> Option<(Image, vk::ImageLayout)> {
        let (gpu, color) = (&self.gpu, vk::ImageAspectFlags::COLOR);
        let drawn = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let own = canvas.own?;
        if canvas.after.steps.is_empty() {
            return Some((own, drawn));
        }
        turn(gpu, cmd, own.image, color, drawn, read);
        for step in &canvas.after.steps {
            let to = step.to.unwrap_or(target);
            let from = if step.over {
                read
            } else {
                vk::ImageLayout::UNDEFINED
            };
            turn(gpu, cmd, to.image, color, from, drawn);
            let color_to = [vk::RenderingAttachmentInfo::default()
                .image_view(to.view)
                .image_layout(drawn)
                .load_op(if step.over {
                    vk::AttachmentLoadOp::LOAD
                } else {
                    vk::AttachmentLoadOp::DONT_CARE
                })
                .store_op(vk::AttachmentStoreOp::STORE)];
            self.render(cmd, step.size, &color_to, None);
            let pen = Pen {
                r: self,
                cmd,
                size: step.size.map(|n| n as f32),
                which,
            };
            if let Some(pipeline) = self.pipelines.get(step.kind) {
                let mut push = step.push;
                if step.kind == Kind::Composite {
                    // the rest is the weight of the half-size level, which is not there
                    push.strength = bloom(&self.look) * 1.14;
                }
                pen.depth_up_to(1.0);
                pen.pipeline(pipeline);
                pen.cull(vk::CullModeFlags::NONE);
                pen.set(0, step.sets[0]);
                pen.set(1, step.sets[1]);
                pen.push(&push.bytes());
                pen.corners(0..3);
            }
            // SAFETY: it began above.
            unsafe { gpu.device.cmd_end_rendering(cmd) };
            if step.to.is_some() {
                turn(gpu, cmd, to.image, color, drawn, read);
            }
        }
        canvas.after.left.map(|left| (left, read))
    }

    fn render(
        &self,
        cmd: vk::CommandBuffer,
        [width, height]: [u32; 2],
        color: &[vk::RenderingAttachmentInfo<'_>],
        depth: Option<&vk::RenderingAttachmentInfo<'_>>,
    ) {
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: vk::Extent2D { width, height },
        };
        let mut info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(color);
        if let Some(depth) = depth {
            info = info.depth_attachment(depth);
        }
        // SAFETY: the images are in the layouts that the attachments say, and alive until the frame is over.
        unsafe {
            self.gpu.device.cmd_begin_rendering(cmd, &info);
            self.gpu.device.cmd_set_scissor(cmd, 0, &[area]);
        }
    }

    /// Begins to draw into `to`: the world on a canvas, or what lies over it.
    fn begin(
        &self,
        cmd: vk::CommandBuffer,
        size: [u32; 2],
        to: vk::ImageView,
        canvas: Option<&Canvas>,
        clear: bool,
    ) {
        let drawn = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let black = vk::ClearValue {
            color: vk::ClearColorValue {
                float32: [0.0, 0.0, 0.0, 1.0],
            },
        };
        let far = vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 1.0,
                stencil: 0,
            },
        };
        let load = if clear {
            vk::AttachmentLoadOp::CLEAR
        } else {
            vk::AttachmentLoadOp::LOAD
        };
        let mut color = vk::RenderingAttachmentInfo::default()
            .image_view(to)
            .image_layout(drawn)
            .load_op(load)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(black);
        if let Some(many) = canvas.and_then(|c| c.many) {
            color = color
                .image_view(many.view)
                .store_op(vk::AttachmentStoreOp::DONT_CARE)
                .resolve_mode(vk::ResolveModeFlags::AVERAGE)
                .resolve_image_view(to)
                .resolve_image_layout(drawn);
        }
        let colors = [color];
        let depth = canvas.map(|canvas| {
            let deep = vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL;
            let depth = vk::RenderingAttachmentInfo::default()
                .image_view(canvas.depth.view)
                .image_layout(deep)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::DONT_CARE)
                .clear_value(far);
            match (canvas.flat, canvas.many) {
                (Some(flat), Some(_)) => depth
                    .resolve_mode(vk::ResolveModeFlags::SAMPLE_ZERO)
                    .resolve_image_view(flat.view)
                    .resolve_image_layout(deep),
                (Some(_), None) => depth.store_op(vk::AttachmentStoreOp::STORE),
                (None, _) => depth,
            }
        });
        self.render(cmd, size, &colors, depth.as_ref());
    }

    /// `Lights` of `world.frag`. Returns how many there are.
    fn write_lights(&self, which: usize, frame: &Frame<'_>) -> usize {
        let count = frame.lights.len().min(MAX_LIGHTS);
        let mut all = [[0.0f32; 4]; LIGHTS_SIZE / 16];
        let (look, mood) = (&self.look, &self.mood);
        let finish = &look.finish;
        let hot = bloom(look);
        // with the bloom what shines goes above 1, and a wall takes no more light than this
        let shine = 0.8 * (hot / 0.55).min(1.0);
        let most = if hot > 0.0 { 1.6 } else { 0.0 };
        all[0] = [count as f32, frame.gamma, shine, most];
        all[1] = [frame.contrast, finish.map_light, 0.0, 0.0];
        if let Some(fog) = mood.fog {
            let (first, last) = match fog.model {
                0 => (fog.start, fog.end.max(1.0)),
                1 => (fog.density, -1.0),
                _ => (fog.density, -2.0),
            };
            (all[1][2], all[1][3]) = (first, last);
            let [r, g, b] = fog.color.map(|v| (f32::from(v) / 255.0).powf(frame.gamma));
            all[2] = [r, g, b, fog.sky];
        }
        let shadows = &mood.shadows[..mood.shadows.len().min(MOST_SHADOWS)];
        let caustics = if look.fast_turb { 0.0 } else { finish.caustics };
        all[3] = [shadows.len() as f32, caustics, 0.0, finish.shadow_dark];
        let first = 4 + 2 * MAX_LIGHTS;
        all[first..first + shadows.len()].copy_from_slice(shadows);
        for (i, light) in frame.lights.iter().take(count).enumerate() {
            let [x, y, z] = light.origin;
            all[4 + i] = [x, y, z, light.radius];
            let [r, g, b] = light.color;
            all[4 + MAX_LIGHTS + i] = [r, g, b, 0.0];
        }
        let bytes: Vec<u8> = all.iter().flatten().flat_map(|v| v.to_ne_bytes()).collect();
        let part = self.lights.size / FRAMES as u64;
        self.lights.write(part * which as u64, &bytes);
        count
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.gpu.wait();
        for f in self.flights.drain(..) {
            // SAFETY: the device is idle, and nothing uses them after this.
            unsafe {
                self.gpu.device.destroy_fence(f.over, None);
                self.gpu.device.destroy_semaphore(f.ready, None);
            }
        }
        if let Some(c) = &mut self.canvas {
            c.destroy(&self.gpu);
        }
        if let Some(t) = &mut self.target {
            t.destroy(&self.gpu);
        }
        self.pipelines.destroy(&self.gpu);
        self.skies.destroy(&self.gpu);
        self.store.destroy(&self.gpu);
        self.own.destroy(&self.gpu);
    }
}

/// A colour of 8 bits as `tint` of `world.frag`.
fn paint(color: [u8; 3], gamma: f32) -> [f32; 4] {
    let [r, g, b] = color.map(|v| (f32::from(v) / 255.0).powf(gamma));
    [r, g, b, 0.0]
}

/// Records what is inside of the picture.
struct Pen<'a> {
    r: &'a Renderer,
    cmd: vk::CommandBuffer,
    size: [f32; 2],
    which: usize,
}

impl Pen<'_> {
    fn depth_up_to(&self, max_depth: f32) {
        let whole = [vk::Viewport {
            width: self.size[0],
            height: self.size[1],
            max_depth,
            ..Default::default()
        }];
        // SAFETY: `cmd` is being recorded, as in all the calls of this type.
        unsafe { self.r.gpu.device.cmd_set_viewport(self.cmd, 0, &whole) };
    }

    /// Only what is inside of the rectangle is drawn from here on.
    fn scissor(&self, inside: Option<[f32; 4]>) {
        let [x, y, w, h] = inside.unwrap_or([0.0, 0.0, self.size[0], self.size[1]]);
        let edge = |v: f32, most: f32| v.round().clamp(0.0, most) as u32;
        let (left, top) = (edge(x, self.size[0]), edge(y, self.size[1]));
        let (right, bottom) = (edge(x + w, self.size[0]), edge(y + h, self.size[1]));
        let area = [vk::Rect2D {
            offset: vk::Offset2D {
                x: left as i32,
                y: top as i32,
            },
            extent: vk::Extent2D {
                width: right.saturating_sub(left),
                height: bottom.saturating_sub(top),
            },
        }];
        // SAFETY: the rectangle is within the picture.
        unsafe { self.r.gpu.device.cmd_set_scissor(self.cmd, 0, &area) };
    }

    fn pipeline(&self, p: vk::Pipeline) {
        let graphics = vk::PipelineBindPoint::GRAPHICS;
        // SAFETY: the pipeline is alive until the device is idle.
        unsafe { self.r.gpu.device.cmd_bind_pipeline(self.cmd, graphics, p) };
    }

    fn cull(&self, mode: vk::CullModeFlags) {
        // SAFETY: the pipelines have this state dynamic.
        unsafe { self.r.gpu.device.cmd_set_cull_mode(self.cmd, mode) };
    }

    fn set(&self, at: u32, set: vk::DescriptorSet) {
        let layout = self.r.pipelines.layout;
        let graphics = vk::PipelineBindPoint::GRAPHICS;
        // SAFETY: the set is of the layout that the pipelines have at this number.
        unsafe {
            let device = &self.r.gpu.device;
            device.cmd_bind_descriptor_sets(self.cmd, graphics, layout, at, &[set], &[]);
        }
    }

    fn push(&self, bytes: &[u8]) {
        let layout = self.r.pipelines.layout;
        // SAFETY: at most the 128 bytes that the layout has.
        unsafe {
            let device = &self.r.gpu.device;
            device.cmd_push_constants(self.cmd, layout, STAGES, 0, bytes);
        }
    }

    fn vertices(&self, buffer: Buffer, offsets: [u64; 2]) {
        let both = [buffer.buffer; 2];
        // SAFETY: the buffer is alive, and the offsets are within it.
        unsafe {
            let device = &self.r.gpu.device;
            device.cmd_bind_vertex_buffers(self.cmd, 0, &both, &offsets);
        }
    }

    fn indices(&self, buffer: Buffer) {
        let kind = vk::IndexType::UINT32;
        // SAFETY: as in `vertices`.
        unsafe {
            let device = &self.r.gpu.device;
            device.cmd_bind_index_buffer(self.cmd, buffer.buffer, 0, kind);
        }
    }

    fn indexed(&self, range: Range<u32>) {
        let count = range.end - range.start;
        // SAFETY: the range is of the bound indices, each of which is of the bound vertices: the loaders of maps and models
        // give no other.
        unsafe {
            let device = &self.r.gpu.device;
            device.cmd_draw_indexed(self.cmd, count, 1, range.start, 0, 0);
        }
    }

    fn corners(&self, range: Range<u32>) {
        let count = range.end - range.start;
        // SAFETY: the range was written to the bound buffer for this frame.
        unsafe {
            let device = &self.r.gpu.device;
            device.cmd_draw(self.cmd, count, 1, range.start, 0);
        }
    }

    fn world(&self, l: &Loaded, camera: &Camera, frame: &Frame<'_>) {
        let count = self.r.write_lights(self.which, frame);
        let view = camera.matrix(self.size[0] / self.size[1]);
        let push = Push {
            eye: camera.origin,
            // the shader has 32 bits: what it does repeats well within this
            time: (camera.time % 4096.0) as f32,
            ..Default::default()
        };
        self.set(1, l.light_set);
        self.set(2, self.r.flights[self.which].lights);
        self.vertices(l.vertices, [0; 2]);
        self.indices(l.indices);
        let solid = |clear: bool| {
            self.each_brush(frame, &view, |model, matrix, pressed| {
                self.brush(l, (model, pressed), matrix, push, (camera.time, clear));
            });
        };
        solid(false);
        self.edges(l, frame, &view, push);
        self.behind(frame, &view, push);
        let clear = |d: &&Draw| matches!(d.what, What::Model { alpha, .. } if alpha < 1.0);
        for d in frame.draws.iter().filter(|d| !clear(d)) {
            self.model(d, &frame.lights[..count], camera, &view, push, frame.gamma);
        }
        self.sky(l, frame, &view, push);
        if self.sees_through_water() {
            self.vertices(l.vertices, [0; 2]);
            self.indices(l.indices);
            solid(true);
        }
        for d in frame.draws.iter().filter(clear) {
            self.model(d, &frame.lights[..count], camera, &view, push, frame.gamma);
        }
        self.particles(l, camera, frame.particles, &view, push);
    }

    fn sees_through_water(&self) -> bool {
        self.r.look.water_alpha < 1.0 && !self.r.look.fast_turb
    }

    /// What a texture of the map is drawn as: `kind` and `tint` of `world.frag`.
    fn surface(&self, t: &Texture) -> (f32, [f32; 4]) {
        let look = &self.r.look;
        let ours = look.water_alpha < 1.0 || look.thick_water;
        let kind = match t.dyed {
            Some(Dyed::Water) if ours && !look.fast_turb => 7.0,
            Some(Dyed::Sky) if look.fast_sky => 4.0,
            Some(Dyed::Sky) | None => t.kind,
            Some(_) if look.fast_turb => 6.0,
            Some(_) => t.kind,
        };
        let flat = |on: bool, color: Option<[u8; 3]>| match color {
            _ if !on => -2.0,
            None => -1.0,
            Some([r, g, b]) => (u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)) as f32,
        };
        if kind == 0.0 && t.dyed.is_none() && matches!(look.draw_flat, 1..=3) {
            let floors = flat(look.draw_flat != 3, look.floor_color);
            let walls = flat(look.draw_flat != 2, look.wall_color);
            return (5.0, [floors, walls, look.flat_mode.into(), 0.0]);
        }
        let own = t.dyed.and_then(|d| look.dyes[d as usize]);
        // all zero would be no colour
        let [r, g, b] = own.map_or([0.0; 3], |c| c.map(|v| f32::from(v.max(1)) / 255.0));
        (kind, [r, g, b, 0.0])
    }

    /// `r_skyname` or `r_sky3d`: what draws this sky in place of its texture, once all that hides it is there.
    fn has_own_sky(&self, t: &Texture) -> Option<(vk::Pipeline, vk::DescriptorSet)> {
        if t.kind != 2.0 || self.r.look.fast_sky {
            return None;
        }
        let (skies, p) = (&self.r.skies, &self.r.pipelines);
        if let Some(set) = skies.boxed() {
            return Some((p.get(Kind::Boxed)?, set));
        }
        t.tones.filter(|_| self.r.look.finish.clouds)?;
        Some((p.get(Kind::Clouds)?, skies.clouds()?))
    }

    fn sky(&self, l: &Loaded, frame: &Frame<'_>, view: &Mat4, push: Push) {
        if l.textures.iter().all(|t| self.has_own_sky(t).is_none()) {
            return;
        }
        self.vertices(l.vertices, [0; 2]);
        self.indices(l.indices);
        self.cull(vk::CullModeFlags::NONE);
        self.each_brush(frame, view, |model, matrix, _| {
            let batches = l.models.get(model).cloned().unwrap_or_default();
            for b in &l.batches[batches] {
                let t = &l.textures[b.texture];
                let Some((pipeline, set)) = self.has_own_sky(t) else {
                    continue;
                };
                let color = self.r.look.dyes[Dyed::Sky as usize];
                let color = color.map_or([0.0; 3], |c| c.map(|v| f32::from(v.max(1)) / 255.0));
                // `sky.frag` has its colours where the others have these four
                let tones = t.tones.map_or([0; 4], |t| dyed(t, color));
                let [a, b2, c, d] = tones.map(f32::from_bits);
                self.pipeline(pipeline);
                self.set(1, set);
                let push = Push {
                    matrix: *matrix,
                    texture_size: [a, b2],
                    lit: c,
                    ambient: d,
                    kind: 2.0,
                    ..push
                };
                self.push(push.bytes());
                self.indexed(b.indices.clone());
            }
        });
        self.set(1, l.light_set);
    }

    /// The map, and each of its models that stands in the frame.
    fn each_brush(&self, frame: &Frame<'_>, view: &Mat4, draw: impl Fn(usize, &Mat4, bool)) {
        draw(0, view, false);
        for d in frame.draws {
            if let What::Brush { model, pressed } = d.what
                && model > 0
            {
                draw(model, &mul(view, &placed(d.origin, d.angles)), pressed);
            }
        }
    }

    /// `gl_outline 2`: the edges of the map.
    fn edges(&self, l: &Loaded, frame: &Frame<'_>, view: &Mat4, push: Push) {
        let line = &self.r.look.finish.outline;
        let Some(edges) = l
            .edges
            .as_ref()
            .filter(|_| line.world && line.world_width > 0.0)
        else {
            return;
        };
        // SAFETY: both buffers are alive, and hold the same corners.
        unsafe {
            let device = &self.r.gpu.device;
            let both = edges.ends.map(|b| b.buffer);
            device.cmd_bind_vertex_buffers(self.cmd, 0, &both, &[0; 2]);
        }
        self.indices(edges.indices);
        self.set(0, l.textures[l.palette].set);
        self.pipeline(self.r.pipelines.world);
        self.cull(vk::CullModeFlags::NONE);
        self.each_brush(frame, view, |model, matrix, _| {
            let Some(own) = edges.models.get(model).filter(|r| !r.is_empty()) else {
                return;
            };
            let push = Push {
                matrix: *matrix,
                kind: 9.0,
                ambient: self.line_unit() * line.world_width / 2.0,
                texture_size: self.size.map(|n| 2.0 / n),
                tint: paint(line.world_color, frame.gamma),
                ..push
            };
            self.push(push.bytes());
            self.indexed(own.clone());
        });
    }

    /// A width of 1 of the lines: a pixel and a half at 1080 lines.
    fn line_unit(&self) -> f32 {
        self.size[1] / 720.0
    }

    /// `gl_spec_xray`: players behind walls. Before any model, so that only the world hides them and not their own arms.
    fn behind(&self, frame: &Frame<'_>, view: &Mat4, push: Push) {
        let Some(pipeline) = self.r.pipelines.get(Kind::Behind) else {
            return;
        };
        for d in frame.draws {
            let What::Model {
                model,
                poses,
                lerp,
                xray: Some(color),
                ..
            } = d.what
            else {
                continue;
            };
            let Some(m) = self.r.models.get(model.0).filter(|m| m.poses > 0) else {
                continue;
            };
            let Some(&skin) = m.skins.first() else {
                continue;
            };
            self.pose(m, poses);
            self.set(0, skin);
            self.pipeline(pipeline);
            self.cull(vk::CullModeFlags::BACK);
            let push = Push {
                matrix: mul(view, &placed(d.origin, d.angles)),
                texture_size: m.skin_size,
                // the hull of an outline, no wider than the model
                kind: 8.0,
                lerp,
                tint: paint(color, frame.gamma),
                ..push
            };
            self.push(push.bytes());
            self.indexed(0..m.index_count);
        }
    }

    /// The corners of a model in two poses.
    fn pose(&self, m: &Model, poses: [u32; 2]) {
        let stride = u64::from(m.pose_size) * size_of::<Vertex>() as u64;
        // the shader goes from the second buffer to the first
        let offset = |pose: u32| u64::from(if pose < m.poses { pose } else { 0 }) * stride;
        self.vertices(m.vertices, [offset(poses[1]), offset(poses[0])]);
        self.indices(m.indices);
    }

    /// `clear`: only the water that one sees through; else all but it.
    fn brush(
        &self,
        l: &Loaded,
        (model, pressed): (usize, bool),
        matrix: &Mat4,
        push: Push,
        (time, clear): (f64, bool),
    ) {
        let Some(batches) = l.models.get(model) else {
            return;
        };
        let through = self.sees_through_water();
        let mut bound = None;
        for b in &l.batches[batches.clone()] {
            let t = &l.textures[b.texture];
            if self.has_own_sky(t).is_some() {
                continue;
            }
            let (kind, tint) = self.surface(t);
            let water = kind == 7.0;
            if (water && through) != clear {
                continue;
            }
            let animation = l.animations.get(b.texture);
            let shown = animation.map_or(b.texture, |a| a.at(b.texture, pressed, time));
            let p = &self.r.pipelines;
            let pipeline = match kind {
                0.0 => p.plain,
                _ if clear => p.glass,
                _ => p.world,
            };
            // a wall has one side; not every map holds both of its liquids
            let cull = if t.kind == 0.0 || clear {
                vk::CullModeFlags::BACK
            } else {
                vk::CullModeFlags::NONE
            };
            if bound != Some((pipeline, cull)) {
                bound = Some((pipeline, cull));
                self.pipeline(pipeline);
                self.cull(cull);
            }
            self.set(0, l.textures[shown].set);
            self.push(
                Push {
                    matrix: *matrix,
                    texture_size: t.size,
                    lit: f32::from(b.lit),
                    ambient: if water { self.r.look.water_alpha } else { 1.0 },
                    kind,
                    tint,
                    ..push
                }
                .bytes(),
            );
            self.indexed(b.indices.clone());
        }
    }

    fn model(
        &self,
        d: &Draw,
        lights: &[Light],
        camera: &Camera,
        view: &Mat4,
        push: Push,
        gamma: f32,
    ) {
        let What::Model {
            model,
            skin,
            poses,
            lerp,
            light,
            bright,
            in_hand,
            alpha,
            length,
            line,
            glow,
            ..
        } = d.what
        else {
            return;
        };
        let Some(m) = self.r.models.get(model.0).filter(|_| alpha > 0.0) else {
            return;
        };
        let own = |i: usize| m.skins.get(i).or(m.skins.first());
        let skin = match skin {
            Skin::Own(i) => own(i),
            Skin::Other(id) => self.r.skins.get(id.0).or(own(0)),
        };
        let Some(&skin) = skin else { return };
        let sprite = m.poses == 0;
        let mut angles = d.angles;
        if sprite {
            let [pitch, yaw, roll] = camera.angles;
            angles = [-pitch, yaw, roll];
        }
        let mut level = [light; 3];
        // `R_DrawAliasModel`: each light in reach adds how far within it the model is
        for l in lights.iter().filter(|_| !bright) {
            let d = [0, 1, 2].map(|k| d.origin[k] - l.origin[k]);
            let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let add = (l.radius - far).max(0.0) / 127.5;
            (0..3).for_each(|k| level[k] += add * l.color[k]);
        }
        let level = level.map(|l| l.min(LIGHTEST));
        self.pose(m, poses);
        self.set(0, skin);
        let p = &self.r.pipelines;
        self.pipeline(match (sprite, alpha < 1.0) {
            (true, _) => p.world,
            (false, true) => p.glass,
            (false, false) => p.plain,
        });
        self.cull(if sprite {
            vk::CullModeFlags::NONE
        } else {
            vk::CullModeFlags::BACK
        });
        let mut matrix = placed(d.origin, angles);
        matrix[..3].iter_mut().for_each(|v| *v *= length);
        // from (1, 0, 1) in the world, as ezQuake has it: seen from the model, by its yaw
        let reach = match self.r.look.model_light {
            _ if bright || sprite => 0.0,
            0 => std::f32::consts::SQRT_2,
            1 => std::f32::consts::FRAC_1_SQRT_2,
            _ => 0.0,
        };
        let (sin, cos) = angles[1].to_radians().sin_cos();
        let push = Push {
            matrix: mul(view, &matrix),
            texture_size: m.skin_size,
            // 0 or less: not by the lightmap
            lit: glow.clamp(0.0, 1.0) - 1.0,
            ambient: level[0],
            kind: match (sprite, alpha < 1.0) {
                (true, _) => 3.0,
                (false, true) => -alpha,
                (false, false) => 0.0,
            },
            lerp,
            shade: [cos * reach, -sin * reach],
            tint: [0.0, level[1] - level[0], level[2] - level[0], 0.0],
            ..push
        };
        self.push(push.bytes());
        if in_hand {
            self.depth_up_to(HAND);
        }
        self.indexed(0..m.index_count);
        if in_hand {
            self.depth_up_to(1.0);
        }
        // a shell is two pixels wide at 1080 lines
        let wide = |line: Line| match line.shell {
            true => self.size[1] / 540.0,
            false => self.line_unit() * self.r.look.finish.outline.model_width,
        };
        let line = line.filter(|_| alpha >= 1.0 && !sprite && !in_hand);
        if let Some(line) = line.filter(|&l| wide(l) > 0.0) {
            // its far side, a little larger, in one colour
            let pixel = 2.0 * (camera.fov / 2.0).to_radians().tan() / self.size[0];
            self.pipeline(p.world);
            self.cull(vk::CullModeFlags::FRONT);
            let hull = Push {
                kind: 8.0,
                shade: [0.0; 2],
                ambient: wide(line) * pixel,
                tint: paint(line.color, gamma),
                ..push
            };
            self.push(hull.bytes());
            self.indexed(0..m.index_count);
        }
    }

    /// GLQuake's `R_DrawParticles`: a square that faces the camera, and grows a little with the distance.
    fn particles(
        &self,
        l: &Loaded,
        camera: &Camera,
        particles: &[([f32; 3], u8)],
        view: &Mat4,
        push: Push,
    ) {
        if particles.is_empty() {
            return;
        }
        let [forward, right, up] = axes(camera.angles);
        let eye = camera.origin;
        let mut all = Vec::with_capacity(particles.len().min(MAX_PARTICLES) * 6);
        for &(at, color) in particles.iter().take(MAX_PARTICLES) {
            let far: f32 = (0..3).map(|k| (at[k] - eye[k]) * forward[k]).sum();
            let half = 0.75 * if far < 20.0 { 1.0 } else { 1.0 + far * 0.004 };
            let corner = |x: f32, y: f32| Vertex {
                at: [0, 1, 2].map(|k| at[k] + (right[k] * x + up[k] * y) * half),
                texel: [f32::from(color) + 0.5, 0.5],
                luxel: [0.0; 2],
            };
            let [a, b] = [corner(-1.0, -1.0), corner(1.0, -1.0)];
            let [c, d] = [corner(1.0, 1.0), corner(-1.0, 1.0)];
            all.extend([a, b, c, a, c, d]);
        }
        let part = self.r.particles.size / FRAMES as u64 * self.which as u64;
        self.r.particles.write(part, vertex_bytes(&all));
        self.vertices(self.r.particles, [part; 2]);
        let t = &l.textures[l.palette];
        self.set(0, t.set);
        self.pipeline(self.r.pipelines.world);
        self.cull(vk::CullModeFlags::NONE);
        self.push(
            Push {
                matrix: *view,
                texture_size: t.size,
                ambient: 1.0,
                ..push
            }
            .bytes(),
        );
        self.corners(0..all.len() as u32);
    }

    fn overlay(&self, frame: &Frame<'_>) {
        let o = frame.overlay;
        let count = o.corners.len().min(MAX_CORNERS) as u32;
        if count == 0 {
            return;
        }
        let part = self.r.corners.size / FRAMES as u64 * self.which as u64;
        let bytes = corner_bytes(&o.corners[..count as usize]);
        self.r.corners.write(part, bytes);
        self.vertices(self.r.corners, [part; 2]);
        self.pipeline(self.r.pipelines.overlay);
        self.cull(vk::CullModeFlags::NONE);
        // `PC` of `ui.vert`: pixels to the picture, no shift, plain colours
        let mut push = [0.0f32; 12];
        push[0] = 2.0 / self.size[0];
        push[1] = 2.0 / self.size[1];
        self.push(&push.map(f32::to_ne_bytes).concat());
        let (mut first, mut clips) = (0, o.clips.iter().peekable());
        for (i, &(picture, corners)) in o.parts.iter().enumerate() {
            while let Some((_, inside)) = clips.next_if(|c| c.0 <= i) {
                self.scissor(*inside);
            }
            let end = (first + corners).min(count);
            if let Some(p) = self.r.pictures.get(picture.0) {
                self.set(0, p.set);
                self.corners(first..end);
            }
            first = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_level_is_the_mean_of_the_one_before() {
        let all = levels([4, 1], (0..16).map(|i| i * 10).collect());
        assert_eq!(all.len(), 3);
        assert_eq!(all[1], [20, 30, 40, 50, 100, 110, 120, 130]);
        assert_eq!(all[2], [60, 70, 80, 90]);
    }

    /// Where there is Vulkan, also one without a graphics card (lavapipe).
    fn offscreen(size: [u32; 2]) -> Option<Renderer> {
        match Renderer::offscreen(size) {
            Ok(r) => Some(r),
            Err(Error::NoVulkan(_) | Error::NoDevice | Error::Vulkan { .. }) => None,
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn options_change_between_frames() {
        let Some(mut r) = offscreen([32, 32]) else {
            return;
        };
        let white = r.add_picture([1, 1], vec![255; 4]).unwrap();
        let mut overlay = crate::Overlay::default();
        overlay.rectangle(
            white,
            [0.0, 0.0, 16.0, 32.0],
            [0.0, 0.0, 1.0, 1.0],
            [255; 4],
        );
        let mut look = Look::default();
        for (name, value) in [
            ("r_msaa", "4"),
            ("renderscale", "50"),
            ("r_anisotropy", "1"),
        ] {
            assert!(look.set(name, value));
            r.set_look(&look);
            r.draw(&only(&overlay)).unwrap();
            let pixels = r.pixels();
            assert_eq!((pixels[0], pixels[31 * 4]), (255, 0), "{name}");
        }
    }

    fn only(overlay: &crate::Overlay) -> Frame<'_> {
        Frame {
            camera: None,
            draws: &[],
            lights: &[],
            particles: &[],
            overlay,
            gamma: 1.0,
            contrast: 1.0,
        }
    }

    #[test]
    fn a_picture_changes_and_a_clip_cuts() {
        let Some(mut r) = offscreen([8, 4]) else {
            return;
        };
        let picture = r.add_picture([8, 4], vec![255; 8 * 4 * 4]).unwrap();
        let mut overlay = crate::Overlay::default();
        overlay.clip(Some([1.0, 1.0, 5.0, 9.0]));
        overlay.rectangle(
            picture,
            [0.0, 0.0, 8.0, 4.0],
            [0.0, 0.0, 1.0, 1.0],
            [255; 4],
        );
        overlay.clip(None);
        overlay.rectangle(picture, [0.0, 0.0, 1.0, 1.0], [0.0; 4], [255; 4]);
        assert_eq!(overlay.parts, [(picture, 6), (picture, 6)]);
        r.update_picture(picture, [2, 2, 2, 1], &[255, 0, 0, 255, 0, 255, 0, 255]);
        r.update_picture(picture, [7, 0, 2, 1], &[9; 8]); // does not fit
        r.draw(&only(&overlay)).unwrap();
        let check = |r: &Renderer, second: [u8; 4]| {
            for (i, texel) in r.pixels().as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (i % 8, i / 8);
                let wanted = match (x, y) {
                    (2, 2) => [255, 0, 0, 255],
                    (3, 2) => second,
                    (0, 0) | (1..6, 1..) => [255; 4],
                    _ => [0, 0, 0, 255],
                };
                assert_eq!(*texel, wanted, "{x} {y}");
            }
        };
        check(&r, [0, 255, 0, 255]);
        // more than goes with a frame
        for _ in 0..MAX_PATCHES / (8 * 4 * 4) {
            r.update_picture(picture, [0, 0, 8, 4], &[255; 8 * 4 * 4]);
        }
        r.update_picture(picture, [2, 2, 2, 1], &[255, 0, 0, 255, 0, 0, 255, 255]);
        r.draw(&only(&overlay)).unwrap();
        check(&r, [0, 0, 255, 255]);
    }

    #[test]
    fn a_rectangle_lands_where_it_was_put() {
        let Some(mut r) = offscreen([8, 4]) else {
            return;
        };
        let white = r.add_picture([1, 1], vec![255; 4]).unwrap();
        let mut overlay = crate::Overlay::default();
        let place = [2.0, 1.0, 3.0, 2.0];
        overlay.rectangle(white, place, [0.0; 4], [255, 0, 0, 255]);
        let frame = only(&overlay);
        // more than there are flights
        for _ in 0..FRAMES + 1 {
            r.draw(&frame).unwrap();
        }
        let pixels = r.pixels();
        assert_eq!(pixels.len(), 8 * 4 * 4);
        for (i, texel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let inside = (2..5).contains(&(i % 8)) && (1..3).contains(&(i / 8));
            assert_eq!(*texel, [u8::from(inside) * 255, 0, 0, 255], "{i}");
        }
    }
}
