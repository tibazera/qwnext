//! The device, the memory and what lies in it. All that is made here is destroyed by who asked for it.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};

use ash::{khr, vk};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use crate::Error;

/// Memory is taken from the driver in pieces of this size, or of one thing when it is larger.
const BLOCK: u64 = 32 << 20;
/// The sets of one pool.
const SETS: u32 = 256;

/// Says what was being done when Vulkan refused.
pub(crate) trait During<T> {
    fn during(self, what: &'static str) -> Result<T, Error>;
}

impl<T> During<T> for Result<T, vk::Result> {
    fn during(self, what: &'static str) -> Result<T, Error> {
        self.map_err(|result| Error::Vulkan { what, result })
    }
}

pub(crate) struct Gpu {
    // the library must stay loaded while the rest is used
    _entry: ash::Entry,
    instance: ash::Instance,
    surfaces: khr::surface::Instance,
    /// Null without a window.
    pub surface: vk::SurfaceKHR,
    pub physical: vk::PhysicalDevice,
    pub device: ash::Device,
    pub swapchains: khr::swapchain::Device,
    pub queue: vk::Queue,
    pub commands: vk::CommandPool,
    pub name: String,
    pub anisotropy: f32,
    /// The shader of one pipeline may run once for 2x2 pixels, where the picture is soft anyway.
    pub coarse: bool,
    /// How many samples a pixel can have, as flags.
    samples: vk::SampleCountFlags,
    /// The longest side of an image.
    pub longest: u32,
    memory: vk::PhysicalDeviceMemoryProperties,
    /// What each thing in memory begins at a multiple of.
    granularity: u64,
    pub picture_layout: vk::DescriptorSetLayout,
    pub uniform_layout: vk::DescriptorSetLayout,
}

struct Choice {
    physical: vk::PhysicalDevice,
    family: u32,
    rank: u32,
    name: String,
    limits: vk::PhysicalDeviceLimits,
    anisotropy: bool,
    coarse: bool,
}

impl Gpu {
    pub fn new(window: Option<(RawDisplayHandle, RawWindowHandle)>) -> Result<Gpu, Error> {
        // SAFETY: loads the system's Vulkan library, which is made to be loaded by any program.
        let entry = unsafe { ash::Entry::load() }.map_err(|e| Error::NoVulkan(e.to_string()))?;
        let app = vk::ApplicationInfo::default()
            .application_name(c"QWNext")
            .api_version(vk::API_VERSION_1_3);
        let mut extensions: Vec<*const c_char> = Vec::new();
        if let Some((display, _)) = window {
            let wanted = ash_window::enumerate_required_extensions(display);
            extensions.extend(wanted.during("the extensions of the window")?);
        }
        let mut layers: Vec<*const c_char> = Vec::new();
        if std::env::var_os("QWNEXT_VALIDATION").is_some() {
            layers.push(c"VK_LAYER_KHRONOS_validation".as_ptr());
        }
        let info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_extension_names(&extensions)
            .enabled_layer_names(&layers);
        // SAFETY: the names are static strings, and `info` lives through the call.
        let instance = unsafe { entry.create_instance(&info, None) }.during("the instance")?;
        let surfaces = khr::surface::Instance::new(&entry, &instance);
        let mut gpu = Unfinished {
            instance: Some(instance),
            surfaces,
            surface: vk::SurfaceKHR::null(),
        };
        let Some(instance) = gpu.instance.clone() else {
            return Err(Error::NoDevice);
        };
        if let Some((display, window)) = window {
            // SAFETY: the handles are of a window that its owner keeps open while the renderer lives (`Renderer::new`).
            let made =
                unsafe { ash_window::create_surface(&entry, &instance, display, window, None) };
            gpu.surface = made.during("the surface of the window")?;
        }
        let choice = gpu.choose(&instance)?;

        let priority = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(choice.family)
            .queue_priorities(&priority)];
        let mut newer = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let features = vk::PhysicalDeviceFeatures::default().sampler_anisotropy(choice.anisotropy);
        let mut extensions = Vec::new();
        if window.is_some() {
            extensions.push(khr::swapchain::NAME.as_ptr());
        }
        let mut rate = vk::PhysicalDeviceFragmentShadingRateFeaturesKHR::default()
            .pipeline_fragment_shading_rate(true);
        if choice.coarse {
            extensions.push(khr::fragment_shading_rate::NAME.as_ptr());
        }
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&extensions)
            .enabled_features(&features)
            .push_next(&mut newer);
        let info = if choice.coarse {
            info.push_next(&mut rate)
        } else {
            info
        };
        // SAFETY: `choose` saw that the device has the version, the queue and the extension; `info` lives through the call.
        let device = unsafe { instance.create_device(choice.physical, &info, None) };
        let device = device.during("the device")?;
        // SAFETY: the family and the number are those the device was made with.
        let queue = unsafe { device.get_device_queue(choice.family, 0) };
        // SAFETY: the physical device is of this instance.
        let memory = unsafe { instance.get_physical_device_memory_properties(choice.physical) };
        let limits = choice.limits;
        let align = limits
            .buffer_image_granularity
            .max(limits.min_uniform_buffer_offset_alignment);
        let mut gpu = Gpu {
            swapchains: khr::swapchain::Device::new(&instance, &device),
            surface: std::mem::take(&mut gpu.surface),
            surfaces: gpu.surfaces.clone(),
            instance: gpu.instance.take().unwrap_or(instance),
            _entry: entry,
            physical: choice.physical,
            device,
            queue,
            commands: vk::CommandPool::null(),
            name: choice.name,
            anisotropy: if choice.anisotropy {
                limits.max_sampler_anisotropy
            } else {
                1.0
            },
            coarse: choice.coarse,
            samples: limits.framebuffer_color_sample_counts
                & limits.framebuffer_depth_sample_counts,
            longest: limits.max_image_dimension2_d,
            memory,
            granularity: align,
            picture_layout: vk::DescriptorSetLayout::null(),
            uniform_layout: vk::DescriptorSetLayout::null(),
        };
        let info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(choice.family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        // SAFETY: the family is one of the device's.
        gpu.commands =
            unsafe { gpu.device.create_command_pool(&info, None) }.during("the command pool")?;
        gpu.picture_layout = gpu.layout(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)?;
        gpu.uniform_layout = gpu.layout(vk::DescriptorType::UNIFORM_BUFFER)?;
        Ok(gpu)
    }

    /// The most samples for each pixel that it can, up to `wanted`.
    pub fn samples(&self, wanted: u32) -> vk::SampleCountFlags {
        let mut most = 1;
        while most * 2 <= wanted && self.samples.as_raw() & (most * 2) != 0 {
            most *= 2;
        }
        vk::SampleCountFlags::from_raw(most)
    }

    fn layout(&self, kind: vk::DescriptorType) -> Result<vk::DescriptorSetLayout, Error> {
        let bindings = [vk::DescriptorSetLayoutBinding::default()
            .descriptor_type(kind)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
        let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        // SAFETY: `info` and what it points to live through the call.
        unsafe { self.device.create_descriptor_set_layout(&info, None) }.during("a set layout")
    }

    pub fn wait(&self) {
        // SAFETY: only this thread uses the device. A lost device has nothing to wait for.
        _ = unsafe { self.device.device_wait_idle() };
    }

    /// What the surface can do now: its size and number of images, its formats, and how it shows them.
    #[allow(clippy::type_complexity)]
    pub fn surface_abilities(
        &self,
    ) -> Result<
        (
            vk::SurfaceCapabilitiesKHR,
            Vec<vk::SurfaceFormatKHR>,
            Vec<vk::PresentModeKHR>,
        ),
        Error,
    > {
        let (s, device, surface) = (&self.surfaces, self.physical, self.surface);
        // SAFETY: the surface and the physical device are of the same instance, and alive.
        unsafe {
            Ok((
                s.get_physical_device_surface_capabilities(device, surface)
                    .during("the size of the surface")?,
                s.get_physical_device_surface_formats(device, surface)
                    .during("the formats of the surface")?,
                s.get_physical_device_surface_present_modes(device, surface)
                    .during("the ways to show the surface")?,
            ))
        }
    }

    pub fn view(
        &self,
        image: vk::Image,
        format: vk::Format,
        aspect: vk::ImageAspectFlags,
        mips: u32,
        kind: vk::ImageViewType,
    ) -> Result<vk::ImageView, Error> {
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(aspect)
            .level_count(mips)
            .layer_count(vk::REMAINING_ARRAY_LAYERS);
        let mut channels = vk::ComponentMapping::default();
        if format == vk::Format::R8_UNORM {
            let one = vk::ComponentSwizzle::R; // a single value is a grey
            channels = vk::ComponentMapping {
                r: one,
                g: one,
                b: one,
                a: one,
            };
        }
        let info = vk::ImageViewCreateInfo::default()
            .components(channels)
            .image(image)
            .view_type(kind)
            .format(format)
            .subresource_range(range);
        // SAFETY: the image is alive and was made with this format and these levels.
        unsafe { self.device.create_image_view(&info, None) }.during("an image view")
    }

    /// Runs commands and waits until they are done.
    pub fn run(&self, record: impl FnOnce(vk::CommandBuffer)) -> Result<(), Error> {
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.commands)
            .command_buffer_count(1);
        let begin = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: the pool is alive and used by this thread alone; the buffer is freed only after the queue is idle.
        unsafe {
            let all = self.device.allocate_command_buffers(&info);
            let all = all.during("a command buffer")?;
            let result = (|| {
                self.device.begin_command_buffer(all[0], &begin)?;
                record(all[0]);
                self.device.end_command_buffer(all[0])?;
                let submit = [vk::SubmitInfo::default().command_buffers(&all)];
                self.device
                    .queue_submit(self.queue, &submit, vk::Fence::null())?;
                self.device.queue_wait_idle(self.queue)
            })();
            self.device.free_command_buffers(self.commands, &all);
            result.during("a copy to the GPU")
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        self.wait();
        // SAFETY: the owner has destroyed the rest before; these go in the reverse order of their making.
        unsafe {
            for layout in [self.picture_layout, self.uniform_layout] {
                self.device.destroy_descriptor_set_layout(layout, None);
            }
            self.device.destroy_command_pool(self.commands, None);
            self.device.destroy_device(None);
            // without a window the instance does not even know the call
            if self.surface != vk::SurfaceKHR::null() {
                self.surfaces.destroy_surface(self.surface, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

/// An instance without a device yet: destroyed if none is found.
struct Unfinished {
    instance: Option<ash::Instance>,
    surfaces: khr::surface::Instance,
    surface: vk::SurfaceKHR,
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(instance) = &self.instance {
            // SAFETY: nothing else was made from them.
            unsafe {
                if self.surface != vk::SurfaceKHR::null() {
                    self.surfaces.destroy_surface(self.surface, None);
                }
                instance.destroy_instance(None);
            }
        }
    }
}

impl Unfinished {
    fn choose(&self, instance: &ash::Instance) -> Result<Choice, Error> {
        // SAFETY: the instance is alive.
        let all = unsafe { instance.enumerate_physical_devices() }.during("the list of GPUs")?;
        let able = all.into_iter().filter_map(|d| self.judge(instance, d));
        able.max_by_key(|c| c.rank).ok_or(Error::NoDevice)
    }

    /// `None`: it cannot do what we need.
    fn judge(&self, instance: &ash::Instance, physical: vk::PhysicalDevice) -> Option<Choice> {
        // SAFETY: the physical device is of this instance, and so is the surface.
        unsafe {
            let about = instance.get_physical_device_properties(physical);
            if about.api_version < vk::API_VERSION_1_3 {
                return None;
            }
            let features = instance.get_physical_device_features(physical);
            let families = instance.get_physical_device_queue_family_properties(physical);
            let family = (0..).zip(&families).find(|&(i, f)| {
                let shows = || {
                    self.surfaces
                        .get_physical_device_surface_support(physical, i, self.surface)
                };
                f.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && (self.surface == vk::SurfaceKHR::null() || shows().unwrap_or(false))
            })?;
            let known = instance.enumerate_device_extension_properties(physical);
            let known = known.unwrap_or_default();
            let has = |name: &CStr| (known.iter()).any(|e| e.extension_name_as_c_str() == Ok(name));
            if self.surface != vk::SurfaceKHR::null() && !has(khr::swapchain::NAME) {
                return None;
            }
            let mut rate = vk::PhysicalDeviceFragmentShadingRateFeaturesKHR::default();
            if has(khr::fragment_shading_rate::NAME) {
                let mut all = vk::PhysicalDeviceFeatures2::default().push_next(&mut rate);
                instance.get_physical_device_features2(physical, &mut all);
            }
            Some(Choice {
                physical,
                family: family.0,
                rank: match about.device_type {
                    vk::PhysicalDeviceType::DISCRETE_GPU => 3,
                    vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
                    vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
                    _ => 0,
                },
                name: about
                    .device_name_as_c_str()
                    .map(CStr::to_string_lossy)
                    .unwrap_or_default()
                    .into_owned(),
                limits: about.limits,
                anisotropy: features.sampler_anisotropy == vk::TRUE,
                coarse: rate.pipeline_fragment_shading_rate == vk::TRUE,
            })
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Buffer {
    pub buffer: vk::Buffer,
    pub size: u64,
    /// Where we write it; null when it is only the GPU's.
    map: *mut u8,
}

impl Buffer {
    pub const NONE: Buffer = Buffer {
        buffer: vk::Buffer::null(),
        size: 0,
        map: std::ptr::null_mut(),
    };

    /// Writes as much as there is room for. The GPU must not be reading it: each frame in flight has a part of its own.
    pub fn write(&self, at: u64, bytes: &[u8]) {
        let room = self.size.saturating_sub(at) as usize;
        let size = bytes.len().min(room);
        if !self.map.is_null() {
            // SAFETY: the memory is mapped for `self.size` bytes, and `at + size` is within them.
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.map.add(at as usize), size);
            }
        }
    }

    pub fn read(&self) -> Vec<u8> {
        if self.map.is_null() {
            return Vec::new();
        }
        // SAFETY: the memory is mapped for `self.size` bytes, and was filled by a copy that is over.
        unsafe { std::slice::from_raw_parts(self.map, self.size as usize) }.to_vec()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Image {
    pub image: vk::Image,
    pub view: vk::ImageView,
}

struct Block {
    memory: vk::DeviceMemory,
    kind: u32,
    size: u64,
    used: u64,
    map: *mut u8,
}

/// Things that live and go together: all of a map, or all that depends on the size of the window.
#[derive(Default)]
pub(crate) struct Store {
    blocks: Vec<Block>,
    images: Vec<Image>,
    buffers: Vec<vk::Buffer>,
    pools: Vec<vk::DescriptorPool>,
    /// What is left in the last pool.
    sets_left: u32,
}

impl Store {
    fn take(
        &mut self,
        gpu: &Gpu,
        need: vk::MemoryRequirements,
        wanted: vk::MemoryPropertyFlags,
    ) -> Result<(vk::DeviceMemory, u64, *mut u8), Error> {
        let kinds = &gpu.memory.memory_types[..gpu.memory.memory_type_count as usize];
        let fits = |i: usize, flags| {
            need.memory_type_bits & (1 << i) != 0 && kinds[i].property_flags.contains(flags)
        };
        let kind = (0..kinds.len()).find(|&i| fits(i, wanted));
        let kind = kind.ok_or(Error::NoMemory)? as u32;
        let align = need.alignment.max(gpu.granularity).max(1);
        let ours = wanted.contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
        let found = self.blocks.iter_mut().find_map(|b| {
            let at = b.used.next_multiple_of(align);
            // where the GPU has no memory of its own, both uses are of one kind, but only some of the blocks are mapped
            let same = b.kind == kind && b.map.is_null() != ours;
            (same && at + need.size <= b.size).then_some((b, at))
        });
        if let Some((b, at)) = found {
            b.used = at + need.size;
            let map = b.map.wrapping_add(at as usize);
            let map = if b.map.is_null() { b.map } else { map };
            return Ok((b.memory, at, map));
        }
        let size = need.size.max(BLOCK);
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(size)
            .memory_type_index(kind);
        // SAFETY: the type is one of the device's; the memory is mapped once, and freed after all that lies in it.
        unsafe {
            let memory = gpu.device.allocate_memory(&info, None);
            let memory = memory.map_err(|_| Error::NoMemory)?;
            let mut map = std::ptr::null_mut();
            if ours {
                let flags = vk::MemoryMapFlags::empty();
                let mapped = gpu.device.map_memory(memory, 0, vk::WHOLE_SIZE, flags);
                map = match mapped {
                    Ok(map) => map.cast(),
                    Err(result) => {
                        gpu.device.free_memory(memory, None);
                        return Err(result).during("mapping memory");
                    }
                };
            }
            self.blocks.push(Block {
                memory,
                kind,
                size,
                used: need.size,
                map,
            });
            Ok((memory, 0, map))
        }
    }

    /// `ours`: in memory that we write; else only copies fill it.
    pub fn buffer(
        &mut self,
        gpu: &Gpu,
        size: u64,
        usage: vk::BufferUsageFlags,
        ours: bool,
    ) -> Result<Buffer, Error> {
        let info = vk::BufferCreateInfo::default()
            .size(size.max(1))
            .usage(usage | vk::BufferUsageFlags::TRANSFER_DST);
        let flags = if ours {
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT
        } else {
            vk::MemoryPropertyFlags::DEVICE_LOCAL
        };
        // SAFETY: the buffer is bound once, to a place of its own that has room for it.
        unsafe {
            let buffer = gpu.device.create_buffer(&info, None).during("a buffer")?;
            self.buffers.push(buffer);
            let need = gpu.device.get_buffer_memory_requirements(buffer);
            let (memory, at, map) = self.take(gpu, need, flags)?;
            gpu.device
                .bind_buffer_memory(buffer, memory, at)
                .during("binding a buffer")?;
            Ok(Buffer {
                buffer,
                size: size.max(1),
                map,
            })
        }
    }

    pub fn image(
        &mut self,
        gpu: &Gpu,
        size: [u32; 2],
        mips: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
    ) -> Result<Image, Error> {
        let one = vk::SampleCountFlags::TYPE_1;
        self.sampled_image(gpu, size, mips, format, usage, one)
    }

    /// With several samples for each pixel.
    pub fn sampled_image(
        &mut self,
        gpu: &Gpu,
        [width, height]: [u32; 2],
        mips: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        samples: vk::SampleCountFlags,
    ) -> Result<Image, Error> {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(mips)
            .array_layers(1)
            .samples(samples)
            .usage(usage);
        self.any_image(gpu, &info, vk::ImageViewType::TYPE_2D)
    }

    /// Of the six sides of a cube, each square.
    pub fn cube(&mut self, gpu: &Gpu, side: u32, mips: u32) -> Result<Image, Error> {
        let info = vk::ImageCreateInfo::default()
            .flags(vk::ImageCreateFlags::CUBE_COMPATIBLE)
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .extent(vk::Extent3D {
                width: side,
                height: side,
                depth: 1,
            })
            .mip_levels(mips)
            .array_layers(6)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST);
        self.any_image(gpu, &info, vk::ImageViewType::CUBE)
    }

    /// Two values in each point of a block.
    pub fn solid(&mut self, gpu: &Gpu, side: u32) -> Result<Image, Error> {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_3D)
            .format(vk::Format::R8G8_UNORM)
            .extent(vk::Extent3D {
                width: side,
                height: side,
                depth: side,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST);
        self.any_image(gpu, &info, vk::ImageViewType::TYPE_3D)
    }

    fn any_image(
        &mut self,
        gpu: &Gpu,
        info: &vk::ImageCreateInfo<'_>,
        kind: vk::ImageViewType,
    ) -> Result<Image, Error> {
        let aspect = if info
            .usage
            .contains(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
        {
            vk::ImageAspectFlags::DEPTH
        } else {
            vk::ImageAspectFlags::COLOR
        };
        // SAFETY: the image is bound once, to a place of its own that has room for it.
        let image = unsafe {
            let image = gpu.device.create_image(info, None).during("an image")?;
            self.images.push(Image {
                image,
                view: vk::ImageView::null(),
            });
            let need = gpu.device.get_image_memory_requirements(image);
            let (memory, at, _) = self.take(gpu, need, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
            let bound = gpu.device.bind_image_memory(image, memory, at);
            bound.during("binding an image")?;
            image
        };
        let view = gpu.view(image, info.format, aspect, info.mip_levels, kind)?;
        if let Some(last) = self.images.last_mut() {
            last.view = view;
        }
        Ok(Image { image, view })
    }

    fn set(
        &mut self,
        gpu: &Gpu,
        layout: vk::DescriptorSetLayout,
    ) -> Result<vk::DescriptorSet, Error> {
        if self.sets_left == 0 {
            let sizes = [
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                vk::DescriptorType::UNIFORM_BUFFER,
            ]
            .map(|ty| vk::DescriptorPoolSize {
                ty,
                descriptor_count: SETS,
            });
            let info = vk::DescriptorPoolCreateInfo::default()
                .max_sets(SETS)
                .pool_sizes(&sizes);
            // SAFETY: `info` lives through the call.
            let pool = unsafe { gpu.device.create_descriptor_pool(&info, None) };
            self.pools.push(pool.during("a descriptor pool")?);
            self.sets_left = SETS;
        }
        let pool = self.pools.last().copied().unwrap_or_default();
        let layouts = [layout];
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        // SAFETY: the pool has room: `sets_left` counts what was taken.
        let sets = unsafe { gpu.device.allocate_descriptor_sets(&info) };
        self.sets_left -= 1;
        Ok(sets.during("a descriptor set")?[0])
    }

    pub fn picture_set(
        &mut self,
        gpu: &Gpu,
        view: vk::ImageView,
        sampler: vk::Sampler,
    ) -> Result<vk::DescriptorSet, Error> {
        let set = self.set(gpu, gpu.picture_layout)?;
        write_picture(gpu, set, view, sampler);
        Ok(set)
    }

    pub fn uniform_set(
        &mut self,
        gpu: &Gpu,
        buffer: Buffer,
        at: u64,
        size: u64,
    ) -> Result<vk::DescriptorSet, Error> {
        let set = self.set(gpu, gpu.uniform_layout)?;
        let what = [vk::DescriptorBufferInfo::default()
            .buffer(buffer.buffer)
            .offset(at)
            .range(size)];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(set)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .buffer_info(&what);
        // SAFETY: the set is new, so no frame uses it; the buffer is alive and holds the range.
        unsafe { gpu.device.update_descriptor_sets(&[write], &[]) };
        Ok(set)
    }

    /// The GPU must be done with all of it.
    pub fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: the caller waited for the device; the memory goes after what lies in it.
        unsafe {
            for pool in self.pools.drain(..) {
                gpu.device.destroy_descriptor_pool(pool, None);
            }
            for i in self.images.drain(..) {
                gpu.device.destroy_image_view(i.view, None);
                gpu.device.destroy_image(i.image, None);
            }
            for buffer in self.buffers.drain(..) {
                gpu.device.destroy_buffer(buffer, None);
            }
            for block in self.blocks.drain(..) {
                gpu.device.free_memory(block.memory, None);
            }
        }
        self.sets_left = 0;
    }
}

/// What `set` shows. No frame on its way may use it.
pub(crate) fn write_picture(
    gpu: &Gpu,
    set: vk::DescriptorSet,
    view: vk::ImageView,
    sampler: vk::Sampler,
) {
    let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    write_picture_in(gpu, set, view, sampler, read);
}

/// The same of an image that is read in another layout.
pub(crate) fn write_picture_in(
    gpu: &Gpu,
    set: vk::DescriptorSet,
    view: vk::ImageView,
    sampler: vk::Sampler,
    layout: vk::ImageLayout,
) {
    let what = [vk::DescriptorImageInfo::default()
        .image_view(view)
        .sampler(sampler)
        .image_layout(layout)];
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .image_info(&what);
    // SAFETY: no frame uses the set, as the caller sees to; the view and the sampler are alive.
    unsafe { gpu.device.update_descriptor_sets(&[write], &[]) };
}

/// From one use of an image to the next: waits for all that came before.
pub(crate) fn turn(
    gpu: &Gpu,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    aspect: vk::ImageAspectFlags,
    from: vk::ImageLayout,
    to: vk::ImageLayout,
) {
    let all = vk::PipelineStageFlags2::ALL_COMMANDS;
    let barrier = [vk::ImageMemoryBarrier2::default()
        .src_stage_mask(all)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(all)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
        .old_layout(from)
        .new_layout(to)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(aspect)
                .level_count(vk::REMAINING_MIP_LEVELS)
                .layer_count(vk::REMAINING_ARRAY_LAYERS),
        )];
    let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
    // SAFETY: `cmd` is being recorded, outside of rendering; the image is alive.
    unsafe { gpu.device.cmd_pipeline_barrier2(cmd, &info) };
}

/// What comes after waits for all the writes before, also those of the last frame; and the host sees them once a fence says so.
pub(crate) fn settle(gpu: &Gpu, cmd: vk::CommandBuffer) {
    let all = vk::PipelineStageFlags2::ALL_COMMANDS;
    let barrier = [vk::MemoryBarrier2::default()
        .src_stage_mask(all)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(all | vk::PipelineStageFlags2::HOST)
        .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::HOST_READ)];
    let info = vk::DependencyInfo::default().memory_barriers(&barrier);
    // SAFETY: `cmd` is being recorded, outside of rendering.
    unsafe { gpu.device.cmd_pipeline_barrier2(cmd, &info) };
}

/// Copies on their way to the GPU's own memory. They go together, before the next frame.
#[derive(Default)]
pub(crate) struct Uploads {
    bytes: Vec<u8>,
    buffers: Vec<(vk::Buffer, vk::BufferCopy)>,
    images: Vec<(vk::Image, Vec<vk::BufferImageCopy>)>,
}

impl Uploads {
    fn stage(&mut self, bytes: &[u8]) -> u64 {
        // copies must begin at a multiple of a texel, at most 4 bytes here
        self.bytes.resize(self.bytes.len().next_multiple_of(16), 0);
        self.bytes.extend_from_slice(bytes);
        (self.bytes.len() - bytes.len()) as u64
    }

    pub fn buffer(&mut self, to: Buffer, bytes: &[u8]) {
        let copy = vk::BufferCopy {
            src_offset: self.stage(bytes),
            dst_offset: 0,
            size: (bytes.len() as u64).min(to.size),
        };
        if copy.size > 0 {
            self.buffers.push((to.buffer, copy));
        }
    }

    /// All the levels of an image, each half the size of the one before.
    pub fn image(&mut self, to: Image, [width, height]: [u32; 2], levels: &[Vec<u8>]) {
        let copies = (0..).zip(levels).map(|(level, bytes)| {
            let at = self.stage(bytes);
            image_copy(at, [width >> level, height >> level], level, 0)
        });
        let copies = copies.collect();
        self.images.push((to.image, copies));
    }

    /// All the levels of the six sides of a cube.
    pub fn cube(&mut self, to: Image, side: u32, faces: &[Vec<Vec<u8>>]) {
        let mut copies = Vec::new();
        for (face, levels) in (0..6).zip(faces) {
            for (level, bytes) in (0..).zip(levels) {
                let at = self.stage(bytes);
                let mut copy = image_copy(at, [side >> level; 2], level, 0);
                copy.image_subresource.base_array_layer = face;
                copies.push(copy);
            }
        }
        self.images.push((to.image, copies));
    }

    pub fn solid(&mut self, to: Image, side: u32, bytes: &[u8]) {
        let mut copy = image_copy(self.stage(bytes), [side; 2], 0, 0);
        copy.image_extent.depth = side;
        self.images.push((to.image, vec![copy]));
    }

    pub fn flush(&mut self, gpu: &Gpu) -> Result<(), Error> {
        if self.buffers.is_empty() && self.images.is_empty() {
            return Ok(());
        }
        let todo = std::mem::take(self);
        let mut store = Store::default();
        let size = todo.bytes.len() as u64;
        let result = store
            .buffer(gpu, size, vk::BufferUsageFlags::TRANSFER_SRC, true)
            .and_then(|staging| {
                staging.write(0, &todo.bytes);
                gpu.run(|cmd| todo.record(gpu, cmd, staging))
            });
        gpu.wait();
        store.destroy(gpu);
        result
    }

    fn record(&self, gpu: &Gpu, cmd: vk::CommandBuffer, staging: Buffer) {
        use vk::ImageLayout as Layout;
        for (to, copy) in &self.buffers {
            // SAFETY: both buffers are alive until `run` returns, and hold what is copied.
            unsafe {
                gpu.device
                    .cmd_copy_buffer(cmd, staging.buffer, *to, std::slice::from_ref(copy));
            }
        }
        let color = vk::ImageAspectFlags::COLOR;
        for (to, copies) in &self.images {
            let write = Layout::TRANSFER_DST_OPTIMAL;
            turn(gpu, cmd, *to, color, Layout::UNDEFINED, write);
            // SAFETY: as above; the regions are the levels of this image.
            unsafe {
                gpu.device
                    .cmd_copy_buffer_to_image(cmd, staging.buffer, *to, write, copies);
            }
            turn(
                gpu,
                cmd,
                *to,
                color,
                write,
                Layout::SHADER_READ_ONLY_OPTIMAL,
            );
        }
    }
}

/// `at`: where in the buffer; `row`: the first row of the image that is written.
pub(crate) fn image_copy(
    at: u64,
    [width, height]: [u32; 2],
    level: u32,
    row: u32,
) -> vk::BufferImageCopy {
    let mut copy = part_copy(at, [0, row, width.max(1), height.max(1)]);
    copy.image_subresource.mip_level = level;
    copy
}

/// The same of a part (x, y, width, height) of the first level.
pub(crate) fn part_copy(at: u64, [x, y, width, height]: [u32; 4]) -> vk::BufferImageCopy {
    vk::BufferImageCopy::default()
        .buffer_offset(at)
        .image_subresource(
            vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1),
        )
        .image_offset(vk::Offset3D {
            x: x as i32,
            y: y as i32,
            z: 0,
        })
        .image_extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
}
