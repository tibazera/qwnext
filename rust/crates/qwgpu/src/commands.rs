//! Recording what the card does.
#![allow(unsafe_code)]

use crate::device::{Gpu, Recorder, Ticket};
use crate::pipeline::{Bindings, ComputePipeline, DepthTest, Layout, Pipeline};
use crate::resource::{Buffer, Image, aspect, block, level_size};
use crate::{Error, Result, vk};

/// What a picture is used for, between two transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// Before the first use.
    Nothing,
    CopySource,
    CopyTarget,
    /// Read by fragment and compute shaders.
    Sampled,
    ColorTarget,
    DepthTarget,
    DepthRead,
    ComputeTarget,
    /// Of the window.
    Shown,
}

/// The stages that wait for the window's image to be free.
pub(crate) const SHOWN: vk::PipelineStageFlags2 = vk::PipelineStageFlags2::from_raw(
    vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT.as_raw()
        | vk::PipelineStageFlags2::ALL_TRANSFER.as_raw(),
);

impl Use {
    fn is(self) -> (vk::PipelineStageFlags2, vk::AccessFlags2, vk::ImageLayout) {
        use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
        match self {
            Self::Nothing => (S::NONE, A::NONE, L::UNDEFINED),
            Self::CopySource => (S::ALL_TRANSFER, A::TRANSFER_READ, L::TRANSFER_SRC_OPTIMAL),
            Self::CopyTarget => (S::ALL_TRANSFER, A::TRANSFER_WRITE, L::TRANSFER_DST_OPTIMAL),
            Self::Sampled => (
                S::FRAGMENT_SHADER | S::COMPUTE_SHADER,
                A::SHADER_SAMPLED_READ,
                L::SHADER_READ_ONLY_OPTIMAL,
            ),
            Self::ColorTarget => (
                S::COLOR_ATTACHMENT_OUTPUT,
                A::COLOR_ATTACHMENT_READ | A::COLOR_ATTACHMENT_WRITE,
                L::COLOR_ATTACHMENT_OPTIMAL,
            ),
            // the color stage too: there the depth of a pass with samples is resolved
            Self::DepthRead => (
                S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS | S::FRAGMENT_SHADER,
                A::DEPTH_STENCIL_ATTACHMENT_READ | A::SHADER_SAMPLED_READ,
                L::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
            ),
            Self::DepthTarget => (
                S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS | S::COLOR_ATTACHMENT_OUTPUT,
                A::DEPTH_STENCIL_ATTACHMENT_READ
                    | A::DEPTH_STENCIL_ATTACHMENT_WRITE
                    | A::COLOR_ATTACHMENT_READ
                    | A::COLOR_ATTACHMENT_WRITE,
                L::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            ),
            Self::ComputeTarget => (
                S::COMPUTE_SHADER,
                A::SHADER_STORAGE_READ | A::SHADER_STORAGE_WRITE,
                L::GENERAL,
            ),
            Self::Shown => (SHOWN, A::NONE, L::PRESENT_SRC_KHR),
        }
    }
}

const WRITES: vk::AccessFlags2 = vk::AccessFlags2::from_raw(
    vk::AccessFlags2::TRANSFER_WRITE.as_raw()
        | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE.as_raw()
        | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE.as_raw()
        | vk::AccessFlags2::SHADER_STORAGE_WRITE.as_raw(),
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    fn inside(&self, width: u32, height: u32) -> bool {
        let fits =
            |at: u32, len: u32, all| len > 0 && at.checked_add(len).is_some_and(|end| end <= all);
        fits(self.x, self.width, width) && fits(self.y, self.height, height)
    }
}

/// One recording. Dropped without [`Commands::submit`], the card never sees it.
pub struct Commands {
    pub(crate) gpu: Gpu,
    number: u64,
    recorder: Option<Recorder>,
    pub(crate) cmd: vk::CommandBuffer,
}

// SAFETY notes: in all of this file `cmd` is a recording that this value alone writes (`&mut self`), begun in `new` and
// ended by `submit`. What the calls name is alive when they are recorded, and stays so until the card is done: dropping it
// only puts it in the queue of `device::Inner::retire`.
impl Commands {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let (number, recorder) = gpu.0.begin()?;
        Ok(Self {
            gpu: gpu.clone(),
            number,
            cmd: recorder.cmd,
            recorder: Some(recorder),
        })
    }

    pub fn submit(self) -> Result<Ticket> {
        self.submit_with(None, None)
    }

    pub(crate) fn submit_with(
        mut self,
        wait: Option<(vk::Semaphore, vk::PipelineStageFlags2)>,
        signal: Option<vk::Semaphore>,
    ) -> Result<Ticket> {
        let recorder = self
            .recorder
            .take()
            .ok_or(Error::Invalid("recording already sent"))?;
        self.gpu.0.submit(self.number, recorder, wait, signal)
    }

    /// The picture keeps what it has. Twice the same use puts one write after the other.
    pub fn transition(&mut self, image: &Image, from: Use, to: Use) {
        self.barrier(image, from, to, true, (0, image.desc().mips));
    }

    /// What the picture had may be lost: it is about to be drawn whole.
    pub fn discard(&mut self, image: &Image, last: Use, to: Use) {
        self.barrier(image, last, to, false, (0, image.desc().mips));
    }

    fn barrier(&mut self, image: &Image, from: Use, to: Use, keep: bool, mips: (u32, u32)) {
        let (from_stage, from_access, old) = from.is();
        let (to_stage, to_access, new) = to.is();
        let barriers = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(from_stage)
            .src_access_mask(from_access & WRITES)
            .dst_stage_mask(to_stage)
            .dst_access_mask(to_access)
            .old_layout(if keep {
                old
            } else {
                vk::ImageLayout::UNDEFINED
            })
            .new_layout(new)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image.0.raw)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: aspect(image.desc().format),
                base_mip_level: mips.0,
                level_count: mips.1,
                base_array_layer: 0,
                layer_count: image.desc().layers(),
            })];
        let info = vk::DependencyInfo::default().image_memory_barriers(&barriers);
        // SAFETY: see above.
        unsafe { self.gpu.0.raw.cmd_pipeline_barrier2(self.cmd, &info) }
    }

    fn all(
        &mut self,
        from: (vk::PipelineStageFlags2, vk::AccessFlags2),
        to: (vk::PipelineStageFlags2, vk::AccessFlags2),
    ) {
        let barriers = [vk::MemoryBarrier2::default()
            .src_stage_mask(from.0)
            .src_access_mask(from.1)
            .dst_stage_mask(to.0)
            .dst_access_mask(to.1)];
        let info = vk::DependencyInfo::default().memory_barriers(&barriers);
        // SAFETY: see above.
        unsafe { self.gpu.0.raw.cmd_pipeline_barrier2(self.cmd, &info) }
    }

    /// Before copies into a buffer that something recorded or sent earlier still reads.
    pub fn copies_begin(&mut self) {
        use vk::{AccessFlags2 as A, PipelineStageFlags2 as S};
        let all = (S::ALL_COMMANDS, A::MEMORY_WRITE);
        self.all(all, (S::ALL_TRANSFER, A::TRANSFER_WRITE));
    }

    /// After copies into buffers: what follows sees them, and so does the processor once the ticket is over.
    pub fn copies_end(&mut self) {
        use vk::{AccessFlags2 as A, PipelineStageFlags2 as S};
        let readers = A::MEMORY_READ | A::MEMORY_WRITE | A::HOST_READ;
        self.all(
            (S::ALL_TRANSFER, A::TRANSFER_WRITE),
            (S::ALL_COMMANDS | S::HOST, readers),
        );
    }

    pub fn copy_buffer(
        &mut self,
        from: &Buffer,
        from_at: u64,
        to: &Buffer,
        to_at: u64,
        len: u64,
    ) -> Result<()> {
        from.holds(from_at, len)?;
        to.holds(to_at, len)?;
        if len == 0 {
            return Ok(());
        }
        let region = [vk::BufferCopy {
            src_offset: from_at,
            dst_offset: to_at,
            size: len,
        }];
        // SAFETY: see above; both ranges were checked.
        unsafe {
            let device = &self.gpu.0.raw;
            device.cmd_copy_buffer(self.cmd, from.raw.raw, to.raw.raw, &region);
        }
        Ok(())
    }

    /// Fills a level, or a part of a flat one. The picture is a `CopyTarget`; rows follow each other without space.
    pub fn copy_to_image(
        &mut self,
        from: &Buffer,
        at: u64,
        to: &Image,
        mip: u32,
        part: Option<Rect>,
    ) -> Result<()> {
        let desc = to.desc();
        let (bytes, side) = block(desc.format).ok_or(Error::Invalid("format of a picture"))?;
        if mip >= desc.mips {
            return Err(Error::Invalid("level of a picture"));
        }
        let (width, height) = ((desc.width >> mip).max(1), (desc.height >> mip).max(1));
        let whole = Rect {
            width,
            height,
            ..Rect::default()
        };
        let rect = part.unwrap_or(whole);
        let size = if part.is_some() {
            if side != 1 || desc.depth != 1 || desc.layers() != 1 || !rect.inside(width, height) {
                return Err(Error::Invalid("part of a picture"));
            }
            bytes * u64::from(rect.width) * u64::from(rect.height)
        } else {
            level_size(desc, mip).ok_or(Error::Invalid("format of a picture"))?
        };
        from.holds(at, size)?;
        if !at.is_multiple_of(bytes.max(4)) {
            return Err(Error::Invalid("place of a picture's bytes"));
        }
        let region = [vk::BufferImageCopy::default()
            .buffer_offset(at)
            .image_subresource(level(to, mip))
            .image_offset(vk::Offset3D {
                x: rect.x as i32,
                y: rect.y as i32,
                z: 0,
            })
            .image_extent(vk::Extent3D {
                width: rect.width,
                height: rect.height,
                depth: (desc.depth >> mip).max(1),
            })];
        let layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        // SAFETY: see above; the bytes and the part were checked.
        unsafe {
            let device = &self.gpu.0.raw;
            device.cmd_copy_buffer_to_image(self.cmd, from.raw.raw, to.0.raw, layout, &region);
        }
        Ok(())
    }

    /// The first level of a `CopySource`, row after row. [`Commands::copies_end`] before the processor reads it.
    pub fn copy_from_image(&mut self, from: &Image, to: &Buffer) -> Result<()> {
        let desc = from.desc();
        let size = level_size(desc, 0).ok_or(Error::Invalid("format of a picture"))?;
        to.holds(0, size)?;
        let region = [vk::BufferImageCopy::default()
            .image_subresource(level(from, 0))
            .image_extent(extent(desc.width, desc.height, desc.depth))];
        let layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        // SAFETY: see above; the buffer was checked.
        unsafe {
            let device = &self.gpu.0.raw;
            device.cmd_copy_image_to_buffer(self.cmd, from.0.raw, layout, to.raw.raw, &region);
        }
        Ok(())
    }

    /// The first level of one picture over that of another, pixel by pixel.
    pub fn copy_image(&mut self, from: &Image, to: &Image) -> Result<()> {
        let (a, b) = (from.desc(), to.desc());
        if (a.width, a.height, a.depth, a.shape, a.format, a.samples)
            != (b.width, b.height, b.depth, b.shape, b.format, b.samples)
        {
            return Err(Error::Invalid("copy between different pictures"));
        }
        let region = [vk::ImageCopy::default()
            .src_subresource(level(from, 0))
            .dst_subresource(level(to, 0))
            .extent(extent(a.width, a.height, a.depth))];
        // SAFETY: see above; the sizes are the same.
        unsafe {
            self.gpu.0.raw.cmd_copy_image(
                self.cmd,
                from.0.raw,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                to.0.raw,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &region,
            );
        }
        Ok(())
    }

    /// The whole of one picture over the whole of another, of any size and format.
    pub fn blit(&mut self, from: &Image, to: &Image, smooth: bool) -> Result<()> {
        if from.desc().samples != 1 || to.desc().samples != 1 {
            return Err(Error::Invalid("blit of a picture with samples"));
        }
        self.blit_level((from, 0), (to, 0), smooth);
        Ok(())
    }

    fn blit_level(&mut self, from: (&Image, u32), to: (&Image, u32), smooth: bool) {
        let corners = |(image, mip): (&Image, u32)| {
            let d = image.desc();
            let end = extent(d.width >> mip, d.height >> mip, d.depth >> mip);
            [
                vk::Offset3D::default(),
                vk::Offset3D {
                    x: end.width as i32,
                    y: end.height as i32,
                    z: end.depth as i32,
                },
            ]
        };
        let region = [vk::ImageBlit::default()
            .src_subresource(level(from.0, from.1))
            .src_offsets(corners(from))
            .dst_subresource(level(to.0, to.1))
            .dst_offsets(corners(to))];
        // SAFETY: see above; the corners are those of the levels.
        unsafe {
            self.gpu.0.raw.cmd_blit_image(
                self.cmd,
                from.0.0.raw,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                to.0.0.raw,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &region,
                if smooth {
                    vk::Filter::LINEAR
                } else {
                    vk::Filter::NEAREST
                },
            );
        }
    }

    /// Each level from the one above it. The picture is a `CopyTarget` with its first level filled, and ends `Sampled`.
    pub fn make_mips(&mut self, image: &Image) {
        let mips = image.desc().mips;
        for mip in 1..mips {
            let above = (mip - 1, 1);
            self.barrier(image, Use::CopyTarget, Use::CopySource, true, above);
            self.blit_level((image, mip - 1), (image, mip), true);
        }
        if mips > 1 {
            self.barrier(image, Use::CopySource, Use::Sampled, true, (0, mips - 1));
        }
        self.barrier(image, Use::CopyTarget, Use::Sampled, true, (mips - 1, 1));
    }

    /// Fills a `CopyTarget` of color.
    pub fn clear(&mut self, image: &Image, color: [f32; 4]) {
        let range = [vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: image.desc().mips,
            base_array_layer: 0,
            layer_count: image.desc().layers(),
        }];
        let color = vk::ClearColorValue { float32: color };
        let layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        // SAFETY: see above.
        unsafe {
            let device = &self.gpu.0.raw;
            device.cmd_clear_color_image(self.cmd, image.0.raw, layout, &color, &range);
        }
    }

    pub fn compute(
        &mut self,
        pipeline: &ComputePipeline,
        sets: &[&Bindings],
        push: &[u8],
        groups: [u32; 3],
    ) -> Result<()> {
        let layout = &*pipeline.0;
        let fit = sets.len() == layout.sets.len()
            && sets.iter().enumerate().all(|(i, s)| layout.takes(i, s));
        if !fit || push.len() != layout.push as usize {
            return Err(Error::Invalid("what a compute pipeline is given"));
        }
        let most = self.gpu.0.limits.max_compute_work_group_count;
        if groups.iter().zip(most).any(|(n, most)| *n > most) {
            return Err(Error::Invalid("size of a compute"));
        }
        let point = vk::PipelineBindPoint::COMPUTE;
        // SAFETY: see above; the sets and the constants are those of the layout.
        unsafe {
            let device = &self.gpu.0.raw;
            device.cmd_bind_pipeline(self.cmd, point, layout.pipeline.raw.0);
        }
        for (i, set) in (0..).zip(sets) {
            self.bind(point, layout, i, set);
        }
        self.push(layout, push);
        // SAFETY: as above.
        unsafe {
            let [x, y, z] = groups;
            self.gpu.0.raw.cmd_dispatch(self.cmd, x, y, z);
        }
        Ok(())
    }

    fn bind(&mut self, point: vk::PipelineBindPoint, layout: &Layout, at: u32, set: &Bindings) {
        let sets = [set.set.raw.1];
        // SAFETY: the callers checked that the set is the one this layout has there.
        unsafe {
            self.gpu.0.raw.cmd_bind_descriptor_sets(
                self.cmd,
                point,
                layout.pipeline.raw.1,
                at,
                &sets,
                &[],
            );
        }
    }

    fn push(&mut self, layout: &Layout, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        // SAFETY: the callers checked that the bytes are as many as the layout has.
        unsafe {
            self.gpu.0.raw.cmd_push_constants(
                self.cmd,
                layout.pipeline.raw.1,
                layout.stages,
                0,
                bytes,
            );
        }
    }

    /// Draws into pictures that are `ColorTarget` and `DepthTarget`, all of one size.
    pub fn draw(&mut self, pass: &Pass<'_>) -> Result<Drawing<'_>> {
        self.start(pass, false)
    }

    /// The depth is in DepthRead, shared with a fragment shader.
    pub fn draw_read_depth(&mut self, pass: &Pass<'_>) -> Result<Drawing<'_>> {
        if !matches!(
            pass.depth,
            Some(Depth {
                load: Load::Keep,
                resolve: None,
                ..
            })
        ) {
            return Err(Error::Invalid("read-only depth"));
        }
        self.start(pass, true)
    }

    fn start(&mut self, pass: &Pass<'_>, read_only: bool) -> Result<Drawing<'_>> {
        let first = pass.colors.first().map(|c| c.image);
        let first = first.or(pass.depth.as_ref().map(|d| d.image));
        let size = first.ok_or(Error::Invalid("pass without pictures"))?.desc();
        let (width, height, samples) = (size.width, size.height, size.samples);
        let all = (pass.colors.iter().map(|c| (c.image, c.resolve)))
            .chain(pass.depth.iter().map(|d| (d.image, d.resolve)));
        for (image, resolve) in all {
            let d = image.desc();
            let same = |d: &crate::ImageDesc| (d.width, d.height) == (width, height);
            let resolves = resolve.is_none_or(|r| {
                let r = r.desc();
                samples > 1 && r.samples == 1 && r.format == d.format && same(r)
            });
            if !same(d) || d.samples != samples || !resolves {
                return Err(Error::Invalid("pictures of a pass"));
            }
        }
        let attach = |image: &Image, resolve: Option<&Image>, layout, mode| {
            let info = vk::RenderingAttachmentInfo::default()
                .image_view(image.target())
                .image_layout(layout);
            match resolve {
                Some(r) => info
                    .resolve_mode(mode)
                    .resolve_image_view(r.target())
                    .resolve_image_layout(layout),
                None => info,
            }
        };
        let store = |keep| {
            if keep {
                vk::AttachmentStoreOp::STORE
            } else {
                vk::AttachmentStoreOp::DONT_CARE
            }
        };
        let colors: Vec<_> = pass
            .colors
            .iter()
            .map(|c| {
                let (op, value) = c.load.is([0.0; 4]);
                let layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
                attach(c.image, c.resolve, layout, vk::ResolveModeFlags::AVERAGE)
                    .load_op(op)
                    .store_op(store(c.keep))
                    .clear_value(vk::ClearValue {
                        color: vk::ClearColorValue { float32: value },
                    })
            })
            .collect();
        let depth = pass.depth.as_ref().map(|d| {
            let (op, depth) = d.load.is(1.0);
            let layout = if read_only {
                vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL
            } else {
                vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
            };
            attach(
                d.image,
                d.resolve,
                layout,
                vk::ResolveModeFlags::SAMPLE_ZERO,
            )
            .load_op(op)
            .store_op(if read_only {
                vk::AttachmentStoreOp::NONE
            } else {
                store(d.keep)
            })
            .clear_value(vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue { depth, stencil: 0 },
            })
        });
        let mut info = vk::RenderingInfo::default()
            .render_area(area(Rect {
                width,
                height,
                ..Rect::default()
            }))
            .layer_count(1)
            .color_attachments(&colors);
        if let Some(depth) = &depth {
            info = info.depth_attachment(depth);
        }
        // SAFETY: see above; the pictures have one size and as many samples. `Drawing` ends the pass.
        unsafe { self.gpu.0.raw.cmd_begin_rendering(self.cmd, &info) };
        let mut drawing = Drawing {
            read_only,
            colors: pass.colors.iter().map(|c| c.image.desc().format).collect(),
            depth: pass.depth.as_ref().map(|d| d.image.desc().format),
            size: (width, height),
            samples,
            pipeline: None,
            sets: 0,
            pushed: false,
            vertices: Vec::new(),
            indices: 0,
            commands: self,
        };
        let whole = Rect {
            width,
            height,
            ..Rect::default()
        };
        drawing.viewport(whole, 0.0, 1.0)?;
        drawing.scissor(whole)?;
        drawing.cull(Cull::None);
        drawing.depth(DepthTest::None, vk::CompareOp::LESS_OR_EQUAL);
        Ok(drawing)
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            self.gpu.0.abandon(self.number, recorder);
        }
    }
}

fn level(image: &Image, mip: u32) -> vk::ImageSubresourceLayers {
    vk::ImageSubresourceLayers {
        aspect_mask: aspect(image.desc().format),
        mip_level: mip,
        base_array_layer: 0,
        layer_count: image.desc().layers(),
    }
}

fn extent(width: u32, height: u32, depth: u32) -> vk::Extent3D {
    vk::Extent3D {
        width: width.max(1),
        height: height.max(1),
        depth: depth.max(1),
    }
}

fn area(r: Rect) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D {
            x: r.x as i32,
            y: r.y as i32,
        },
        extent: vk::Extent2D {
            width: r.width,
            height: r.height,
        },
    }
}

/// What a picture has when a pass begins.
#[derive(Clone, Copy, Debug)]
pub enum Load<T> {
    Clear(T),
    Keep,
    /// Everything will be drawn over.
    Discard,
}

impl<T> Load<T> {
    fn is(self, other: T) -> (vk::AttachmentLoadOp, T) {
        match self {
            Self::Clear(v) => (vk::AttachmentLoadOp::CLEAR, v),
            Self::Keep => (vk::AttachmentLoadOp::LOAD, other),
            Self::Discard => (vk::AttachmentLoadOp::DONT_CARE, other),
        }
    }
}

pub struct Color<'a> {
    pub image: &'a Image,
    pub load: Load<[f32; 4]>,
    /// Where the samples are joined, one pixel each.
    pub resolve: Option<&'a Image>,
    /// Somebody reads the picture afterwards (not the joined one).
    pub keep: bool,
}

pub struct Depth<'a> {
    pub image: &'a Image,
    pub load: Load<f32>,
    /// Takes the first sample of each pixel.
    pub resolve: Option<&'a Image>,
    pub keep: bool,
}

pub struct Pass<'a> {
    pub colors: &'a [Color<'a>],
    pub depth: Option<Depth<'a>>,
}

/// Triangles whose corners turn to the left are the front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cull {
    None,
    Front,
    Back,
}

/// A pass being drawn; it ends when this is dropped. A draw that the pipeline's buffers do not cover is refused.
pub struct Drawing<'a> {
    commands: &'a mut Commands,
    colors: Vec<vk::Format>,
    depth: Option<vk::Format>,
    size: (u32, u32),
    samples: u32,
    read_only: bool,
    pipeline: Option<Pipeline>,
    sets: u32, // a bit for each that is bound
    pushed: bool,
    vertices: Vec<u64>, // bytes that each buffer has from where it was bound
    indices: u64,       // how many there are, from where they were bound
}

impl Drawing<'_> {
    fn device(&self) -> &ash::Device {
        &self.commands.gpu.0.raw
    }

    /// Start an inset view over a previous one.
    pub fn clear_view(&mut self, rect: Rect) -> Result<()> {
        if self.colors.is_empty() || self.depth.is_none() || self.read_only {
            return Err(Error::Invalid("inset without color and writable depth"));
        }
        self.scissor(rect)?;
        let clear = [
            vk::ClearAttachment::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue { float32: [0.; 4] },
                }),
            vk::ClearAttachment::default()
                .aspect_mask(vk::ImageAspectFlags::DEPTH)
                .clear_value(vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.,
                        stencil: 0,
                    },
                }),
        ];
        let at = [vk::ClearRect::default().rect(area(rect)).layer_count(1)];
        // SAFETY: both attachments exist and scissor checked the rectangle against this pass.
        unsafe {
            self.device()
                .cmd_clear_attachments(self.commands.cmd, &clear, &at)
        };
        Ok(())
    }

    pub fn pipeline(&mut self, pipeline: &Pipeline) -> Result<()> {
        let p = pipeline;
        if *p.colors != *self.colors || p.depth_format != self.depth || p.samples != self.samples {
            return Err(Error::Invalid("pipeline of another pass"));
        }
        // What is bound stays as long as the layouts are the same up to there.
        let same = match &self.pipeline {
            Some(old) if old.layout.push == p.layout.push => {
                let (a, b) = (&old.layout.sets, &p.layout.sets);
                a.iter().zip(b).take_while(|(a, b)| a == b).count()
            }
            _ => 0,
        };
        self.sets &= (1 << same) - 1;
        self.pushed = false;
        // SAFETY: see `Commands`; the pipeline is for pictures like those of the pass.
        unsafe {
            let point = vk::PipelineBindPoint::GRAPHICS;
            let raw = p.layout.pipeline.raw.0;
            self.device()
                .cmd_bind_pipeline(self.commands.cmd, point, raw);
        }
        self.depth(
            p.depth.unwrap_or(DepthTest::None),
            vk::CompareOp::LESS_OR_EQUAL,
        );
        self.pipeline = Some(pipeline.clone());
        Ok(())
    }

    /// Other than what the pipeline starts with.
    pub fn depth(&mut self, test: DepthTest, compare: vk::CompareOp) {
        let cmd = self.commands.cmd;
        // SAFETY: see `Commands`.
        unsafe {
            let device = self.device();
            device.cmd_set_depth_test_enable(cmd, test != DepthTest::None);
            device.cmd_set_depth_write_enable(cmd, !self.read_only && test == DepthTest::Write);
            device.cmd_set_depth_compare_op(cmd, compare);
        }
    }

    pub fn cull(&mut self, side: Cull) {
        let mode = match side {
            Cull::None => vk::CullModeFlags::NONE,
            Cull::Front => vk::CullModeFlags::FRONT,
            Cull::Back => vk::CullModeFlags::BACK,
        };
        // SAFETY: see `Commands`.
        unsafe { self.device().cmd_set_cull_mode(self.commands.cmd, mode) }
    }

    /// `near` and `far` are what the depth 0 and 1 of the shader become.
    pub fn viewport(&mut self, r: Rect, near: f32, far: f32) -> Result<()> {
        let range = 0.0..=1.0;
        if !r.inside(self.size.0, self.size.1) || !range.contains(&near) || !range.contains(&far) {
            return Err(Error::Invalid("viewport outside the pass"));
        }
        let view = [vk::Viewport {
            x: r.x as f32,
            y: r.y as f32,
            width: r.width as f32,
            height: r.height as f32,
            min_depth: near,
            max_depth: far,
        }];
        // SAFETY: see `Commands`.
        unsafe { self.device().cmd_set_viewport(self.commands.cmd, 0, &view) };
        Ok(())
    }

    pub fn scissor(&mut self, r: Rect) -> Result<()> {
        if !r.inside(self.size.0, self.size.1) {
            return Err(Error::Invalid("scissor outside the pass"));
        }
        // SAFETY: see `Commands`.
        unsafe {
            self.device()
                .cmd_set_scissor(self.commands.cmd, 0, &[area(r)])
        };
        Ok(())
    }

    fn layout(&self) -> Result<std::sync::Arc<Layout>> {
        let p = self.pipeline.as_ref();
        p.map(|p| p.layout.clone())
            .ok_or(Error::Invalid("no pipeline yet"))
    }

    pub fn bind(&mut self, at: u32, set: &Bindings) -> Result<()> {
        let layout = self.layout()?;
        if !layout.takes(at as usize, set) {
            return Err(Error::Invalid("bindings of another layout"));
        }
        let point = vk::PipelineBindPoint::GRAPHICS;
        self.commands.bind(point, &layout, at, set);
        self.sets |= 1 << at;
        Ok(())
    }

    /// All the bytes that change with each draw.
    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        let layout = self.layout()?;
        if bytes.len() != layout.push as usize {
            return Err(Error::Invalid("size of the constants"));
        }
        self.commands.push(&layout, bytes);
        self.pushed = true;
        Ok(())
    }

    pub fn vertices(&mut self, slot: u32, buffer: &Buffer, at: u64) -> Result<()> {
        buffer.holds(at, 1)?;
        if slot >= 8 {
            return Err(Error::Invalid("vertex buffers"));
        }
        let cmd = self.commands.cmd;
        // SAFETY: see `Commands`; the offset is inside.
        unsafe {
            self.device()
                .cmd_bind_vertex_buffers(cmd, slot, &[buffer.raw.raw], &[at]);
        }
        let slot = slot as usize;
        if self.vertices.len() <= slot {
            self.vertices.resize(slot + 1, 0);
        }
        self.vertices[slot] = buffer.size() - at;
        Ok(())
    }

    /// `wide`: 32 bits each, not 16.
    pub fn indices(&mut self, buffer: &Buffer, at: u64, wide: bool) -> Result<()> {
        let (size, kind) = if wide {
            (4, vk::IndexType::UINT32)
        } else {
            (2, vk::IndexType::UINT16)
        };
        buffer.holds(at, size)?;
        if !at.is_multiple_of(size) {
            return Err(Error::Invalid("place of the indices"));
        }
        let cmd = self.commands.cmd;
        // SAFETY: see `Commands`; the offset is inside and a multiple of the size.
        unsafe {
            self.device()
                .cmd_bind_index_buffer(cmd, buffer.raw.raw, at, kind);
        }
        self.indices = (buffer.size() - at) / size;
        Ok(())
    }

    /// Everything the pipeline needs is there, and the buffers reach as far as the draw.
    fn ready(&self, vertices: Option<u64>, instances: u64) -> Result<()> {
        let p = self
            .pipeline
            .as_ref()
            .ok_or(Error::Invalid("no pipeline yet"))?;
        let sets = (1 << p.layout.sets.len()) - 1;
        if self.sets & sets != sets || (p.layout.push > 0 && !self.pushed) {
            return Err(Error::Invalid("draw without all that its shaders read"));
        }
        for (i, &(stride, per_instance)) in p.strides.iter().enumerate() {
            let have = self.vertices.get(i).copied().unwrap_or(0);
            let need = if per_instance {
                instances
            } else {
                vertices.unwrap_or(1)
            };
            if need.saturating_mul(u64::from(stride)) > have {
                return Err(Error::Invalid("draw past the end of its vertices"));
            }
        }
        Ok(())
    }

    pub fn draw(&mut self, first: u32, count: u32, instances: std::ops::Range<u32>) -> Result<()> {
        if count == 0 || instances.is_empty() {
            return Ok(());
        }
        let end = u64::from(first) + u64::from(count);
        self.ready(Some(end), u64::from(instances.end))?;
        let many = instances.end - instances.start;
        let cmd = self.commands.cmd;
        // SAFETY: see `Commands`; `ready` checked what is read.
        unsafe {
            self.device()
                .cmd_draw(cmd, count, many, first, instances.start);
        }
        Ok(())
    }

    /// The indices themselves are trusted: they are ours, checked where the map or model was loaded.
    pub fn draw_indexed(
        &mut self,
        first: u32,
        count: u32,
        base: i32,
        instances: std::ops::Range<u32>,
    ) -> Result<()> {
        if count == 0 || instances.is_empty() {
            return Ok(());
        }
        self.ready(None, u64::from(instances.end))?;
        let have = self.indices;
        if u64::from(first) + u64::from(count) > have {
            return Err(Error::Invalid("draw past the end of its indices"));
        }
        let many = instances.end - instances.start;
        let cmd = self.commands.cmd;
        // SAFETY: see `Commands`; the indices and the instances were checked.
        unsafe {
            self.device()
                .cmd_draw_indexed(cmd, count, many, first, base, instances.start);
        }
        Ok(())
    }
}

impl Drop for Drawing<'_> {
    fn drop(&mut self) {
        // SAFETY: `Commands::draw` began the pass.
        unsafe { self.device().cmd_end_rendering(self.commands.cmd) }
    }
}
