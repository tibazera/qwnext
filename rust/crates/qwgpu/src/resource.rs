//! Buffers, pictures and samplers.
#![allow(unsafe_code)]

use std::sync::Arc;

use crate::device::{Garbage, Gpu, Inner};
use crate::memory::{Ask, Life, Place};
use crate::{Error, Named, Result, vk};

pub(crate) struct Raw<T: Copy> {
    pub(crate) gpu: Arc<Inner>,
    pub raw: T,
    place: Option<Place>,
    life: Life,
    end: fn(T, Option<Place>, Life) -> Garbage,
}

impl<T: Copy> Drop for Raw<T> {
    fn drop(&mut self) {
        let garbage = (self.end)(self.raw, self.place.take(), self.life);
        self.gpu.retire(garbage);
    }
}

/// Memory of the card, filled by copies. Clones are the same buffer.
#[derive(Clone)]
pub struct Buffer {
    pub(crate) raw: Arc<Raw<vk::Buffer>>,
    size: u64,
}

impl Buffer {
    pub fn new(gpu: &Gpu, size: u64, usage: vk::BufferUsageFlags, life: Life) -> Result<Self> {
        let usage = usage | vk::BufferUsageFlags::TRANSFER_DST;
        let want = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        Self::make(
            gpu,
            size,
            usage,
            life,
            want,
            vk::MemoryPropertyFlags::empty(),
        )
    }

    fn make(
        gpu: &Gpu,
        size: u64,
        usage: vk::BufferUsageFlags,
        life: Life,
        want: vk::MemoryPropertyFlags,
        better: vk::MemoryPropertyFlags,
    ) -> Result<Self> {
        if size == 0 {
            return Err(Error::Invalid("empty buffer"));
        }
        let device = &gpu.0.raw;
        let info = vk::BufferCreateInfo::default().size(size).usage(usage);
        // SAFETY: plain creation; `Raw` destroys it, also when the memory fails below.
        let raw = unsafe { device.create_buffer(&info, None) }.named("vkCreateBuffer")?;
        let mut made = Raw {
            gpu: gpu.0.clone(),
            raw,
            place: None,
            life,
            end: Garbage::Buffer,
        };
        // SAFETY: the buffer is valid, and bound once to memory that is its own.
        unsafe {
            let need = device.get_buffer_memory_requirements(raw);
            let place = gpu.0.place(&Ask {
                need,
                want,
                better,
                life,
                image: false,
            })?;
            let (memory, at) = (place.block.raw, place.at);
            made.place = Some(place);
            device
                .bind_buffer_memory(raw, memory, at)
                .named("vkBindBufferMemory")?;
        }
        Ok(Self {
            raw: Arc::new(made),
            size,
        })
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether these bytes are inside.
    pub(crate) fn holds(&self, at: u64, len: u64) -> Result<()> {
        match at.checked_add(len) {
            Some(end) if end <= self.size => Ok(()),
            _ => Err(Error::Invalid("outside the buffer")),
        }
    }
}

/// Memory that the processor sees too: what changes each frame, and what comes back from the card. Who writes keeps one
/// for each frame under way, and writes only after [`crate::Window::begin`] or [`Gpu::wait`] said that the card is done with it.
pub struct HostBuffer {
    buffer: Buffer,
    map: *mut u8,
}

// SAFETY: the pointer is this buffer's own part of a mapping that lives as long as `buffer`; writing needs `&mut`.
unsafe impl Send for HostBuffer {}
// SAFETY: as above; `&HostBuffer` only reads.
unsafe impl Sync for HostBuffer {}

impl std::ops::Deref for HostBuffer {
    type Target = Buffer;
    fn deref(&self) -> &Buffer {
        &self.buffer
    }
}

impl HostBuffer {
    /// For the card to read.
    pub fn new(gpu: &Gpu, size: u64, usage: vk::BufferUsageFlags) -> Result<Self> {
        let usage = usage | vk::BufferUsageFlags::TRANSFER_SRC;
        Self::make(gpu, size, usage, vk::MemoryPropertyFlags::empty())
    }

    /// For the processor to read: pictures of the screen.
    pub fn for_reading(gpu: &Gpu, size: u64) -> Result<Self> {
        let usage = vk::BufferUsageFlags::TRANSFER_DST;
        Self::make(gpu, size, usage, vk::MemoryPropertyFlags::HOST_CACHED)
    }

    fn make(
        gpu: &Gpu,
        size: u64,
        usage: vk::BufferUsageFlags,
        better: vk::MemoryPropertyFlags,
    ) -> Result<Self> {
        let want = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
        let buffer = Buffer::make(gpu, size, usage, Life::Passing, want, better)?;
        let map = buffer.raw.place.as_ref().and_then(Place::map);
        let map = map.ok_or(Error::Invalid("memory that cannot be seen"))?;
        Ok(Self { buffer, map })
    }

    pub fn write(&mut self, at: u64, bytes: &[u8]) -> Result<()> {
        self.holds(at, bytes.len() as u64)?;
        // SAFETY: inside the buffer, which is mapped; `bytes` is ordinary memory of the program, so they do not overlap.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.map.add(at as usize), bytes.len());
        }
        Ok(())
    }

    pub fn read(&self, at: u64, len: usize) -> Result<Vec<u8>> {
        self.holds(at, len as u64)?;
        let mut out = vec![0; len];
        // SAFETY: inside the buffer, which is mapped; `out` is fresh. Bytes have no invalid value.
        unsafe {
            std::ptr::copy_nonoverlapping(self.map.add(at as usize), out.as_mut_ptr(), len);
        }
        Ok(out)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Flat,
    /// Six squares: layers 0 to 5 are +x -x +y -y +z -z.
    Cube,
    Volume,
}

#[derive(Clone, Copy)]
pub struct ImageDesc {
    pub width: u32,
    pub height: u32,
    /// More than 1 only in a volume.
    pub depth: u32,
    pub shape: Shape,
    pub mips: u32,
    pub samples: u32,
    pub format: vk::Format,
    pub usage: vk::ImageUsageFlags,
    pub life: Life,
}

impl ImageDesc {
    /// A picture for shaders to read, with one level.
    pub fn flat(width: u32, height: u32, format: vk::Format) -> Self {
        Self {
            width,
            height,
            depth: 1,
            shape: Shape::Flat,
            mips: 1,
            samples: 1,
            format,
            usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            life: Life::Own,
        }
    }

    pub fn layers(&self) -> u32 {
        if self.shape == Shape::Cube { 6 } else { 1 }
    }
}

/// Levels down to 1x1.
pub fn full_mips(width: u32, height: u32) -> u32 {
    width.max(height).max(1).ilog2() + 1
}

pub(crate) fn aspect(format: vk::Format) -> vk::ImageAspectFlags {
    match format {
        vk::Format::D16_UNORM | vk::Format::X8_D24_UNORM_PACK32 | vk::Format::D32_SFLOAT => {
            vk::ImageAspectFlags::DEPTH
        }
        _ => vk::ImageAspectFlags::COLOR,
    }
}

/// Bytes of a block of pixels, and its side. None: a format that nothing here copies.
pub(crate) fn block(format: vk::Format) -> Option<(u64, u32)> {
    Some(match format {
        vk::Format::R8_UNORM | vk::Format::R8_UINT => (1, 1),
        vk::Format::R8G8_UNORM | vk::Format::R16_UNORM | vk::Format::R16_SFLOAT => (2, 1),
        vk::Format::R8G8B8A8_UNORM
        | vk::Format::B8G8R8A8_UNORM
        | vk::Format::R16G16_SFLOAT
        | vk::Format::B10G11R11_UFLOAT_PACK32
        | vk::Format::X8_D24_UNORM_PACK32
        | vk::Format::D32_SFLOAT
        | vk::Format::R32_SFLOAT => (4, 1),
        vk::Format::R16G16B16A16_SFLOAT | vk::Format::R16G16B16A16_UNORM => (8, 1),
        vk::Format::R32G32B32A32_SFLOAT => (16, 1),
        vk::Format::BC7_UNORM_BLOCK => (16, 4),
        _ => return None,
    })
}

/// Bytes of a level: rows follow each other without space.
pub(crate) fn level_size(desc: &ImageDesc, mip: u32) -> Option<u64> {
    let (bytes, side) = block(desc.format)?;
    let across = |n: u32| u64::from((n >> mip).max(1).div_ceil(side));
    let flat = across(desc.width) * across(desc.height) * u64::from((desc.depth >> mip).max(1));
    (flat * u64::from(desc.layers())).checked_mul(bytes)
}

pub(crate) struct ImageInner {
    // the view first: it goes before its image
    pub view: Raw<vk::ImageView>,
    /// For drawing into and for writing by compute: one level. The same as `view` if there is only one.
    pub target: Option<Raw<vk::ImageView>>,
    /// None: of the window, not ours to destroy.
    _image: Option<Raw<vk::Image>>,
    pub raw: vk::Image,
    pub desc: ImageDesc,
}

/// Clones are the same picture.
#[derive(Clone)]
pub struct Image(pub(crate) Arc<ImageInner>);

impl Image {
    pub fn new(gpu: &Gpu, desc: &ImageDesc) -> Result<Self> {
        let d = desc;
        let side = gpu.0.limits.max_image_dimension2_d;
        let deep = match d.shape {
            Shape::Volume => {
                let most = gpu.0.limits.max_image_dimension3_d;
                d.width.max(d.height).max(d.depth) <= most && d.depth > 0
            }
            Shape::Cube => d.width == d.height && d.depth == 1,
            Shape::Flat => d.depth == 1,
        };
        let size = (1..=side).contains(&d.width) && (1..=side).contains(&d.height);
        if !size || !deep || !(1..=full_mips(d.width.max(d.depth), d.height)).contains(&d.mips) {
            return Err(Error::Invalid("size of a picture"));
        }
        if d.samples != gpu.samples(d.samples) || (d.samples > 1 && d.mips > 1) {
            return Err(Error::Invalid("samples of a picture"));
        }
        let flags = match d.shape {
            Shape::Cube => vk::ImageCreateFlags::CUBE_COMPATIBLE,
            _ => vk::ImageCreateFlags::empty(),
        };
        let info = vk::ImageCreateInfo::default()
            .flags(flags)
            .image_type(if d.shape == Shape::Volume {
                vk::ImageType::TYPE_3D
            } else {
                vk::ImageType::TYPE_2D
            })
            .format(d.format)
            .extent(vk::Extent3D {
                width: d.width,
                height: d.height,
                depth: d.depth,
            })
            .mip_levels(d.mips)
            .array_layers(d.layers())
            .samples(vk::SampleCountFlags::from_raw(d.samples))
            .usage(d.usage);
        let device = &gpu.0.raw;
        // SAFETY: plain creation; `Raw` destroys it, also when what follows fails.
        let raw = unsafe { device.create_image(&info, None) }.named("vkCreateImage")?;
        let mut made = Raw {
            gpu: gpu.0.clone(),
            raw,
            place: None,
            life: d.life,
            end: Garbage::Image,
        };
        // SAFETY: the image is valid, and bound once to memory that is its own.
        unsafe {
            let place = gpu.0.place(&Ask {
                need: device.get_image_memory_requirements(raw),
                want: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                better: vk::MemoryPropertyFlags::empty(),
                life: d.life,
                image: true,
            })?;
            let (memory, at) = (place.block.raw, place.at);
            made.place = Some(place);
            device
                .bind_image_memory(raw, memory, at)
                .named("vkBindImageMemory")?;
        }
        Self::with_views(gpu, raw, Some(made), desc)
    }

    /// Of the window: the swapchain destroys it.
    pub(crate) fn of_window(gpu: &Gpu, raw: vk::Image, desc: &ImageDesc) -> Result<Self> {
        Self::with_views(gpu, raw, None, desc)
    }

    fn with_views(
        gpu: &Gpu,
        raw: vk::Image,
        image: Option<Raw<vk::Image>>,
        desc: &ImageDesc,
    ) -> Result<Self> {
        let drawn = vk::ImageUsageFlags::COLOR_ATTACHMENT
            | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
            | vk::ImageUsageFlags::STORAGE;
        let drawn = desc.usage.intersects(drawn);
        // One value is a grey, for shaders that read colors. What is drawn into may not be seen otherwise.
        let grey = desc.format == vk::Format::R8_UNORM && !drawn;
        let view = |levels| {
            let info = vk::ImageViewCreateInfo::default()
                .components(if grey {
                    vk::ComponentMapping {
                        r: vk::ComponentSwizzle::R,
                        g: vk::ComponentSwizzle::R,
                        b: vk::ComponentSwizzle::R,
                        a: vk::ComponentSwizzle::R,
                    }
                } else {
                    vk::ComponentMapping::default()
                })
                .image(raw)
                .format(desc.format)
                .view_type(match desc.shape {
                    Shape::Flat => vk::ImageViewType::TYPE_2D,
                    Shape::Cube => vk::ImageViewType::CUBE,
                    Shape::Volume => vk::ImageViewType::TYPE_3D,
                })
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: aspect(desc.format),
                    base_mip_level: 0,
                    level_count: levels,
                    base_array_layer: 0,
                    layer_count: desc.layers(),
                });
            // SAFETY: the image is alive; the view is destroyed before it.
            let raw = unsafe { gpu.0.raw.create_image_view(&info, None) };
            raw.named("vkCreateImageView").map(|raw| Raw {
                gpu: gpu.0.clone(),
                raw,
                place: None,
                life: desc.life,
                end: |raw, _, _| Garbage::View(raw),
            })
        };
        let target = (desc.mips > 1 && drawn).then(|| view(1)).transpose()?;
        Ok(Self(Arc::new(ImageInner {
            view: view(desc.mips)?,
            target,
            _image: image,
            raw,
            desc: *desc,
        })))
    }

    pub fn desc(&self) -> &ImageDesc {
        &self.0.desc
    }

    /// Of the first level, for drawing into.
    pub(crate) fn target(&self) -> vk::ImageView {
        self.0.target.as_ref().unwrap_or(&self.0.view).raw
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerDesc {
    pub smooth: bool,
    pub smooth_mips: bool,
    /// Or the edge goes on.
    pub repeat: bool,
    /// 1 = none; the card's most is the limit.
    pub anisotropy: f32,
    /// Added to the level: below 0 is sharper.
    pub bias: f32,
    /// Up close the points keep their hard edges, whatever `smooth` says of the distance.
    pub hard: bool,
    /// The sharpest level that is used.
    pub first: f32,
}

impl Default for SamplerDesc {
    fn default() -> Self {
        Self {
            smooth: true,
            smooth_mips: false,
            repeat: false,
            anisotropy: 1.0,
            bias: 0.0,
            hard: false,
            first: 0.0,
        }
    }
}

#[derive(Clone)]
pub struct Sampler(pub(crate) Arc<Raw<vk::Sampler>>);

impl Sampler {
    pub fn new(gpu: &Gpu, desc: &SamplerDesc) -> Result<Self> {
        let filter = if desc.smooth {
            vk::Filter::LINEAR
        } else {
            vk::Filter::NEAREST
        };
        let edge = if desc.repeat {
            vk::SamplerAddressMode::REPEAT
        } else {
            vk::SamplerAddressMode::CLAMP_TO_EDGE
        };
        let most = gpu.max_anisotropy();
        let anisotropy = desc.anisotropy.min(most);
        let bias = gpu.0.limits.max_sampler_lod_bias;
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(if desc.hard {
                vk::Filter::NEAREST
            } else {
                filter
            })
            .min_filter(filter)
            .mipmap_mode(if desc.smooth_mips {
                vk::SamplerMipmapMode::LINEAR
            } else {
                vk::SamplerMipmapMode::NEAREST
            })
            .address_mode_u(edge)
            .address_mode_v(edge)
            .address_mode_w(edge)
            .min_lod(desc.first)
            .max_lod(vk::LOD_CLAMP_NONE)
            .mip_lod_bias(desc.bias.clamp(-bias, bias))
            .anisotropy_enable(anisotropy > 1.0)
            .max_anisotropy(anisotropy.max(1.0));
        // SAFETY: plain creation within the card's limits; `Raw` destroys it.
        let raw = unsafe { gpu.0.raw.create_sampler(&info, None) }.named("vkCreateSampler")?;
        Ok(Self(Arc::new(Raw {
            gpu: gpu.0.clone(),
            raw,
            place: None,
            life: Life::Own,
            end: |raw, _, _| Garbage::Sampler(raw),
        })))
    }
}

/// The same way out for what has no memory.
pub(crate) fn owned<T: Copy>(
    gpu: &Gpu,
    raw: T,
    end: fn(T, Option<Place>, Life) -> Garbage,
) -> Arc<Raw<T>> {
    Arc::new(Raw {
        gpu: gpu.0.clone(),
        raw,
        place: None,
        life: Life::Own,
        end,
    })
}
