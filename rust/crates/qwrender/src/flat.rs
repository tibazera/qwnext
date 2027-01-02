//! What is flat and goes over the frame: menus, the HUD.

use std::collections::HashMap;

use qwcore::ui::{Overlay, PictureChange, Vertex};
use qwgpu::{
    Binding, Bindings, Blend, Buffer, Cull, DepthTest, Drawing, Error, Gpu, HostBuffer, Image,
    ImageDesc, Pipeline, PipelineDesc, Rect, Result, Sampler, SamplerDesc, SetLayout, Slot,
    Uploads, VertexBuffer, vk,
};

use crate::draw::shader;

const FRAMES: usize = 3;
const STRIDE: usize = size_of::<Vertex>();

#[derive(Default)]
struct PerFrame {
    vertices: Option<HostBuffer>,
    indices: Option<HostBuffer>,
}

/// The pictures of the pages, and how an [`Overlay`] is drawn.
pub struct Flats {
    gpu: Gpu,
    texture: SetLayout,
    samplers: [Sampler; 2],
    white: Bindings,
    pictures: HashMap<u32, Bindings>,
    /// By format, samples and depth of the pass.
    pipelines: Vec<(vk::Format, u32, Option<vk::Format>, Pipeline)>,
    frames: [PerFrame; FRAMES],
}

fn picture(gpu: &Gpu, up: &mut Uploads, w: u32, h: u32, rgba: &[u8]) -> Result<Image> {
    let image = Image::new(gpu, &ImageDesc::flat(w, h, vk::Format::R8G8B8A8_UNORM))?;
    up.image(&image, rgba)?;
    Ok(image)
}

/// Writes into a buffer of this frame, which grows when it must.
fn fill(
    gpu: &Gpu,
    place: &mut Option<HostBuffer>,
    usage: vk::BufferUsageFlags,
    bytes: &[u8],
) -> Result<()> {
    let need = bytes.len() as u64;
    if place.as_ref().is_none_or(|b| b.size() < need) {
        let size = need.next_power_of_two().max(64 << 10);
        *place = Some(HostBuffer::new(gpu, size, usage)?);
    }
    match place {
        Some(buffer) => buffer.write(0, bytes),
        None => Ok(()),
    }
}

impl Flats {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let texture = SetLayout::new(gpu, &[Slot::Texture])?;
        let sampler = |repeat| {
            Sampler::new(
                gpu,
                &SamplerDesc {
                    smooth: true,
                    repeat,
                    ..SamplerDesc::default()
                },
            )
        };
        let samplers = [sampler(false)?, sampler(true)?];
        let mut up = Uploads::new(gpu);
        let white = picture(gpu, &mut up, 1, 1, &[255; 4])?;
        up.send()?;
        Ok(Self {
            white: Bindings::new(gpu, &texture, &[Binding::Texture(&white, &samplers[0])])?,
            gpu: gpu.clone(),
            texture,
            samplers,
            pictures: HashMap::new(),
            pipelines: Vec::new(),
            frames: Default::default(),
        })
    }

    /// Takes in what [`qwcore::ui::PictureChange`]s say, and empties the list. Before the drawing that came with them.
    /// A picture that cannot be had is drawn white; the error is the last of them.
    pub fn change(&mut self, changes: &mut Vec<PictureChange>) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut up = Uploads::new(&self.gpu);
        let mut out = Ok(());
        for change in changes.drain(..) {
            match change {
                PictureChange::Gone(id) => {
                    self.pictures.remove(&id); // the card keeps it until it is done with it
                }
                PictureChange::New {
                    id,
                    picture: p,
                    tiles,
                } => {
                    let sampler = &self.samplers[usize::from(tiles)];
                    let made = picture(&self.gpu, &mut up, p.w, p.h, &p.rgba).and_then(|image| {
                        let slot = [Binding::Texture(&image, sampler)];
                        Bindings::new(&self.gpu, &self.texture, &slot)
                    });
                    match made {
                        Ok(bindings) => drop(self.pictures.insert(id, bindings)),
                        Err(e) => out = Err(e),
                    }
                }
            }
        }
        up.send()?;
        out
    }

    /// Before the pass: `slot` is the frame's, as in [`crate::Renderer::begin`].
    pub fn begin(&mut self, slot: usize, overlay: &Overlay) -> Result<()> {
        let corners = overlay.vertices.len();
        if overlay.indices.iter().any(|&i| i as usize >= corners) {
            return Err(Error::Invalid("overlay with a corner that is not there"));
        }
        let mut vertices = Vec::with_capacity(corners * STRIDE);
        for v in &overlay.vertices {
            vertices.extend([v.pos[0], v.pos[1]].into_iter().flat_map(f32::to_ne_bytes));
            vertices.extend(v.color);
            vertices.extend(
                [v.uv[0], v.uv[1], v.z]
                    .into_iter()
                    .flat_map(f32::to_ne_bytes),
            );
        }
        let indices: Vec<u8> = overlay
            .indices
            .iter()
            .flat_map(|i| i.to_ne_bytes())
            .collect();
        let frame = &mut self.frames[slot % FRAMES];
        let usage = vk::BufferUsageFlags::VERTEX_BUFFER;
        fill(&self.gpu, &mut frame.vertices, usage, &vertices)?;
        let usage = vk::BufferUsageFlags::INDEX_BUFFER;
        fill(&self.gpu, &mut frame.indices, usage, &indices)
    }

    fn pipeline(
        &mut self,
        format: vk::Format,
        samples: u32,
        depth: Option<vk::Format>,
    ) -> Result<Pipeline> {
        let known = self
            .pipelines
            .iter()
            .find(|p| (p.0, p.1, p.2) == (format, samples, depth));
        if let Some(known) = known {
            return Ok(known.3.clone());
        }
        let float2 = vk::Format::R32G32_SFLOAT;
        let made = Pipeline::new(
            &self.gpu,
            &PipelineDesc {
                vertex: shader!("ui.vert"),
                fragment: shader!("ui.frag"),
                variant: None,
                sets: &[&self.texture],
                push: 48,
                vertices: &[VertexBuffer {
                    stride: STRIDE as u32,
                    per_instance: false,
                    parts: vec![
                        (0, float2, 0),
                        (1, vk::Format::R8G8B8A8_UNORM, 8),
                        (2, float2, 12),
                        (3, vk::Format::R32_SFLOAT, 20),
                    ],
                }],
                colors: &[(format, Blend::Over)],
                depth: depth.map(|d| (d, DepthTest::None)),
                samples,
            },
        )?;
        self.pipelines.push((format, samples, depth, made.clone()));
        Ok(made)
    }

    /// Over what the pass has; `size` is that of its pictures, in pixels. `slot` and `overlay` are those of [`Self::begin`].
    pub fn draw(
        &mut self,
        d: &mut Drawing<'_>,
        slot: usize,
        overlay: &Overlay,
        size: (u32, u32),
        (format, samples, depth): (vk::Format, u32, Option<vk::Format>),
    ) -> Result<()> {
        if overlay.draws.is_empty() {
            return Ok(());
        }
        let pipeline = self.pipeline(format, samples, depth)?;
        let frame = &self.frames[slot % FRAMES];
        let (Some(vertices), Some(indices)) = (&frame.vertices, &frame.indices) else {
            return Err(Error::Invalid("overlay drawn before it began"));
        };
        let whole = Rect {
            width: size.0,
            height: size.1,
            ..Rect::default()
        };
        d.pipeline(&pipeline)?;
        d.cull(Cull::None);
        d.viewport(whole, 0.0, 1.0)?;
        d.vertices(0, vertices as &Buffer, 0)?;
        d.indices(indices as &Buffer, 0, true)?;
        let side = |at: i32, most: u32| at.clamp(0, most as i32) as u32;
        for part in &overlay.draws {
            let mut cut = whole;
            if part.cut != 0 {
                let [x, y, w, h] = part.clip;
                let (x0, y0) = (side(x, size.0), side(y, size.1));
                let x1 = side(x.saturating_add(w), size.0);
                let y1 = side(y.saturating_add(h), size.1);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                cut = Rect {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                };
            }
            d.scissor(cut)?;
            d.bind(0, self.pictures.get(&part.picture).unwrap_or(&self.white))?;
            let mut push = [0; 48];
            let (w, h) = (size.0 as f32, size.1 as f32);
            let screen = [2.0 / w, 2.0 / h, part.shift[0], part.shift[1]];
            let values = screen.into_iter().chain(part.mode).chain(part.geo);
            for (to, v) in push.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                *to = v.to_ne_bytes();
            }
            d.push(&push)?;
            d.draw_indexed(part.first, part.count, 0, 0..1)?;
        }
        d.scissor(whole)
    }
}
