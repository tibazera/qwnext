//! What shaders are given, and how they draw.
#![allow(unsafe_code)]

use std::sync::Arc;

use crate::device::{Garbage, Gpu};
use crate::resource::{Buffer, Image, Raw, Sampler, owned};
use crate::{Error, Named, Result, vk};

/// What stands at a place of a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A picture with its sampler.
    Texture,
    Uniforms,
    Storage,
    /// A picture that compute writes.
    Target,
}

impl Slot {
    fn kind(self) -> vk::DescriptorType {
        match self {
            Self::Texture => vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            Self::Uniforms => vk::DescriptorType::UNIFORM_BUFFER,
            Self::Storage => vk::DescriptorType::STORAGE_BUFFER,
            Self::Target => vk::DescriptorType::STORAGE_IMAGE,
        }
    }
}

/// The places of a set, numbered from 0. Every shader sees them.
#[derive(Clone)]
pub struct SetLayout {
    raw: Arc<Raw<vk::DescriptorSetLayout>>,
    slots: Arc<[Slot]>,
}

impl SetLayout {
    pub fn new(gpu: &Gpu, slots: &[Slot]) -> Result<Self> {
        let bindings: Vec<_> = (0..)
            .zip(slots)
            .map(|(i, slot)| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i)
                    .descriptor_type(slot.kind())
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::ALL_GRAPHICS | vk::ShaderStageFlags::COMPUTE)
            })
            .collect();
        let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        // SAFETY: plain creation; `Raw` destroys it.
        let raw = unsafe { gpu.0.raw.create_descriptor_set_layout(&info, None) }
            .named("vkCreateDescriptorSetLayout")?;
        Ok(Self {
            raw: owned(gpu, raw, |raw, _, _| Garbage::SetLayout(raw)),
            slots: slots.into(),
        })
    }
}

pub enum Binding<'a> {
    Texture(&'a Image, &'a Sampler),
    Depth(&'a Image, &'a Sampler),
    /// From here, so many bytes.
    Uniforms(&'a Buffer, u64, u64),
    Storage(&'a Buffer, u64, u64),
    Target(&'a Image),
}

// Held only so that they outlive the set.
#[allow(dead_code)]
enum Held {
    Image(Image),
    Sampler(Sampler),
    Buffer(Buffer),
}

/// What a draw reads. It never changes: another picture needs another one. Keeps what is in it alive.
#[derive(Clone)]
pub struct Bindings {
    pub(crate) set: Arc<Raw<(vk::DescriptorPool, vk::DescriptorSet)>>,
    _held: Arc<[Held]>,
    slots: Arc<[Slot]>,
}

impl Bindings {
    pub fn new(gpu: &Gpu, layout: &SetLayout, bindings: &[Binding<'_>]) -> Result<Self> {
        let fits = bindings.len() == layout.slots.len()
            && bindings.iter().zip(&*layout.slots).all(|(b, s)| {
                matches!(
                    (b, s),
                    (Binding::Texture(..) | Binding::Depth(..), Slot::Texture)
                        | (Binding::Uniforms(..), Slot::Uniforms)
                        | (Binding::Storage(..), Slot::Storage)
                        | (Binding::Target(..), Slot::Target)
                )
            });
        if !fits {
            return Err(Error::Invalid("bindings of another layout"));
        }
        let mut held = Vec::new();
        let mut buffers = Vec::new();
        let mut images = Vec::new();
        for b in bindings {
            let (mut buffer, mut image) = (
                vk::DescriptorBufferInfo::default(),
                vk::DescriptorImageInfo::default(),
            );
            match *b {
                Binding::Texture(picture, sampler) | Binding::Depth(picture, sampler) => {
                    image = image
                        .image_view(picture.0.view.raw)
                        .sampler(sampler.0.raw)
                        .image_layout(if matches!(b, Binding::Depth(..)) {
                            vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL
                        } else {
                            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                        });
                    held.push(Held::Image(picture.clone()));
                    held.push(Held::Sampler(sampler.clone()));
                }
                Binding::Target(picture) => {
                    image = image
                        .image_view(picture.target())
                        .image_layout(vk::ImageLayout::GENERAL);
                    held.push(Held::Image(picture.clone()));
                }
                Binding::Uniforms(b, at, len) | Binding::Storage(b, at, len) => {
                    b.holds(at, len)?;
                    buffer = buffer.buffer(b.raw.raw).offset(at).range(len);
                    held.push(Held::Buffer(b.clone()));
                }
            }
            buffers.push([buffer]);
            images.push([image]);
        }
        let set = gpu.0.allocate_set(layout.raw.raw)?;
        let set = owned(gpu, set, |(pool, set), _, _| Garbage::Set(pool, set));
        let writes: Vec<_> = (0..)
            .zip(&*layout.slots)
            .zip(buffers.iter().zip(&images))
            .map(|((i, slot), (buffer, image))| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set.raw.1)
                    .dst_binding(i)
                    .descriptor_type(slot.kind())
                    .buffer_info(buffer)
                    .image_info(image)
            })
            .collect();
        // SAFETY: the set is new, so nothing reads it; what it names is alive, and stays so in `held`. Of the two infos the
        // driver reads the one that the kind asks for.
        unsafe { gpu.0.raw.update_descriptor_sets(&writes, &[]) };
        Ok(Self {
            set,
            _held: held.into(),
            slots: layout.slots.clone(),
        })
    }
}

/// How a color joins what is there. Colors come already multiplied by their opacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Replace,
    Over,
    Add,
}

/// One buffer of vertices: bytes from one to the next, and each part's place, format and offset.
#[derive(Clone)]
pub struct VertexBuffer {
    pub stride: u32,
    pub per_instance: bool,
    pub parts: Vec<(u32, vk::Format, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepthTest {
    None,
    Read,
    Write,
}

pub struct PipelineDesc<'a> {
    pub vertex: &'a [u32],
    pub fragment: &'a [u32],
    /// Constant 0 of the fragment shader.
    pub variant: Option<u32>,
    pub sets: &'a [&'a SetLayout],
    /// Bytes that change with each draw: at most 128, in steps of 4.
    pub push: u32,
    pub vertices: &'a [VertexBuffer],
    pub colors: &'a [(vk::Format, Blend)],
    /// The pass has depth; how this pipeline starts with it. [`crate::Drawing::depth`] changes it.
    pub depth: Option<(vk::Format, DepthTest)>,
    pub samples: u32,
}

pub(crate) struct Layout {
    pub pipeline: Arc<Raw<(vk::Pipeline, vk::PipelineLayout)>>,
    pub sets: Vec<Arc<[Slot]>>,
    pub push: u32,
    pub stages: vk::ShaderStageFlags,
}

impl Layout {
    pub fn takes(&self, at: usize, b: &Bindings) -> bool {
        self.sets.get(at).is_some_and(|s| *s == b.slots)
    }
}

#[derive(Clone)]
pub struct Pipeline {
    pub(crate) layout: Arc<Layout>,
    pub(crate) depth: Option<DepthTest>,
    pub(crate) strides: Arc<[(u32, bool)]>,
    pub(crate) colors: Arc<[vk::Format]>,
    pub(crate) depth_format: Option<vk::Format>,
    pub(crate) samples: u32,
}

#[derive(Clone)]
pub struct ComputePipeline(pub(crate) Arc<Layout>);

/// A module for as long as a pipeline is made.
struct Module<'a>(&'a ash::Device, vk::ShaderModule);

impl<'a> Module<'a> {
    fn new(device: &'a ash::Device, code: &[u32]) -> Result<Self> {
        if code.first() != Some(&0x0723_0203) {
            return Err(Error::Invalid("not a SPIR-V shader"));
        }
        let info = vk::ShaderModuleCreateInfo::default().code(code);
        // SAFETY: our own shader, compiled by glslang with the program.
        let raw = unsafe { device.create_shader_module(&info, None) };
        Ok(Self(device, raw.named("vkCreateShaderModule")?))
    }
}

impl Drop for Module<'_> {
    fn drop(&mut self) {
        // SAFETY: pipelines do not need their modules once made.
        unsafe { self.0.destroy_shader_module(self.1, None) }
    }
}

/// The layout goes if the pipeline cannot be made.
struct NewLayout<'a>(&'a ash::Device, vk::PipelineLayout);

impl<'a> NewLayout<'a> {
    fn new(
        gpu: &'a Gpu,
        sets: &[&SetLayout],
        push: u32,
        stages: vk::ShaderStageFlags,
    ) -> Result<Self> {
        if push > 128 || !push.is_multiple_of(4) || sets.len() > 4 {
            return Err(Error::Invalid("layout of a pipeline"));
        }
        let sets: Vec<_> = sets.iter().map(|s| s.raw.raw).collect();
        let ranges = [vk::PushConstantRange {
            stage_flags: stages,
            offset: 0,
            size: push,
        }];
        let ranges = if push == 0 { &[][..] } else { &ranges };
        let info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&sets)
            .push_constant_ranges(ranges);
        // SAFETY: the sets are alive in the caller; the 4 sets and 128 bytes are in every card.
        let raw = unsafe { gpu.0.raw.create_pipeline_layout(&info, None) };
        Ok(Self(&gpu.0.raw, raw.named("vkCreatePipelineLayout")?))
    }

    fn keep(mut self) -> vk::PipelineLayout {
        std::mem::take(&mut self.1)
    }
}

impl Drop for NewLayout<'_> {
    fn drop(&mut self) {
        // SAFETY: nobody else has it; destroying null does nothing.
        unsafe { self.0.destroy_pipeline_layout(self.1, None) }
    }
}

fn blend(mode: Blend) -> vk::PipelineColorBlendAttachmentState {
    let into = match mode {
        Blend::Replace => vk::BlendFactor::ZERO,
        Blend::Over => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        Blend::Add => vk::BlendFactor::ONE,
    };
    vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(mode != Blend::Replace)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(into)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(into)
        .color_write_mask(vk::ColorComponentFlags::RGBA)
}

impl Pipeline {
    pub fn new(gpu: &Gpu, d: &PipelineDesc<'_>) -> Result<Self> {
        let device = &gpu.0.raw;
        let (vertex, fragment) = (
            Module::new(device, d.vertex)?,
            Module::new(device, d.fragment)?,
        );
        let drawing = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
        let layout = NewLayout::new(gpu, d.sets, d.push, drawing)?;
        let variant = d.variant.unwrap_or(0).to_ne_bytes();
        let entries = [vk::SpecializationMapEntry {
            constant_id: 0,
            offset: 0,
            size: 4,
        }];
        let special = vk::SpecializationInfo::default()
            .map_entries(&entries)
            .data(&variant);
        let stage = vk::PipelineShaderStageCreateInfo::default().name(c"main");
        let mut stages = [
            stage.stage(vk::ShaderStageFlags::VERTEX).module(vertex.1),
            stage
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fragment.1),
        ];
        if d.variant.is_some() {
            stages[1] = stages[1].specialization_info(&special);
        }
        let buffers: Vec<_> = (0..)
            .zip(d.vertices)
            .map(|(binding, v)| vk::VertexInputBindingDescription {
                binding,
                stride: v.stride,
                input_rate: if v.per_instance {
                    vk::VertexInputRate::INSTANCE
                } else {
                    vk::VertexInputRate::VERTEX
                },
            })
            .collect();
        let parts: Vec<_> = (0..)
            .zip(d.vertices)
            .flat_map(|(binding, v)| {
                v.parts.iter().map(move |&(location, format, offset)| {
                    vk::VertexInputAttributeDescription {
                        location,
                        binding,
                        format,
                        offset,
                    }
                })
            })
            .collect();
        let input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&buffers)
            .vertex_attribute_descriptions(&parts);
        let triangles = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let view = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let samples = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::from_raw(d.samples));
        let depth = vk::PipelineDepthStencilStateCreateInfo::default();
        let (formats, blends): (Vec<_>, Vec<_>) =
            d.colors.iter().map(|&(f, b)| (f, blend(b))).unzip();
        let blends = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blends);
        let changing = [
            vk::DynamicState::VIEWPORT,
            vk::DynamicState::SCISSOR,
            vk::DynamicState::CULL_MODE,
            vk::DynamicState::DEPTH_TEST_ENABLE,
            vk::DynamicState::DEPTH_WRITE_ENABLE,
            vk::DynamicState::DEPTH_COMPARE_OP,
        ];
        let changing = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&changing);
        let depth_format = d.depth.map(|(f, _)| f);
        let mut targets = vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&formats)
            .depth_attachment_format(depth_format.unwrap_or_default());
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&triangles)
            .viewport_state(&view)
            .rasterization_state(&raster)
            .multisample_state(&samples)
            .depth_stencil_state(&depth)
            .color_blend_state(&blends)
            .dynamic_state(&changing)
            .layout(layout.1)
            .push_next(&mut targets);
        // SAFETY: everything the structure points to lives in this function.
        let made =
            unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) };
        let raw = made
            .map_err(|(_, e)| e)
            .named("vkCreateGraphicsPipelines")?[0];
        Ok(Self {
            layout: finish(gpu, raw, layout, d.sets, d.push, drawing),
            depth: d.depth.map(|(_, test)| test),
            strides: d
                .vertices
                .iter()
                .map(|v| (v.stride, v.per_instance))
                .collect(),
            colors: formats.into(),
            depth_format,
            samples: d.samples,
        })
    }
}

impl ComputePipeline {
    pub fn new(gpu: &Gpu, code: &[u32], sets: &[&SetLayout], push: u32) -> Result<Self> {
        let module = Module::new(&gpu.0.raw, code)?;
        let stages = vk::ShaderStageFlags::COMPUTE;
        let layout = NewLayout::new(gpu, sets, push, stages)?;
        let info = vk::ComputePipelineCreateInfo::default()
            .stage(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(stages)
                    .module(module.1)
                    .name(c"main"),
            )
            .layout(layout.1);
        // SAFETY: the module and the layout live until the call returns.
        let made = unsafe {
            let cache = vk::PipelineCache::null();
            gpu.0.raw.create_compute_pipelines(cache, &[info], None)
        };
        let raw = made.map_err(|(_, e)| e).named("vkCreateComputePipelines")?[0];
        Ok(Self(finish(gpu, raw, layout, sets, push, stages)))
    }
}

fn finish(
    gpu: &Gpu,
    raw: vk::Pipeline,
    layout: NewLayout<'_>,
    sets: &[&SetLayout],
    push: u32,
    stages: vk::ShaderStageFlags,
) -> Arc<Layout> {
    Arc::new(Layout {
        pipeline: owned(gpu, (raw, layout.keep()), |(raw, layout), _, _| {
            Garbage::Pipeline(raw, layout)
        }),
        sets: sets.iter().map(|s| s.slots.clone()).collect(),
        push,
        stages,
    })
}
