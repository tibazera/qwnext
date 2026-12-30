//! What is on the GPU, and the recording of a frame.
#![allow(unsafe_code)]

use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use ash::vk;
use qwcore::client::camera::{Camera, Mat4, axes, mul, placed};
use qwcore::client::scene::Light;
use qwcore::world::bsp::{Vertex, World};
use qwcore::world::lightmap::Atlas;
use qwcore::world::mdl;
use qwcore::world::texture::{Animation, Palette, Surface, animations, picture, rgba, surface};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::gpu::{Buffer, During, Gpu, Image, Store, Uploads, image_copy, part_copy, settle, turn};
use crate::pipeline::{Pipelines, Push, STAGES, corner_bytes, vertex_bytes};
use crate::target::{FRAMES, Next, Target};
use crate::{Draw, Error, Frame, ModelId, PictureId, Skin, SkinId, What};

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
    uploads: Uploads,
    /// Rows of the lightmap to send with the next frame.
    light_rows: Option<(u32, Vec<u8>)>,
    size: [u32; 2],
    vsync: bool,
    stale: bool,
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
        let pipelines = match Pipelines::new(&gpu, format) {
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
            uploads: Uploads::default(),
            light_rows: None,
            size,
            vsync,
            stale: false,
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
        self.light_rows = None;
        self.store.destroy(&self.gpu);

        let mut textures = Vec::new();
        for t in &world.textures {
            let given = picture(t, palette);
            let (size, base) = given.map_or(([8; 2], missing()), |p| ([t.width, t.height], p));
            textures.push(Texture {
                set: self.map_picture(size, base)?,
                size: [t.width, t.height].map(|n| if n == 0 { 64.0 } else { n as f32 }),
                kind: match surface(&t.name) {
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
                set: self.map_picture(size, base)?,
                size: count,
                kind: 0.0,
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
            light_set: store.picture_set(gpu, light.view, self.pipelines.light)?,
            atlas: [atlas.size, atlas.channels as u32],
            light_staging: store.buffer(gpu, all, vk::BufferUsageFlags::TRANSFER_SRC, true)?,
        });
        Ok(())
    }

    fn map_picture(&mut self, size: [u32; 2], base: Vec<u8>) -> Result<vk::DescriptorSet, Error> {
        let made = upload_picture(
            &self.gpu,
            &mut self.store,
            &mut self.uploads,
            size,
            &levels(size, base),
            self.pipelines.repeat,
        );
        made.map(|p| p.set)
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
        let size = [model.width, model.height];
        let mut skins = Vec::new();
        for skin in &model.skins {
            let mut base = rgba(skin, palette);
            if sprite {
                let there = skin.iter().map(|&c| if c == 255 { 0 } else { 255 });
                for (texel, a) in base.as_chunks_mut::<4>().0.iter_mut().zip(there) {
                    texel[3] = a;
                }
            }
            skins.push(self.map_picture(size, base)?);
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
            skin_size: size.map(|n| n as f32),
        });
        Ok(ModelId(self.models.len() - 1))
    }

    /// Another skin for models that have theirs of this size.
    pub fn add_skin(
        &mut self,
        size: [u32; 2],
        pixels: &[u8],
        palette: &Palette,
    ) -> Result<SkinId, Error> {
        let set = self.map_picture(size, rgba(pixels, palette))?;
        self.skins.push(set);
        Ok(SkinId(self.skins.len() - 1))
    }

    /// Draws and shows a frame. A window without a size shows nothing.
    pub fn draw(&mut self, frame: &Frame<'_>) -> Result<(), Error> {
        self.uploads.flush(&self.gpu)?;
        self.patch_many()?;
        if self.stale || self.target.is_none() {
            self.remake()?;
        }
        let which = self.count % FRAMES;
        let flight = &self.flights[which];
        let (over, ready, cmd) = (flight.over, flight.ready, flight.commands);
        // SAFETY: the fence is of the last frame that used these, which was submitted (or it was made signalled).
        unsafe { self.gpu.device.wait_for_fences(&[over], true, u64::MAX) }
            .during("waiting for a frame")?;
        let Some(target) = &self.target else {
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
        self.record(cmd, which, index, target, frame);
        // SAFETY: it is being recorded; the fence was waited for.
        unsafe {
            device.end_command_buffer(cmd).during("a frame")?;
            device.reset_fences(&[over]).during("a frame")?;
        }
        self.stale |= !target.submit(&self.gpu, index, cmd, ready, over)?;
        self.light_rows = None;
        self.patches.clear();
        self.count += 1;
        Ok(())
    }

    fn remake(&mut self) -> Result<(), Error> {
        if self.target.as_ref().is_some_and(|t| t.copy.is_some()) {
            return Ok(());
        }
        self.gpu.wait();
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
        target: &Target,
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
        turn(gpu, cmd, image, color, Layout::UNDEFINED, drawn);
        let depth = Layout::DEPTH_ATTACHMENT_OPTIMAL;
        let aspect = vk::ImageAspectFlags::DEPTH;
        turn(
            gpu,
            cmd,
            target.depth_image,
            aspect,
            Layout::UNDEFINED,
            depth,
        );

        let [width, height] = target.size;
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: vk::Extent2D { width, height },
        };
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
        let colors = [vk::RenderingAttachmentInfo::default()
            .image_view(target.views[index])
            .image_layout(drawn)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(black)];
        let depth = vk::RenderingAttachmentInfo::default()
            .image_view(target.depth)
            .image_layout(depth)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .clear_value(far);
        let info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(&colors)
            .depth_attachment(&depth);
        // SAFETY: the images are in these layouts, and alive until the frame is over.
        unsafe {
            gpu.device.cmd_begin_rendering(cmd, &info);
            gpu.device.cmd_set_scissor(cmd, 0, &[area]);
        }
        let pen = Pen {
            r: self,
            cmd,
            size: target.size.map(|n| n as f32),
            which,
        };
        pen.depth_up_to(1.0);
        if let (Some(l), Some(camera)) = (&self.loaded, &frame.camera) {
            pen.world(l, camera, frame);
        }
        pen.overlay(frame);
        // SAFETY: it began above.
        unsafe { gpu.device.cmd_end_rendering(cmd) };
        if let Some(copy) = &target.copy {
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
        } else {
            turn(gpu, cmd, image, color, drawn, Layout::PRESENT_SRC_KHR);
        }
    }

    /// `Lights` of `world.frag`. Returns how many there are.
    fn write_lights(&self, which: usize, frame: &Frame<'_>) -> usize {
        let count = frame.lights.len().min(MAX_LIGHTS);
        let mut all = [[0.0f32; 4]; LIGHTS_SIZE / 16];
        all[0] = [count as f32, frame.gamma, 0.0, 0.0];
        all[1] = [frame.contrast, 1.0, 0.0, 0.0];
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
        if let Some(t) = &mut self.target {
            t.destroy(&self.gpu);
        }
        self.pipelines.destroy(&self.gpu);
        self.store.destroy(&self.gpu);
        self.own.destroy(&self.gpu);
    }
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
        self.brush(l, 0, false, &view, push, camera.time);
        for d in frame.draws {
            if let What::Brush { model, pressed } = d.what
                && model > 0
            {
                let matrix = mul(&view, &placed(d.origin, d.angles));
                self.brush(l, model, pressed, &matrix, push, camera.time);
            }
        }
        for d in frame.draws {
            self.model(d, &frame.lights[..count], camera, &view, push);
        }
        self.particles(l, camera, frame.particles, &view, push);
    }

    fn brush(&self, l: &Loaded, model: usize, pressed: bool, matrix: &Mat4, push: Push, time: f64) {
        let Some(batches) = l.models.get(model) else {
            return;
        };
        let mut bound = None;
        for b in &l.batches[batches.clone()] {
            let t = &l.textures[b.texture];
            let animation = l.animations.get(b.texture);
            let shown = animation.map_or(b.texture, |a| a.at(b.texture, pressed, time));
            let plain = t.kind == 0.0;
            if bound != Some(plain) {
                bound = Some(plain);
                let p = &self.r.pipelines;
                self.pipeline(if plain { p.plain } else { p.world });
                // a wall has one side; not every map holds both of its liquids
                self.cull(if plain {
                    vk::CullModeFlags::BACK
                } else {
                    vk::CullModeFlags::NONE
                });
            }
            self.set(0, l.textures[shown].set);
            self.push(
                Push {
                    matrix: *matrix,
                    texture_size: t.size,
                    lit: f32::from(b.lit),
                    ambient: 1.0,
                    kind: t.kind,
                    ..push
                }
                .bytes(),
            );
            self.indexed(b.indices.clone());
        }
    }

    fn model(&self, d: &Draw, lights: &[Light], camera: &Camera, view: &Mat4, push: Push) {
        let What::Model {
            model,
            skin,
            poses,
            lerp,
            light,
            bright,
            in_hand,
        } = d.what
        else {
            return;
        };
        let Some(m) = self.r.models.get(model.0) else {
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
        let stride = u64::from(m.pose_size) * size_of::<Vertex>() as u64;
        // the shader goes from the second buffer to the first
        let offset = |pose: u32| u64::from(if pose < m.poses { pose } else { 0 }) * stride;
        self.vertices(m.vertices, [offset(poses[1]), offset(poses[0])]);
        self.indices(m.indices);
        self.set(0, skin);
        let p = &self.r.pipelines;
        self.pipeline(if sprite { p.world } else { p.plain });
        self.cull(if sprite {
            vk::CullModeFlags::NONE
        } else {
            vk::CullModeFlags::BACK
        });
        self.push(
            Push {
                matrix: mul(view, &placed(d.origin, angles)),
                texture_size: m.skin_size,
                ambient: level[0],
                kind: if sprite { 3.0 } else { 0.0 },
                lerp,
                tint: [0.0, level[1] - level[0], level[2] - level[0], 0.0],
                ..push
            }
            .bytes(),
        );
        if in_hand {
            self.depth_up_to(HAND);
        }
        self.indexed(0..m.index_count);
        if in_hand {
            self.depth_up_to(1.0);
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
