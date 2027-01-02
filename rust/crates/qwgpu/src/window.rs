//! The images of a window, and the pace of the frames.
#![allow(unsafe_code)]

use crate::commands::{Commands, SHOWN, Use};
use crate::device::{Gpu, Ticket};
use crate::memory::Life;
use crate::resource::{Image, ImageDesc};
use crate::{Error, Named, Result, vk};

/// Frames that the processor may be ahead of the card.
const AHEAD: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// One image for each refresh of the monitor.
    Vsync,
    /// As fast as it goes, whole images only.
    TearFree,
    /// As fast as it goes, at once.
    Free,
}

struct Chain {
    raw: vk::SwapchainKHR,
    images: Vec<Image>,
    /// Signalled when the window lends an image: one for each frame ahead.
    lent: Vec<vk::Semaphore>,
    /// Signalled when an image is drawn: one for each image, as the window holds it until it shows that image again.
    drawn: Vec<vk::Semaphore>,
    asked: ((u32, u32), Pace),
    /// The window changed: still good for this frame, not for the next.
    stale: bool,
}

/// What may still be on its way to the screen: no call says when it got there, so it goes some frames later.
struct Retired {
    raw: vk::SwapchainKHR,
    semaphores: Vec<vk::Semaphore>,
    frames: u32,
}

pub struct Window {
    gpu: Gpu,
    surface: vk::SurfaceKHR,
    chain: Option<Chain>,
    retired: Vec<Retired>,
    tickets: [Option<Ticket>; AHEAD],
    slot: usize,
    /// Lent by the window and not shown yet.
    held: Option<u32>,
}

/// An image of the window to draw. Dropped without [`Window::show`], the same image comes again.
pub struct Frame {
    pub commands: Commands,
    /// `Shown`, and with anything in it: begin with [`Commands::discard`].
    pub image: Image,
    /// 0 to 2. The card is done with the last frame that had the same number: what the processor writes each frame exists
    /// three times.
    pub slot: usize,
}

impl Window {
    /// # Safety
    /// The surface was made from [`Gpu::instance`], belongs to this value from now on, and its window lives longer.
    pub unsafe fn new(gpu: &Gpu, surface: vk::SurfaceKHR) -> Result<Self> {
        let window = Self {
            gpu: gpu.clone(),
            surface,
            chain: None,
            retired: Vec::new(),
            tickets: [None; AHEAD],
            slot: 0,
            held: None,
        };
        let inner = &gpu.0;
        let surfaces = window.surfaces()?;
        // SAFETY: the caller says that the surface is valid.
        let shows = unsafe {
            let (card, family) = (inner.physical, inner.family);
            surfaces.get_physical_device_surface_support(card, family, surface)
        };
        if !shows.named("vkGetPhysicalDeviceSurfaceSupportKHR")? {
            return Err(Error::Invalid("the card cannot show on this window"));
        }
        Ok(window)
    }

    fn surfaces(&self) -> Result<&ash::khr::surface::Instance> {
        let s = self.gpu.0.surface.as_ref();
        s.ok_or(Error::Invalid("made without a window"))
    }

    fn swapchains(&self) -> Result<&ash::khr::swapchain::Device> {
        let s = self.gpu.0.swapchain.as_ref();
        s.ok_or(Error::Invalid("made without a window"))
    }

    /// The next image, in the size of the window. None: nothing to draw now (minimised, or the window changed under us);
    /// ask again with the next frame. Waits for the card when it is three frames behind.
    pub fn begin(&mut self, size: (u32, u32), pace: Pace) -> Result<Option<Frame>> {
        self.gpu.0.alive()?;
        if size.0 == 0 || size.1 == 0 {
            return Ok(None);
        }
        if let Some(ticket) = self.tickets[self.slot] {
            self.gpu.wait(ticket)?;
        }
        let asked = (size, pace);
        if (self.chain.as_ref()).is_none_or(|c| c.stale || c.asked != asked) {
            self.build(asked)?;
        }
        let Some(chain) = &self.chain else {
            return Ok(None);
        };
        let index = match self.held {
            Some(index) => index,
            None => {
                let semaphore = chain.lent[self.slot];
                // SAFETY: the semaphore is free: the card is done with the frame that waited for it. Half a second at most, for
                // a window that shows nothing must not stop the program.
                let got = unsafe {
                    let none = vk::Fence::null();
                    self.swapchains()?
                        .acquire_next_image(chain.raw, 500_000_000, semaphore, none)
                };
                match got {
                    Ok((index, changed)) => {
                        self.held = Some(index);
                        self.mark(changed);
                        index
                    }
                    Err(vk::Result::TIMEOUT | vk::Result::NOT_READY) => return Ok(None),
                    Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                        self.mark(true);
                        return Ok(None);
                    }
                    Err(e) => return Err(Error::Vulkan("vkAcquireNextImageKHR", e)),
                }
            }
        };
        let image = self
            .chain
            .as_ref()
            .and_then(|c| c.images.get(index as usize))
            .ok_or(Error::Invalid("image of the window"))?
            .clone();
        Ok(Some(Frame {
            commands: Commands::new(&self.gpu)?,
            image,
            slot: self.slot,
        }))
    }

    fn mark(&mut self, changed: bool) {
        if let Some(chain) = &mut self.chain {
            chain.stale |= changed;
        }
    }

    /// Sends the frame and shows it. `last`: what the image was used for.
    // ponytail: presents on the caller's thread; the C++ has a thread for it, because some drivers hold the call. Measure first.
    pub fn show(&mut self, frame: Frame, last: Use) -> Result<Ticket> {
        let Frame {
            mut commands,
            image,
            slot,
        } = frame;
        let current = (self.chain.as_ref()).zip(self.held).filter(|(c, i)| {
            slot == self.slot && std::sync::Arc::ptr_eq(&c.images[*i as usize].0, &image.0)
        });
        let Some((chain, index)) = current else {
            return Err(Error::Invalid("frame of a window that changed"));
        };
        commands.transition(&image, last, Use::Shown);
        let (raw, lent, drawn) = (chain.raw, chain.lent[slot], chain.drawn[index as usize]);
        let ticket = commands.submit_with(Some((lent, SHOWN)), Some(drawn))?;
        self.tickets[slot] = Some(ticket);
        self.slot = (slot + 1) % AHEAD;
        self.held = None;
        let (waits, chains, images) = ([drawn], [raw], [index]);
        let info = vk::PresentInfoKHR::default()
            .wait_semaphores(&waits)
            .swapchains(&chains)
            .image_indices(&images);
        let swapchains = self.swapchains()?;
        // SAFETY: the queue is locked; the image was lent and is now drawn.
        let shown = self
            .gpu
            .0
            .with_queue(|queue| unsafe { swapchains.queue_present(queue, &info) });
        match shown {
            Ok(changed) => self.mark(changed),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.mark(true),
            Err(e) => return Err(Error::Vulkan("vkQueuePresentKHR", e)),
        }
        self.sweep();
        Ok(ticket)
    }

    /// One more frame shown: what the window gave up some frames ago goes.
    fn sweep(&mut self) {
        let Some(swapchains) = &self.gpu.0.swapchain else {
            return;
        };
        for r in &mut self.retired {
            r.frames += 1;
        }
        for r in self.retired.extract_if(.., |r| r.frames > AHEAD as u32) {
            destroy(&self.gpu, swapchains, &r);
        }
    }

    fn give_up(&mut self) -> vk::SwapchainKHR {
        self.held = None;
        let Some(c) = self.chain.take() else {
            return vk::SwapchainKHR::null();
        };
        let mut semaphores = c.lent;
        semaphores.extend(c.drawn);
        self.retired.push(Retired {
            raw: c.raw,
            semaphores,
            frames: 0,
        });
        c.raw
    }

    fn build(&mut self, asked: ((u32, u32), Pace)) -> Result<()> {
        let ((width, height), pace) = asked;
        let old = self.give_up();
        let (card, surface) = (self.gpu.0.physical, self.surface);
        let surfaces = self.surfaces()?;
        // SAFETY: questions about a surface that is ours.
        let (caps, formats, modes) = unsafe {
            (
                surfaces
                    .get_physical_device_surface_capabilities(card, surface)
                    .named("vkGetPhysicalDeviceSurfaceCapabilitiesKHR")?,
                surfaces
                    .get_physical_device_surface_formats(card, surface)
                    .named("vkGetPhysicalDeviceSurfaceFormatsKHR")?,
                surfaces
                    .get_physical_device_surface_present_modes(card, surface)
                    .named("vkGetPhysicalDeviceSurfacePresentModesKHR")?,
            )
        };
        let (least, most) = (caps.min_image_extent, caps.max_image_extent);
        let size = if caps.current_extent.width == u32::MAX {
            vk::Extent2D {
                width: width.min(most.width).max(least.width),
                height: height.min(most.height).max(least.height),
            }
        } else {
            caps.current_extent
        };
        if size.width == 0 || size.height == 0 {
            return Ok(()); // minimised
        }
        // No sRGB: the shaders write the values that the monitor gets.
        let plain = [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM];
        let format = formats
            .iter()
            .find(|f| plain.contains(&f.format))
            .or(formats.first())
            .ok_or(Error::Invalid("window without formats"))?;
        let wanted: &[_] = match pace {
            Pace::Vsync => &[],
            Pace::TearFree => &[vk::PresentModeKHR::MAILBOX],
            Pace::Free => &[vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX],
        };
        let mode = wanted.iter().find(|m| modes.contains(m));
        // FIFO is in every card
        let mode = *mode.unwrap_or(&vk::PresentModeKHR::FIFO);
        let count = caps.min_image_count + 2;
        let count = match caps.max_image_count {
            0 => count,
            most => count.min(most),
        };
        let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT
            | (caps.supported_usage_flags
                & (vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC));
        let alpha = [
            vk::CompositeAlphaFlagsKHR::OPAQUE,
            vk::CompositeAlphaFlagsKHR::INHERIT,
            vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
            vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        ]
        .into_iter()
        .find(|a| caps.supported_composite_alpha.contains(*a));
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(size)
            .image_array_layers(1)
            .image_usage(usage)
            .pre_transform(caps.current_transform)
            .composite_alpha(alpha.unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE))
            .present_mode(mode)
            .clipped(true)
            .old_swapchain(old);
        let swapchains = self.swapchains()?;
        // SAFETY: made of what the surface said; the old one is given up and destroyed later.
        let raw = match unsafe { swapchains.create_swapchain(&info, None) } {
            Ok(raw) => raw,
            // it changed again since the question
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Ok(()),
            Err(e) => return Err(Error::Vulkan("vkCreateSwapchainKHR", e)),
        };
        // From here on `give_up` takes it back if something fails.
        let chain = self.chain.insert(Chain {
            raw,
            images: Vec::new(),
            lent: Vec::new(),
            drawn: Vec::new(),
            asked,
            stale: true,
        });
        let device = &self.gpu.0.raw;
        let semaphore = || {
            // SAFETY: plain creation; destroyed with the chain.
            unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
                .named("vkCreateSemaphore")
        };
        let swapchains = self.gpu.0.swapchain.as_ref();
        let swapchains = swapchains.ok_or(Error::Invalid("made without a window"))?;
        // SAFETY: the swapchain was just made.
        let images = unsafe { swapchains.get_swapchain_images(raw) };
        let desc = ImageDesc {
            usage,
            life: Life::Own,
            ..ImageDesc::flat(size.width, size.height, format.format)
        };
        for image in images.named("vkGetSwapchainImagesKHR")? {
            let image = Image::of_window(&self.gpu, image, &desc)?;
            chain.images.push(image);
            chain.drawn.push(semaphore()?);
        }
        for _ in 0..AHEAD {
            chain.lent.push(semaphore()?);
        }
        chain.stale = false;
        Ok(())
    }
}

fn destroy(gpu: &Gpu, swapchains: &ash::khr::swapchain::Device, r: &Retired) {
    // SAFETY: the callers waited until nothing of it is on the card or on its way to the screen.
    unsafe {
        for s in &r.semaphores {
            gpu.0.raw.destroy_semaphore(*s, None);
        }
        swapchains.destroy_swapchain(r.raw, None);
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.give_up();
        // SAFETY: the queue is locked, as a wait for the device asks for.
        let idle = self.gpu.settle().is_ok()
            && (self.gpu.0).with_queue(|_| unsafe { self.gpu.0.raw.device_wait_idle() }.is_ok());
        if !idle {
            return; // a card that stopped answering: left to the end of the process
        }
        if let Some(swapchains) = &self.gpu.0.swapchain {
            for r in &self.retired {
                destroy(&self.gpu, swapchains, r);
            }
        }
        if let Some(surfaces) = &self.gpu.0.surface {
            // SAFETY: ours since `new`, and its swapchains are gone.
            unsafe { surfaces.destroy_surface(self.surface, None) };
        }
    }
}

/// A surface that shows nothing, for tests without a window system (`VK_EXT_headless_surface`).
///
/// # Safety
/// The instance was made with the extension.
#[doc(hidden)]
pub unsafe fn headless_surface(gpu: &Gpu) -> Result<vk::SurfaceKHR> {
    let maker = ash::ext::headless_surface::Instance::new(&gpu.0.entry, &gpu.0.instance);
    let info = vk::HeadlessSurfaceCreateInfoEXT::default();
    // SAFETY: the caller says that the extension is there.
    unsafe { maker.create_headless_surface(&info, None) }.named("vkCreateHeadlessSurfaceEXT")
}
