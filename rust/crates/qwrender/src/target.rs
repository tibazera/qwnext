//! Where a frame goes: the images of a window, or one that is read back.
#![allow(unsafe_code)]

use ash::vk;

use crate::gpu::{Buffer, During, Gpu, Image, Store};
use crate::{DEPTH, Error};

/// The frames that may be on their way at once.
pub(crate) const FRAMES: usize = 2;
const OFFSCREEN: vk::Format = vk::Format::R8G8B8A8_UNORM;

pub(crate) struct Target {
    pub size: [u32; 2],
    pub format: vk::Format,
    /// Another image can be copied to these, larger or smaller.
    pub scales: bool,
    /// These can be copied to memory.
    pub reads: bool,
    swapchain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    pub views: Vec<vk::ImageView>,
    /// One per image: the screen may still wait for it when the next frame is drawn.
    done: Vec<vk::Semaphore>,
    store: Store,
    /// Without a window: where the picture is copied to.
    pub copy: Option<Buffer>,
}

/// Where the world is drawn, before the overlay: with samples of its own, or in another size, it has its own picture, that then
/// goes to the target.
pub(crate) struct Canvas {
    pub size: [u32; 2],
    pub depth: Image,
    /// With more than one sample for each pixel.
    pub many: Option<Image>,
    /// In another size than the target.
    pub own: Option<Image>,
    store: Store,
}

impl Canvas {
    /// `scale` in percent of the target.
    pub fn new(
        gpu: &Gpu,
        target: &Target,
        scale: u32,
        samples: vk::SampleCountFlags,
    ) -> Result<Canvas, Error> {
        let scale = if target.scales { scale } else { 100 };
        let size = target
            .size
            .map(|n| (n * scale / 100).clamp(1, gpu.longest.max(n)));
        let mut store = Store::default();
        let made = (|| {
            use vk::ImageUsageFlags as Usage;
            let draw = Usage::COLOR_ATTACHMENT;
            let deep = Usage::DEPTH_STENCIL_ATTACHMENT;
            let depth = store.sampled_image(gpu, size, 1, DEPTH, deep, samples)?;
            let many = (samples != vk::SampleCountFlags::TYPE_1)
                .then(|| store.sampled_image(gpu, size, 1, target.format, draw, samples));
            let own = (size != target.size).then(|| {
                let usage = draw | Usage::TRANSFER_SRC;
                store.image(gpu, size, 1, target.format, usage)
            });
            Ok((depth, many.transpose()?, own.transpose()?))
        })();
        match made {
            Ok((depth, many, own)) => Ok(Canvas {
                size,
                depth,
                many,
                own,
                store,
            }),
            Err(e) => {
                store.destroy(gpu);
                Err(e)
            }
        }
    }

    /// The GPU must be done with it.
    pub fn destroy(&mut self, gpu: &Gpu) {
        self.store.destroy(gpu);
    }
}

pub(crate) enum Next {
    Image(usize),
    /// The window has changed: make the target again.
    Stale,
}

/// Of the ways the surface has, without waiting for the screen: at once, or the newest whole picture.
fn present_mode(all: &[vk::PresentModeKHR], vsync: bool) -> vk::PresentModeKHR {
    let wanted = [vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX];
    let found = wanted.into_iter().find(|m| !vsync && all.contains(m));
    found.unwrap_or(vk::PresentModeKHR::FIFO)
}

/// Plain 8 bits: the shaders already give the colours as the screen shows them.
fn pick_format(all: &[vk::SurfaceFormatKHR]) -> Option<vk::SurfaceFormatKHR> {
    let plain = [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM];
    let space = vk::ColorSpaceKHR::SRGB_NONLINEAR;
    let found = all
        .iter()
        .find(|f| plain.contains(&f.format) && f.color_space == space);
    found.or(all.first()).copied()
}

impl Target {
    pub fn offscreen(gpu: &Gpu, size: [u32; 2]) -> Result<Target, Error> {
        let mut t = Target::empty(size, OFFSCREEN);
        let made = (|| {
            let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT
                | vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST;
            let color = t.store.image(gpu, size, 1, OFFSCREEN, usage)?;
            t.images.push(color.image);
            t.views.push(color.view);
            let bytes = u64::from(size[0]) * u64::from(size[1]) * 4;
            let usage = vk::BufferUsageFlags::TRANSFER_DST;
            t.copy = Some(t.store.buffer(gpu, bytes, usage, true)?);
            Ok(())
        })();
        t.or_nothing(gpu, made)
    }

    /// `None`: the window has no size now, so there is nothing to draw on.
    pub fn window(
        gpu: &Gpu,
        wanted: [u32; 2],
        vsync: bool,
        old: Option<&mut Target>,
    ) -> Result<Option<Target>, Error> {
        let (able, formats, modes) = gpu.surface_abilities()?;
        let format = pick_format(&formats).ok_or(Error::NoDevice)?;
        // some systems leave the size to us, and say so with the largest number
        let given = able.current_extent;
        let (low, high) = (able.min_image_extent, able.max_image_extent);
        let extent = if given.width == u32::MAX {
            vk::Extent2D {
                width: wanted[0].clamp(low.width, high.width.max(low.width)),
                height: wanted[1].clamp(low.height, high.height.max(low.height)),
            }
        } else {
            given
        };
        if extent.width == 0 || extent.height == 0 {
            return Ok(None);
        }
        let most = if able.max_image_count == 0 {
            u32::MAX
        } else {
            able.max_image_count
        };
        // nearly all windows can take a copy; in one that cannot, the world has the size of the window
        let scaled = able.supported_usage_flags & vk::ImageUsageFlags::TRANSFER_DST;
        let read = able.supported_usage_flags & vk::ImageUsageFlags::TRANSFER_SRC;
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(gpu.surface)
            .min_image_count((able.min_image_count + 1).min(most))
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | scaled | read)
            .pre_transform(able.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(present_mode(&modes, vsync))
            .clipped(true)
            .old_swapchain(old.map_or(vk::SwapchainKHR::null(), |o| o.swapchain));
        let mut t = Target::empty([extent.width, extent.height], format.format);
        t.scales = !scaled.is_empty();
        t.reads = !read.is_empty();
        let made = (|| {
            // SAFETY: the surface is alive, and the old swapchain is destroyed only after this.
            t.swapchain =
                unsafe { gpu.swapchains.create_swapchain(&info, None) }.during("the swapchain")?;
            // SAFETY: the swapchain is alive.
            t.images = unsafe { gpu.swapchains.get_swapchain_images(t.swapchain) }
                .during("the images of the window")?;
            for i in 0..t.images.len() {
                let color = vk::ImageAspectFlags::COLOR;
                t.views.push(gpu.view(t.images[i], t.format, color, 1)?);
                let info = vk::SemaphoreCreateInfo::default();
                // SAFETY: a plain semaphore, destroyed with the target.
                let done = unsafe { gpu.device.create_semaphore(&info, None) };
                t.done.push(done.during("a semaphore")?);
            }
            Ok(())
        })();
        t.or_nothing(gpu, made).map(Some)
    }

    fn empty(size: [u32; 2], format: vk::Format) -> Target {
        Target {
            size,
            format,
            scales: true,
            reads: true,
            swapchain: vk::SwapchainKHR::null(),
            images: Vec::new(),
            views: Vec::new(),
            done: Vec::new(),
            store: Store::default(),
            copy: None,
        }
    }

    fn or_nothing(mut self, gpu: &Gpu, made: Result<(), Error>) -> Result<Target, Error> {
        if made.is_err() {
            self.destroy(gpu);
        }
        made.map(|()| self)
    }

    pub fn image(&self, index: usize) -> vk::Image {
        self.images[index]
    }

    /// The image that the next frame goes to; `ready` is signalled when the screen has let go of it.
    pub fn next(&self, gpu: &Gpu, ready: vk::Semaphore) -> Result<Next, Error> {
        if self.copy.is_some() {
            return Ok(Next::Image(0));
        }
        // SAFETY: the semaphore is not waited for by anything else: the frame that used it is over.
        let next = unsafe {
            let fence = vk::Fence::null();
            gpu.swapchains
                .acquire_next_image(self.swapchain, u64::MAX, ready, fence)
        };
        match next {
            Ok((index, _)) => Ok(Next::Image(index as usize)),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(Next::Stale),
            Err(result) => Err(result).during("the next image of the window"),
        }
    }

    /// Hands over the commands of a frame and shows it. False: the window has changed, so make the target again.
    pub fn submit(
        &self,
        gpu: &Gpu,
        index: usize,
        cmd: vk::CommandBuffer,
        ready: vk::Semaphore,
        fence: vk::Fence,
    ) -> Result<bool, Error> {
        let stage = vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT;
        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
        let wait = [vk::SemaphoreSubmitInfo::default()
            .semaphore(ready)
            .stage_mask(stage)];
        let done = self.done.get(index).copied().unwrap_or_default();
        let signal = [vk::SemaphoreSubmitInfo::default()
            .semaphore(done)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
        let mut info = vk::SubmitInfo2::default().command_buffer_infos(&commands);
        let window = self.copy.is_none();
        if window {
            info = info
                .wait_semaphore_infos(&wait)
                .signal_semaphore_infos(&signal);
        }
        // SAFETY: the commands are recorded, and the fence is not in use: the caller waited for it.
        unsafe { gpu.device.queue_submit2(gpu.queue, &[info], fence) }.during("a frame")?;
        if !window {
            return Ok(true);
        }
        let (wait, chains, indices) = ([done], [self.swapchain], [index as u32]);
        let info = vk::PresentInfoKHR::default()
            .wait_semaphores(&wait)
            .swapchains(&chains)
            .image_indices(&indices);
        // SAFETY: the image was acquired from this swapchain and drawn by the commands above.
        match unsafe { gpu.swapchains.queue_present(gpu.queue, &info) } {
            Ok(changed) => Ok(!changed),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(false),
            Err(result) => Err(result).during("showing a frame"),
        }
    }

    /// The GPU must be done with it.
    pub fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: the caller waited for the device. The views of an offscreen image go with its store.
        unsafe {
            for done in self.done.drain(..) {
                gpu.device.destroy_semaphore(done, None);
            }
            if self.copy.is_none() {
                for view in self.views.drain(..) {
                    gpu.device.destroy_image_view(view, None);
                }
                if self.swapchain != vk::SwapchainKHR::null() {
                    gpu.swapchains.destroy_swapchain(self.swapchain, None);
                }
            }
        }
        self.store.destroy(gpu);
    }
}
