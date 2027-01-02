//! The card, its queue, and when things may be destroyed.
#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::memory::{Ask, Life, Memory, Place};
use crate::{Error, Named, Result, lock, vk};

#[derive(Clone, Debug, Default)]
pub struct GpuOptions {
    /// Khronos validation and synchronization validation: see [`Gpu::validation_messages`].
    pub validation: bool,
    /// Which card, in the order of [`Gpu::names`]; none, or one that cannot: the best.
    pub device: Option<usize>,
    /// What the window system needs to make a surface. None: nothing is ever shown.
    pub instance_extensions: Vec<CString>,
}

/// A submission: [`Gpu::wait`] for it, or ask whether it is [`Gpu::done`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ticket(pub(crate) u64);

/// What is destroyed once the card is done with it.
pub(crate) enum Garbage {
    #[cfg(fsr2)]
    Temporal(usize),
    Buffer(vk::Buffer, Option<Place>, Life),
    Image(vk::Image, Option<Place>, Life),
    View(vk::ImageView),
    Sampler(vk::Sampler),
    Pipeline(vk::Pipeline, vk::PipelineLayout),
    SetLayout(vk::DescriptorSetLayout),
    Set(vk::DescriptorPool, vk::DescriptorSet),
}

pub(crate) struct Recorder {
    pub pool: vk::CommandPool,
    pub cmd: vk::CommandBuffer,
}

/// Recordings count up. Something dropped while the newest was `n` may be used by any recording up to `n` and by none
/// after it: it goes once all of those are over.
#[derive(Default)]
struct Running {
    begun: u64,
    submitted: u64,
    open: Vec<(u64, Option<(u64, Recorder)>)>, // its number; once submitted, its ticket and what it was recorded with
    garbage: VecDeque<(u64, Garbage)>,
    idle: Vec<Recorder>,
}

pub(crate) struct Inner {
    pub entry: ash::Entry, // the library stays loaded
    pub instance: ash::Instance,
    debug: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    messages: Box<AtomicU32>, // written by the messenger
    pub physical: vk::PhysicalDevice,
    pub raw: ash::Device,
    pub family: u32,
    queue: Mutex<vk::Queue>,
    timeline: vk::Semaphore, // the ticket of the newest submission that is over
    running: Mutex<Running>,
    memory: Mutex<Memory>,
    sets: Mutex<Vec<vk::DescriptorPool>>,
    dead: AtomicBool,
    names: Vec<String>,
    name: String,
    pub surface: Option<ash::khr::surface::Instance>,
    pub swapchain: Option<ash::khr::swapchain::Device>,
    features: vk::PhysicalDeviceFeatures,
    pub limits: vk::PhysicalDeviceLimits,
    depth: vk::Format,
    video_memory: u64,
}

#[derive(Clone)]
pub struct Gpu(pub(crate) Arc<Inner>);

unsafe extern "system" fn on_message(
    _: vk::DebugUtilsMessageSeverityFlagsEXT,
    kind: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    count: *mut c_void,
) -> vk::Bool32 {
    // SAFETY: the driver gives a valid message, and `count` is `Inner::messages`, which outlives the messenger.
    let (text, count) = unsafe {
        let text = (*data).message_as_c_str().unwrap_or_default();
        (text.to_string_lossy(), &*count.cast::<AtomicU32>())
    };
    // The loader announces layers forced on by VK_LOADER_LAYERS_ENABLE; that is not a problem.
    let forced = kind == vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
        && text.contains("VK_LOADER_LAYERS_ENABLE");
    // Layers as old as 1.3.275 (Ubuntu 24.04) see no order between the draws of a pass and the resolve of its depth at its
    // end; 1.4.350 accepts the same commands.
    let resolve = text.contains("SYNC-HAZARD-READ-AFTER-WRITE")
        && text.contains("pDepthAttachment")
        && text.contains("during resolve with resolveMode");
    if !forced && !resolve {
        count.fetch_add(1, Ordering::Relaxed);
        eprintln!("vulkan: {text}");
    }
    vk::FALSE
}

/// Destroys the instance if what follows its making fails.
struct Half(Option<ash::Instance>);

impl Drop for Half {
    fn drop(&mut self) {
        if let Some(instance) = &self.0 {
            // SAFETY: nothing made from it is left.
            unsafe { instance.destroy_instance(None) }
        }
    }
}

struct Picked {
    physical: vk::PhysicalDevice,
    family: u32,
    names: Vec<String>,
}

/// A discrete card first, then one in the processor, then anything (lavapipe in the tests).
fn pick(instance: &ash::Instance, asked: Option<usize>) -> Result<Picked> {
    // SAFETY: plain questions about the instance and its cards.
    let cards =
        unsafe { instance.enumerate_physical_devices() }.named("vkEnumeratePhysicalDevices")?;
    let (mut best, mut names, mut seen) = (None, Vec::new(), String::new());
    for (i, card) in cards.into_iter().enumerate() {
        // SAFETY: as above.
        let (p, families) = unsafe {
            (
                instance.get_physical_device_properties(card),
                instance.get_physical_device_queue_family_properties(card),
            )
        };
        let name = p.device_name_as_c_str().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        if p.api_version < vk::API_VERSION_1_3 {
            let (major, minor) = (
                vk::api_version_major(p.api_version),
                vk::api_version_minor(p.api_version),
            );
            seen += &format!("\n{name}: Vulkan {major}.{minor}");
            names.push(String::new());
            continue;
        }
        names.push(name);
        let score = match p.device_type {
            _ if asked == Some(i) => 9,
            vk::PhysicalDeviceType::DISCRETE_GPU => 3,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
            _ => 1,
        };
        let draws = |f: &vk::QueueFamilyProperties| {
            f.queue_flags
                .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
        };
        if let Some(family) = families.iter().position(draws)
            && best.is_none_or(|(before, _, _)| score > before)
        {
            best = Some((score, card, family as u32));
        }
    }
    let (_, physical, family) = best.ok_or(Error::NoCard(seen))?;
    Ok(Picked {
        physical,
        family,
        names,
    })
}

impl Gpu {
    pub fn new(options: &GpuOptions) -> Result<Self> {
        // SAFETY: loads the system's own Vulkan library; it stays loaded as long as `Inner`.
        let entry = unsafe { ash::Entry::load() }.map_err(|e| Error::NoVulkan(e.to_string()))?;
        let messages = Box::new(AtomicU32::new(0));
        let app = vk::ApplicationInfo::default()
            .application_name(c"QWNext")
            .api_version(vk::API_VERSION_1_3);
        let mut extensions: Vec<_> = options
            .instance_extensions
            .iter()
            .map(|e| e.as_ptr())
            .collect();
        let layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];
        let mut messenger = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                    | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(on_message))
            .user_data(std::ptr::from_ref(&*messages).cast_mut().cast());
        let checks = [vk::ValidationFeatureEnableEXT::SYNCHRONIZATION_VALIDATION];
        let mut features =
            vk::ValidationFeaturesEXT::default().enabled_validation_features(&checks);
        let mut info = vk::InstanceCreateInfo::default().application_info(&app);
        if options.validation {
            extensions.push(ash::ext::debug_utils::NAME.as_ptr());
            extensions.push(ash::ext::validation_features::NAME.as_ptr());
            info = info
                .enabled_layer_names(&layers)
                .push_next(&mut features)
                .push_next(&mut messenger);
        }
        let info = info.enabled_extension_names(&extensions);
        // SAFETY: every name and structure above lives until the call returns.
        let instance = unsafe { entry.create_instance(&info, None) }.named("vkCreateInstance")?;
        let mut half = Half(Some(instance.clone()));
        let picked = pick(&instance, options.device)?;
        let shows = !options.instance_extensions.is_empty();
        let (raw, features) = Self::open(&instance, &picked, shows)?;

        // From here on `Inner` destroys what was made.
        half.0 = None;
        // SAFETY: questions about the card, and the queue made with the device.
        let (properties, memory, queue, d32) = unsafe {
            (
                instance.get_physical_device_properties(picked.physical),
                instance.get_physical_device_memory_properties(picked.physical),
                raw.get_device_queue(picked.family, 0),
                instance
                    .get_physical_device_format_properties(picked.physical, vk::Format::D32_SFLOAT),
            )
        };
        let depth = vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT;
        let mut inner = Inner {
            surface: shows.then(|| ash::khr::surface::Instance::new(&entry, &instance)),
            swapchain: shows.then(|| ash::khr::swapchain::Device::new(&instance, &raw)),
            debug: None,
            messages,
            physical: picked.physical,
            family: picked.family,
            queue: Mutex::new(queue),
            timeline: vk::Semaphore::null(),
            running: Mutex::default(),
            memory: Mutex::new(Memory::new(&memory)),
            sets: Mutex::default(),
            dead: AtomicBool::new(false),
            name: properties
                .device_name_as_c_str()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            names: picked.names,
            features,
            limits: properties.limits,
            // one of the two always works; no stencil
            depth: if d32.optimal_tiling_features.contains(depth) {
                vk::Format::D32_SFLOAT
            } else {
                vk::Format::X8_D24_UNORM_PACK32
            },
            video_memory: memory
                .memory_heaps_as_slice()
                .iter()
                .filter(|h| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
                .map(|h| h.size)
                .max()
                .unwrap_or(0),
            raw,
            instance,
            entry,
        };
        let mut kind =
            vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
        let info = vk::SemaphoreCreateInfo::default().push_next(&mut kind);
        // SAFETY: the device is valid; `Inner` destroys both.
        unsafe {
            inner.timeline = inner
                .raw
                .create_semaphore(&info, None)
                .named("vkCreateSemaphore")?;
            if options.validation {
                let debug = ash::ext::debug_utils::Instance::new(&inner.entry, &inner.instance);
                let made = debug
                    .create_debug_utils_messenger(&messenger, None)
                    .named("vkCreateDebugUtilsMessengerEXT")?;
                inner.debug = Some((debug, made));
            }
        }
        Ok(Self(Arc::new(inner)))
    }

    fn open(
        instance: &ash::Instance,
        picked: &Picked,
        shows: bool,
    ) -> Result<(ash::Device, vk::PhysicalDeviceFeatures)> {
        let (mut has12, mut has13) = (
            vk::PhysicalDeviceVulkan12Features::default(),
            vk::PhysicalDeviceVulkan13Features::default(),
        );
        let mut has = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut has12)
            .push_next(&mut has13);
        // SAFETY: fills the three structures.
        unsafe { instance.get_physical_device_features2(picked.physical, &mut has) };
        let has = has.features;
        if has12.timeline_semaphore == 0
            || has13.dynamic_rendering == 0
            || has13.synchronization2 == 0
        {
            return Err(Error::NoCard(String::from(
                "\ndynamic rendering, synchronization2 or timeline semaphores missing",
            )));
        }
        let features = vk::PhysicalDeviceFeatures {
            sampler_anisotropy: has.sampler_anisotropy,
            texture_compression_bc: has.texture_compression_bc,
            shader_storage_image_extended_formats: has.shader_storage_image_extended_formats,
            shader_storage_image_write_without_format: has
                .shader_storage_image_write_without_format,
            ..vk::PhysicalDeviceFeatures::default()
        };
        let mut want12 = vk::PhysicalDeviceVulkan12Features::default().timeline_semaphore(true);
        let mut want13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .shader_demote_to_helper_invocation(true) // `discard` is that; every card with 1.3 has it
            .synchronization2(true);
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(picked.family)
            .queue_priorities(&[1.0])];
        let extensions: &[_] = if shows {
            &[ash::khr::swapchain::NAME.as_ptr()]
        } else {
            &[]
        };
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(extensions)
            .enabled_features(&features)
            .push_next(&mut want12)
            .push_next(&mut want13);
        // SAFETY: only features that the card said it has; the swapchain extension is asked for by a program that shows.
        let raw = unsafe { instance.create_device(picked.physical, &info, None) }
            .named("vkCreateDevice")?;
        Ok((raw, features))
    }

    /// Every card of the computer; empty for one without Vulkan 1.3.
    pub fn names(&self) -> &[String] {
        &self.0.names
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// Warnings and errors of the validation layers so far; always 0 without them.
    pub fn validation_messages(&self) -> u32 {
        self.0.messages.load(Ordering::Relaxed)
    }

    /// Textures may come compressed as BC7.
    pub fn reads_bc7(&self) -> bool {
        self.0.features.texture_compression_bc != 0
    }

    /// The most that a sampler may ask for; 1 = none.
    pub fn max_anisotropy(&self) -> f32 {
        if self.0.features.sampler_anisotropy != 0 {
            self.0.limits.max_sampler_anisotropy
        } else {
            1.0
        }
    }

    /// The most samples per pixel that color and depth have together, up to `asked`.
    pub fn samples(&self, asked: u32) -> u32 {
        let l = &self.0.limits;
        let both = l.framebuffer_color_sample_counts & l.framebuffer_depth_sample_counts;
        [64, 32, 16, 8, 4, 2]
            .into_iter()
            .find(|n| *n <= asked && both.as_raw() & n != 0)
            .unwrap_or(1)
    }

    pub fn depth_format(&self) -> vk::Format {
        self.0.depth
    }

    /// Bytes the card has.
    pub fn video_memory(&self) -> u64 {
        self.0.video_memory
    }

    /// For what makes the surface: the window system.
    pub fn instance(&self) -> vk::Instance {
        self.0.instance.handle()
    }

    /// The map goes: nothing new shares memory with it.
    pub fn close(&self, life: Life) {
        lock(&self.0.memory).close(life);
    }

    pub fn done(&self, ticket: Ticket) -> bool {
        self.0.finished().is_ok_and(|v| v >= ticket.0)
    }

    /// Never for ever: after 10 s without an answer the driver is gone, and the program ends with a message instead of a
    /// frozen picture. In parts of a second, so that a computer that slept does not count.
    pub fn wait(&self, ticket: Ticket) -> Result<()> {
        self.0.wait(ticket)?;
        self.0.collect();
        Ok(())
    }

    /// Waits for everything submitted.
    pub fn settle(&self) -> Result<()> {
        let newest = lock(&self.0.running).submitted;
        self.wait(Ticket(newest))
    }

    /// Resources dropped and not yet destroyed.
    pub fn waiting_to_go(&self) -> usize {
        lock(&self.0.running).garbage.len()
    }
}

impl Inner {
    pub fn alive(&self) -> Result<()> {
        if self.dead.load(Ordering::Acquire) {
            return Err(Error::Stalled);
        }
        Ok(())
    }

    fn finished(&self) -> Result<u64> {
        self.alive()?;
        // SAFETY: the semaphore lives as long as the device.
        unsafe { self.raw.get_semaphore_counter_value(self.timeline) }
            .named("vkGetSemaphoreCounterValue")
    }

    fn wait(&self, ticket: Ticket) -> Result<()> {
        self.alive()?;
        let (semaphores, values) = ([self.timeline], [ticket.0]);
        let info = vk::SemaphoreWaitInfo::default()
            .semaphores(&semaphores)
            .values(&values);
        for _ in 0..10 {
            // SAFETY: the semaphore lives as long as the device; the value was submitted (see `submit`).
            match unsafe { self.raw.wait_semaphores(&info, 1_000_000_000) } {
                Ok(()) => return Ok(()),
                Err(vk::Result::TIMEOUT) => {}
                Err(e) => {
                    self.dead.store(true, Ordering::Release);
                    return Err(Error::Vulkan("vkWaitSemaphores", e));
                }
            }
        }
        self.dead.store(true, Ordering::Release);
        Err(Error::Stalled)
    }

    /// Something to record with; the number says when it began.
    pub fn begin(&self) -> Result<(u64, Recorder)> {
        self.collect();
        self.alive()?;
        let idle = lock(&self.running).idle.pop();
        let recorder = match idle {
            Some(r) => r,
            None => self.recorder()?,
        };
        let info = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: an idle recorder belongs to nobody, and the card is done with it.
        let begun = unsafe {
            self.raw
                .reset_command_pool(recorder.pool, vk::CommandPoolResetFlags::empty())
                .and_then(|()| self.raw.begin_command_buffer(recorder.cmd, &info))
        };
        let mut running = lock(&self.running);
        if let Err(e) = begun {
            running.idle.push(recorder);
            return Err(Error::Vulkan("vkBeginCommandBuffer", e));
        }
        running.begun += 1;
        let number = running.begun;
        running.open.push((number, None));
        Ok((number, recorder))
    }

    fn recorder(&self) -> Result<Recorder> {
        let info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(self.family);
        // SAFETY: the pool is destroyed with the device, and with it its one command buffer.
        unsafe {
            let pool = self
                .raw
                .create_command_pool(&info, None)
                .named("vkCreateCommandPool")?;
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .command_buffer_count(1);
            match self.raw.allocate_command_buffers(&info) {
                Ok(cmds) => Ok(Recorder { pool, cmd: cmds[0] }),
                Err(e) => {
                    self.raw.destroy_command_pool(pool, None);
                    Err(Error::Vulkan("vkAllocateCommandBuffers", e))
                }
            }
        }
    }

    /// A recording that was given up: the card never saw it.
    pub fn abandon(&self, number: u64, recorder: Recorder) {
        let mut running = lock(&self.running);
        running.open.retain(|(n, _)| *n != number);
        running.idle.push(recorder);
    }

    pub fn submit(
        &self,
        number: u64,
        recorder: Recorder,
        wait: Option<(vk::Semaphore, vk::PipelineStageFlags2)>,
        signal: Option<vk::Semaphore>,
    ) -> Result<Ticket> {
        // SAFETY: the recording is this caller's alone.
        let ended = unsafe { self.raw.end_command_buffer(recorder.cmd) };
        if let Err(e) = ended {
            self.abandon(number, recorder);
            return Err(Error::Vulkan("vkEndCommandBuffer", e));
        }
        // The queue is held from the ticket to the submission, so tickets reach the card in their order.
        let queue = lock(&self.queue);
        let mut running = lock(&self.running);
        let ticket = running.submitted + 1;
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(recorder.cmd)];
        let waits = wait.map(|(semaphore, stage)| {
            vk::SemaphoreSubmitInfo::default()
                .semaphore(semaphore)
                .stage_mask(stage)
        });
        let all = vk::PipelineStageFlags2::ALL_COMMANDS;
        let on = |semaphore| {
            vk::SemaphoreSubmitInfo::default()
                .semaphore(semaphore)
                .stage_mask(all)
        };
        let signals = [
            on(self.timeline).value(ticket),
            on(signal.unwrap_or_default()),
        ];
        let signals = &signals[..1 + usize::from(signal.is_some())];
        let info = vk::SubmitInfo2::default()
            .wait_semaphore_infos(waits.as_slice())
            .command_buffer_infos(&cmds)
            .signal_semaphore_infos(signals);
        let sent = match self.alive() {
            // SAFETY: the queue is locked; what the recording uses lives until the ticket is over (see `Running`).
            Ok(()) => unsafe { self.raw.queue_submit2(*queue, &[info], vk::Fence::null()) }
                .named("vkQueueSubmit2"),
            dead => dead,
        };
        if let Err(e) = sent {
            // Nothing would ever signal this ticket: an error at the next use, not a wait without end.
            self.dead.store(true, Ordering::Release);
            return Err(e);
        }
        running.submitted = ticket;
        if let Some(entry) = running.open.iter_mut().find(|(n, _)| *n == number) {
            entry.1 = Some((ticket, recorder));
        }
        Ok(Ticket(ticket))
    }

    /// With the queue, which a present needs too.
    pub fn with_queue<T>(&self, f: impl FnOnce(vk::Queue) -> T) -> T {
        f(*lock(&self.queue))
    }

    pub fn retire(&self, garbage: Garbage) {
        let mut running = lock(&self.running);
        let tag = running.begun;
        running.garbage.push_back((tag, garbage));
    }

    /// Destroys what nobody uses any more.
    pub fn collect(&self) {
        let Ok(finished) = self.finished() else {
            return;
        };
        let mut running = lock(&self.running);
        let Running {
            open,
            garbage,
            idle,
            ..
        } = &mut *running;
        for (_, over) in
            open.extract_if(.., |(_, s)| s.as_ref().is_some_and(|(t, _)| *t <= finished))
        {
            idle.extend(over.map(|(_, recorder)| recorder));
        }
        let oldest = open.iter().map(|(n, _)| *n).min().unwrap_or(u64::MAX);
        let gone: Vec<_> = std::iter::from_fn(|| garbage.pop_front_if(|(tag, _)| *tag < oldest))
            .map(|(_, g)| g)
            .collect();
        drop(running);
        for g in gone {
            self.destroy(g);
        }
        lock(&self.memory).tidy(&self.raw);
    }

    fn destroy(&self, garbage: Garbage) {
        // SAFETY: each of these was made by this device and is destroyed once, here; `collect` and `drop` only bring what
        // no recording uses. Memory goes after the buffer or image in it.
        unsafe {
            match garbage {
                #[cfg(fsr2)]
                Garbage::Temporal(handle) => {
                    crate::temporal::qw_destroy_temporal(handle as *mut c_void)
                }
                Garbage::Buffer(raw, place, life) => {
                    self.raw.destroy_buffer(raw, None);
                    self.free(place, life);
                }
                Garbage::Image(raw, place, life) => {
                    self.raw.destroy_image(raw, None);
                    self.free(place, life);
                }
                Garbage::View(raw) => self.raw.destroy_image_view(raw, None),
                Garbage::Sampler(raw) => self.raw.destroy_sampler(raw, None),
                Garbage::Pipeline(raw, layout) => {
                    self.raw.destroy_pipeline(raw, None);
                    self.raw.destroy_pipeline_layout(layout, None);
                }
                Garbage::SetLayout(raw) => self.raw.destroy_descriptor_set_layout(raw, None),
                Garbage::Set(pool, set) => {
                    let _held = lock(&self.sets); // the pool is not to be used by two threads
                    // it cannot fail for a set of this pool
                    let _ = self.raw.free_descriptor_sets(pool, &[set]);
                }
            }
        }
    }

    fn free(&self, place: Option<Place>, life: Life) {
        let Some(place) = place else { return };
        let mut memory = lock(&self.memory);
        match life {
            Life::Own => memory.free_now(&self.raw, place.block),
            _ => memory.give_back(place.block),
        }
    }

    pub fn place(&self, ask: &Ask) -> Result<Place> {
        lock(&self.memory).place(&self.raw, ask)
    }

    /// A set of this layout, and the pool it came from.
    pub fn allocate_set(
        &self,
        layout: vk::DescriptorSetLayout,
    ) -> Result<(vk::DescriptorPool, vk::DescriptorSet)> {
        let mut pools = lock(&self.sets);
        let layouts = [layout];
        let from = |pool| {
            let info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts);
            // SAFETY: the pools are locked; the set is freed once, by `destroy`, or goes with its pool.
            unsafe { self.raw.allocate_descriptor_sets(&info) }.map(|sets| (pool, sets[0]))
        };
        // the newest has room most of the time
        if let Some(got) = pools.iter().rev().find_map(|pool| from(*pool).ok()) {
            return Ok(got);
        }
        const SETS: u32 = 1024;
        let sizes = [
            (vk::DescriptorType::COMBINED_IMAGE_SAMPLER, SETS),
            (vk::DescriptorType::UNIFORM_BUFFER, SETS / 8),
            (vk::DescriptorType::STORAGE_BUFFER, SETS / 8),
            (vk::DescriptorType::STORAGE_IMAGE, SETS / 8),
        ]
        .map(|(ty, n)| vk::DescriptorPoolSize::default().ty(ty).descriptor_count(n));
        let info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(SETS)
            .pool_sizes(&sizes);
        // SAFETY: destroyed with the device.
        let pool = unsafe { self.raw.create_descriptor_pool(&info, None) }
            .named("vkCreateDescriptorPool")?;
        pools.push(pool);
        from(pool).named("vkAllocateDescriptorSets")
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let newest = lock(&self.running).submitted;
        // SAFETY: nothing else holds the device. What was submitted is over, or the device is left to the end of the
        // process: freeing under a card that may still read would be worse than the leak.
        unsafe {
            let settled = self.timeline == vk::Semaphore::null()
                || (self.wait(Ticket(newest)).is_ok() && self.raw.device_wait_idle().is_ok());
            if !settled {
                return;
            }
            let running = std::mem::take(&mut *lock(&self.running));
            for (_, garbage) in running.garbage {
                self.destroy(garbage);
            }
            let over = running
                .open
                .into_iter()
                .filter_map(|(_, s)| s.map(|(_, r)| r));
            for r in running.idle.into_iter().chain(over) {
                self.raw.destroy_command_pool(r.pool, None);
            }
            for pool in lock(&self.sets).drain(..) {
                self.raw.destroy_descriptor_pool(pool, None);
            }
            lock(&self.memory).free_all(&self.raw);
            self.raw.destroy_semaphore(self.timeline, None);
            self.raw.destroy_device(None);
            if let Some((debug, messenger)) = self.debug.take() {
                debug.destroy_debug_utils_messenger(messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

/// Whether the system has this layer, such as the validation for the tests.
pub fn has_layer(name: &CStr) -> bool {
    // SAFETY: asks the system's own Vulkan library.
    let layers = unsafe {
        ash::Entry::load()
            .ok()
            .and_then(|e| e.enumerate_instance_layer_properties().ok())
    };
    layers.is_some_and(|all| all.iter().any(|l| l.layer_name_as_c_str() == Ok(name)))
}

/// Whether windows can be made this way.
pub fn has_extension(name: &CStr) -> bool {
    // SAFETY: asks the system's own Vulkan library.
    let all = unsafe {
        ash::Entry::load()
            .ok()
            .and_then(|e| e.enumerate_instance_extension_properties(None).ok())
    };
    all.is_some_and(|all| all.iter().any(|e| e.extension_name_as_c_str() == Ok(name)))
}
