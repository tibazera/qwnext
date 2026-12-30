//! Pictures and models that come while the game is drawn: a part of them goes with each frame, and none is waited for.

use std::collections::VecDeque;

use ash::vk;
use qwcore::world::image::Levels;
use qwcore::world::mdl;

use super::{Model, Read, Renderer, index_bytes};
use crate::gpu::{Buffer, Gpu, Image, image_copy, turn};
use crate::pipeline::vertex_bytes;
use crate::target::FRAMES;
use crate::{Error, ModelId, SkinId};

/// Bytes that go with one frame. More than a row of the widest picture.
const SHARE: usize = 4 << 20;

/// What takes the place of what is drawn once all of it is on the GPU.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Goal {
    Texture(usize, vk::DescriptorSet),
    Skin(usize, vk::DescriptorSet),
    Model(usize),
}

/// One level of a picture, or all of a buffer.
struct Part {
    to: To,
    bytes: Vec<u8>,
    /// How many of them went.
    sent: usize,
}

enum To {
    Buffer(vk::Buffer),
    Level {
        image: vk::Image,
        size: [u32; 2],
        level: u32,
        /// The last level of its picture.
        ends: bool,
    },
}

#[derive(Default)]
pub(super) struct Stream {
    coming: VecDeque<(Goal, VecDeque<Part>)>,
    left: usize,
    staging: Option<Buffer>,
}

impl Stream {
    pub fn clear(&mut self) {
        self.coming.clear();
        self.left = 0;
    }

    fn push(&mut self, goal: Goal, parts: VecDeque<Part>) {
        self.left += parts.iter().map(|p| p.bytes.len()).sum::<usize>();
        self.coming.push_back((goal, parts));
    }

    /// Records the copies that go with frame `which`, before it draws; gives back what is whole now. No earlier frame may
    /// still use the same `which`.
    pub fn send(&mut self, gpu: &Gpu, cmd: vk::CommandBuffer, which: usize) -> Vec<Goal> {
        use vk::ImageLayout as Layout;
        let mut whole = Vec::new();
        let Some(staging) = self.staging else {
            return whole;
        };
        let (start, mut used) = (which * SHARE, 0);
        let color = vk::ImageAspectFlags::COLOR;
        let write = Layout::TRANSFER_DST_OPTIMAL;
        let mut buffers = false;
        'all: while let Some((goal, parts)) = self.coming.front_mut() {
            while let Some(p) = parts.front_mut() {
                used = usize::next_multiple_of(used, 16);
                let row = match p.to {
                    To::Buffer(_) => 4,
                    To::Level { size, .. } => size[0].max(1) as usize * 4,
                };
                let room = SHARE.saturating_sub(used) / row * row;
                let now = (p.bytes.len() - p.sent).min(room);
                if now == 0 && p.sent < p.bytes.len() {
                    break 'all;
                }
                let at = (start + used) as u64;
                staging.write(at, &p.bytes[p.sent..p.sent + now]);
                match p.to {
                    To::Buffer(to) if now > 0 => {
                        let copy = [vk::BufferCopy {
                            src_offset: at,
                            dst_offset: p.sent as u64,
                            size: now as u64,
                        }];
                        // SAFETY: the buffer was made for these bytes; the map that it is of is still here.
                        unsafe {
                            gpu.device.cmd_copy_buffer(cmd, staging.buffer, to, &copy);
                        }
                        buffers = true;
                    }
                    To::Buffer(_) => {}
                    To::Level {
                        image,
                        size: [w, h],
                        level,
                        ends,
                    } => {
                        if level == 0 && p.sent == 0 {
                            turn(gpu, cmd, image, color, Layout::UNDEFINED, write);
                        }
                        let first = (p.sent / row) as u32;
                        let rows = ((now / row) as u32).min(h.max(1) - first);
                        let copy = [image_copy(at, [w, rows], level, first)];
                        // SAFETY: the rows are within this level, and their bytes were written above.
                        unsafe {
                            gpu.device.cmd_copy_buffer_to_image(
                                cmd,
                                staging.buffer,
                                image,
                                write,
                                &copy,
                            );
                        }
                        if ends && p.sent + now == p.bytes.len() {
                            let read = Layout::SHADER_READ_ONLY_OPTIMAL;
                            turn(gpu, cmd, image, color, write, read);
                        }
                    }
                }
                used += now;
                self.left -= now;
                p.sent += now;
                if p.sent < p.bytes.len() {
                    break 'all;
                }
                parts.pop_front();
            }
            whole.push(*goal);
            self.coming.pop_front();
        }
        if buffers {
            let barrier = [vk::MemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)];
            let info = vk::DependencyInfo::default().memory_barriers(&barrier);
            // SAFETY: `cmd` is being recorded, outside of rendering.
            unsafe { gpu.device.cmd_pipeline_barrier2(cmd, &info) };
        }
        whole
    }
}

/// The levels of a picture on their way to an image.
fn parts(image: Image, picture: Levels) -> impl Iterator<Item = Part> {
    let ([w, h], count) = (picture.size, picture.levels.len());
    (0..count as u32)
        .zip(picture.levels)
        .map(move |(level, bytes)| Part {
            to: To::Level {
                image: image.image,
                size: [w >> level, h >> level].map(|n| n.max(1)),
                level,
                ends: level as usize + 1 == count,
            },
            bytes,
            sent: 0,
        })
}

impl Renderer {
    /// Memory of the graphics card itself, in bytes.
    pub fn video_memory(&self) -> u64 {
        let m = &self.gpu.memory;
        let heaps = m.memory_heaps.iter().take(m.memory_heap_count as usize);
        let own = heaps.filter(|h| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL));
        own.map(|h| h.size).max().unwrap_or(0)
    }

    /// Bytes that did not go to the GPU yet.
    pub fn arriving(&self) -> usize {
        self.stream.left
    }

    /// A place for a picture, still empty, and the parts that fill it.
    fn expect(
        &mut self,
        picture: Levels,
        read: Read,
    ) -> Result<(vk::DescriptorSet, impl Iterator<Item = Part> + use<>), Error> {
        // each level must have the bytes of its size
        let good = (0u32..).zip(&picture.levels).all(|(level, bytes)| {
            let [w, h] = picture.size.map(|n| (n >> level).max(1) as usize);
            bytes.len() == w * h * 4
        });
        let fits = picture
            .size
            .iter()
            .all(|n| (1..=self.gpu.longest).contains(n));
        let count = picture.size[0].max(picture.size[1]).max(1).ilog2() + 1;
        if !good || !fits || picture.levels.len() != count as usize {
            return Err(Error::BadPicture);
        }
        if self.stream.staging.is_none() {
            let usage = vk::BufferUsageFlags::TRANSFER_SRC;
            let size = (SHARE * FRAMES) as u64;
            self.stream.staging = Some(self.own.buffer(&self.gpu, size, usage, true)?);
        }
        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        let format = vk::Format::R8G8B8A8_UNORM;
        let (gpu, store) = (&self.gpu, &mut self.store);
        let image = store.image(gpu, picture.size, count, format, usage)?;
        let set = store.picture_set(gpu, image.view, read.of(&self.pipelines))?;
        self.sampled.push((set, image.view, read));
        Ok((set, parts(image, picture)))
    }

    /// Another picture for a texture of the map, by its place there. The old one is drawn until this one is whole.
    pub fn bring_texture(&mut self, which: usize, picture: Levels) -> Result<(), Error> {
        let (set, parts) = self.expect(picture, Read::Walls)?;
        self.stream.push(Goal::Texture(which, set), parts.collect());
        Ok(())
    }

    /// As [`Renderer::add_skin`]; until it is whole, who wears it shows the skin of the model.
    pub fn bring_skin(&mut self, picture: Levels) -> Result<SkinId, Error> {
        let (set, parts) = self.expect(picture, Read::Repeat)?;
        self.skins.push(None);
        let id = self.skins.len() - 1;
        self.stream.push(Goal::Skin(id, set), parts.collect());
        Ok(SkinId(id))
    }

    /// As [`Renderer::load_dressed`], not to be drawn before [`Renderer::is_here`]. `None` among the skins: the first again.
    pub fn bring_model(
        &mut self,
        model: &mdl::Model,
        pictures: Vec<Option<Levels>>,
    ) -> Result<ModelId, Error> {
        let mut all = VecDeque::new();
        let mut skins = Vec::new();
        for picture in pictures {
            let set = match picture {
                Some(picture) => {
                    let (set, parts) = self.expect(picture, Read::Repeat)?;
                    all.extend(parts);
                    set
                }
                None => *skins.first().ok_or(Error::BadPicture)?,
            };
            skins.push(set);
        }
        let vertices = vertex_bytes(&model.vertices).to_vec();
        let indices = index_bytes(&model.indices);
        let mut buffer = |bytes: Vec<u8>, usage| {
            let made = self
                .store
                .buffer(&self.gpu, bytes.len() as u64, usage, false)?;
            all.push_back(Part {
                to: To::Buffer(made.buffer),
                bytes,
                sent: 0,
            });
            Ok::<_, Error>(made)
        };
        let made = Model {
            vertices: buffer(vertices, vk::BufferUsageFlags::VERTEX_BUFFER)?,
            indices: buffer(indices, vk::BufferUsageFlags::INDEX_BUFFER)?,
            index_count: model.indices.len() as u32,
            pose_size: model.pose_size as u32,
            poses: model.poses(),
            skins,
            skin_size: [model.width, model.height].map(|n| n as f32),
        };
        self.models.push(made);
        let id = self.models.len() - 1;
        self.stream.push(Goal::Model(id), all);
        Ok(ModelId(id))
    }

    /// All of a model is on the GPU.
    pub fn is_here(&self, model: ModelId) -> bool {
        let mut coming = self.stream.coming.iter();
        coming.all(|(goal, _)| *goal != Goal::Model(model.0))
    }
}
