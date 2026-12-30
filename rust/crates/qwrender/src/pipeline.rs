//! The pipelines: the shaders of the C++ client, and what each draws with.
#![allow(unsafe_code)]

use std::io::Cursor;
use std::mem::{offset_of, size_of};

use ash::vk;
use qwcore::world::bsp::Vertex;

use crate::gpu::{During, Gpu};
use crate::{Corner, DEPTH, Error};

const WORLD_VERT: &[u8] = include_bytes!("../shaders/world.vert.spv");
const WORLD_FRAG: &[u8] = include_bytes!("../shaders/world.frag.spv");
const UI_VERT: &[u8] = include_bytes!("../shaders/ui.vert.spv");
const UI_FRAG: &[u8] = include_bytes!("../shaders/ui.frag.spv");

/// `PC` of `world.vert` and `world.frag`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Push {
    pub matrix: [f32; 16],
    pub texture_size: [f32; 2],
    /// 1: by the lightmap; else by `ambient`.
    pub lit: f32,
    pub ambient: f32,
    pub eye: [f32; 3],
    pub time: f32,
    pub kind: f32,
    pub lerp: f32,
    pub shade: [f32; 2],
    pub tint: [f32; 4],
}

const _: () = assert!(size_of::<Push>() == 128 && offset_of!(Push, tint) == 112);
const _: () = assert!(size_of::<Vertex>() == 28 && size_of::<Corner>() == 24);

impl Push {
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: `Push` is only f32 in a row, without padding, as the size above says.
        unsafe { std::slice::from_raw_parts(std::ptr::from_ref(self).cast(), size_of::<Push>()) }
    }
}

pub(crate) fn vertex_bytes(v: &[Vertex]) -> &[u8] {
    // SAFETY: `Vertex` is `repr(C)` and seven f32, without padding, as the size above says.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), size_of_val(v)) }
}

pub(crate) fn corner_bytes(v: &[Corner]) -> &[u8] {
    // SAFETY: `Corner` is `repr(C)`, five f32 and four bytes, without padding, as the size above says.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), size_of_val(v)) }
}

pub(crate) struct Pipelines {
    pub layout: vk::PipelineLayout,
    /// Everything of the world; asks what kind of surface it is.
    pub world: vk::Pipeline,
    /// Only plain walls and models: shorter, and the depth test comes first.
    pub plain: vk::Pipeline,
    /// What one sees through: over what is there, and without hiding what comes after it.
    pub glass: vk::Pipeline,
    pub overlay: vk::Pipeline,
    /// The textures repeat, those of the walls with less detail if so asked; the lightmap does not; the overlay shows its texels.
    pub repeat: vk::Sampler,
    pub walls: vk::Sampler,
    pub light: vk::Sampler,
    pub exact: vk::Sampler,
}

impl Pipelines {
    pub fn new(gpu: &Gpu, color: vk::Format, style: Style) -> Result<Pipelines, Error> {
        let mut p = Pipelines {
            layout: vk::PipelineLayout::null(),
            world: vk::Pipeline::null(),
            plain: vk::Pipeline::null(),
            glass: vk::Pipeline::null(),
            overlay: vk::Pipeline::null(),
            repeat: vk::Sampler::null(),
            walls: vk::Sampler::null(),
            light: vk::Sampler::null(),
            exact: vk::Sampler::null(),
        };
        let made = p.make(gpu, color, style);
        if made.is_err() {
            p.destroy(gpu);
        }
        made.map(|()| p)
    }

    fn make(&mut self, gpu: &Gpu, color: vk::Format, style: Style) -> Result<(), Error> {
        let sets = [gpu.picture_layout, gpu.picture_layout, gpu.uniform_layout];
        let push = [vk::PushConstantRange {
            stage_flags: STAGES,
            offset: 0,
            size: size_of::<Push>() as u32,
        }];
        let info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&sets)
            .push_constant_ranges(&push);
        // SAFETY: the set layouts are alive; `info` lives through the call.
        self.layout = unsafe { gpu.device.create_pipeline_layout(&info, None) }
            .during("the pipeline layout")?;
        self.world = self.pipeline(gpu, color, Kind::World, style.samples)?;
        self.plain = self.pipeline(gpu, color, Kind::Plain, style.samples)?;
        self.glass = self.pipeline(gpu, color, Kind::Glass, style.samples)?;
        self.overlay = self.pipeline(gpu, color, Kind::Overlay, vk::SampleCountFlags::TYPE_1)?;

        let smooth = vk::Filter::LINEAR;
        let repeat = vk::SamplerAddressMode::REPEAT;
        let clamp = vk::SamplerAddressMode::CLAMP_TO_EDGE;
        let anisotropy = gpu.anisotropy.min(style.anisotropy as f32);
        self.repeat = sampler(gpu, smooth, repeat, anisotropy, 0.0)?;
        self.walls = sampler(gpu, smooth, repeat, anisotropy, style.level as f32)?;
        self.light = sampler(gpu, smooth, clamp, 1.0, 0.0)?;
        self.exact = sampler(gpu, vk::Filter::NEAREST, clamp, 1.0, 0.0)?;
        Ok(())
    }

    fn pipeline(
        &self,
        gpu: &Gpu,
        color: vk::Format,
        kind: Kind,
        samples: vk::SampleCountFlags,
    ) -> Result<vk::Pipeline, Error> {
        let overlay = kind == Kind::Overlay;
        let (vert, frag) = if overlay {
            (UI_VERT, UI_FRAG)
        } else {
            (WORLD_VERT, WORLD_FRAG)
        };
        let vert = module(gpu, vert)?;
        let frag = module(gpu, frag).inspect_err(|_| {
            // SAFETY: nothing was made of it.
            unsafe { gpu.device.destroy_shader_module(vert, None) };
        })?;
        let plain = [vk::SpecializationMapEntry {
            constant_id: 0,
            offset: 0,
            size: 4,
        }];
        let yes = u32::from(kind == Kind::Plain).to_ne_bytes();
        let plain = vk::SpecializationInfo::default()
            .map_entries(&plain)
            .data(&yes);
        let stage = |module, stage| {
            vk::PipelineShaderStageCreateInfo::default()
                .stage(stage)
                .module(module)
                .name(c"main")
        };
        let mut frag_stage = stage(frag, vk::ShaderStageFlags::FRAGMENT);
        if !overlay {
            frag_stage = frag_stage.specialization_info(&plain);
        }
        let stages = [stage(vert, vk::ShaderStageFlags::VERTEX), frag_stage];

        use vk::Format as F;
        let (stride, attributes) = if overlay {
            let list = [
                (0, 0, F::R32G32_SFLOAT, offset_of!(Corner, at)),
                (1, 0, F::R8G8B8A8_UNORM, offset_of!(Corner, color)),
                (2, 0, F::R32G32_SFLOAT, offset_of!(Corner, texel)),
                (3, 0, F::R32_SFLOAT, offset_of!(Corner, depth)),
            ];
            (size_of::<Corner>(), list)
        } else {
            // the second buffer is another pose of a model
            let list = [
                (0, 0, F::R32G32B32_SFLOAT, offset_of!(Vertex, at)),
                (1, 0, F::R32G32_SFLOAT, offset_of!(Vertex, texel)),
                (2, 0, F::R32G32_SFLOAT, offset_of!(Vertex, luxel)),
                (3, 1, F::R32G32B32_SFLOAT, offset_of!(Vertex, at)),
            ];
            (size_of::<Vertex>(), list)
        };
        let attributes = attributes.map(|(location, binding, format, offset)| {
            vk::VertexInputAttributeDescription {
                location,
                binding,
                format,
                offset: offset as u32,
            }
        });
        let bindings = [0, 1].map(|binding| vk::VertexInputBindingDescription {
            binding,
            stride: stride as u32,
            input_rate: vk::VertexInputRate::VERTEX,
        });
        let bindings = &bindings[..if overlay { 1 } else { 2 }];
        let input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_attribute_descriptions(&attributes)
            .vertex_binding_descriptions(bindings);
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        // the triangles of Quake's models, as they are seen
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .front_face(vk::FrontFace::CLOCKWISE)
            .line_width(1.0);
        let samples =
            vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(samples);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(!overlay)
            .depth_write_enable(!overlay && kind != Kind::Glass)
            .depth_compare_op(vk::CompareOp::LESS);
        // these colours come multiplied by their opacity
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(overlay || kind == Kind::Glass)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let dynamic = [
            vk::DynamicState::VIEWPORT,
            vk::DynamicState::SCISSOR,
            vk::DynamicState::CULL_MODE,
        ];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
        let colors = [color];
        let mut target = vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&colors)
            .depth_attachment_format(if overlay {
                vk::Format::UNDEFINED
            } else {
                DEPTH
            });
        let info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&samples)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(self.layout)
            .push_next(&mut target)];
        // SAFETY: all that `info` points to lives through the call; the modules may go once the pipeline is made.
        let made = unsafe {
            let none = vk::PipelineCache::null();
            let made = gpu.device.create_graphics_pipelines(none, &info, None);
            gpu.device.destroy_shader_module(vert, None);
            gpu.device.destroy_shader_module(frag, None);
            made
        };
        let made = made.map_err(|(_, result)| result).during("a pipeline")?;
        Ok(made[0])
    }

    /// The GPU must be done with them.
    pub fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: the caller waited for the device; a null handle is let pass.
        unsafe {
            for s in [self.repeat, self.walls, self.light, self.exact] {
                gpu.device.destroy_sampler(s, None);
            }
            for p in [self.world, self.plain, self.glass, self.overlay] {
                gpu.device.destroy_pipeline(p, None);
            }
            gpu.device.destroy_pipeline_layout(self.layout, None);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    World,
    Plain,
    Glass,
    Overlay,
}

/// What the pipelines and samplers are made for: another one needs others.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Style {
    pub samples: vk::SampleCountFlags,
    pub anisotropy: u32,
    /// The first level of the textures of the walls that is shown.
    pub level: u32,
}

pub(crate) const STAGES: vk::ShaderStageFlags = vk::ShaderStageFlags::from_raw(
    vk::ShaderStageFlags::VERTEX.as_raw() | vk::ShaderStageFlags::FRAGMENT.as_raw(),
);

fn module(gpu: &Gpu, code: &[u8]) -> Result<vk::ShaderModule, Error> {
    let code = ash::util::read_spv(&mut Cursor::new(code));
    let code = code.map_err(|_| Error::Shader)?;
    let info = vk::ShaderModuleCreateInfo::default().code(&code);
    // SAFETY: the code is whole words, made by a compiler from the sources in the repository.
    unsafe { gpu.device.create_shader_module(&info, None) }.during("a shader")
}

fn sampler(
    gpu: &Gpu,
    filter: vk::Filter,
    edge: vk::SamplerAddressMode,
    anisotropy: f32,
    level: f32,
) -> Result<vk::Sampler, Error> {
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(filter)
        .min_filter(filter)
        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
        .address_mode_u(edge)
        .address_mode_v(edge)
        .address_mode_w(edge)
        .min_lod(level)
        .max_lod(vk::LOD_CLAMP_NONE)
        .anisotropy_enable(anisotropy > 1.0)
        .max_anisotropy(anisotropy);
    // SAFETY: anisotropy is only above 1 on a device that was made with it.
    unsafe { gpu.device.create_sampler(&info, None) }.during("a sampler")
}

#[cfg(test)]
mod tests {
    use qwcore::proto::checksum::block_checksum;

    /// The compiled shaders are in the repository: this says when one of their sources changed after them.
    #[test]
    fn shaders_are_of_these_sources() {
        let source = |name: &str| {
            let root = env!("CARGO_MANIFEST_DIR");
            let text = std::fs::read(format!("{root}/../../../src/render/{name}")).unwrap();
            let text: Vec<u8> = text.into_iter().filter(|&c| c != b'\r').collect();
            format!("{name} {:08x}\n", block_checksum(&text))
        };
        let now = ["world.vert", "world.frag", "ui.vert", "ui.frag"].map(source);
        let now = now.concat();
        let list = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders/sources.txt");
        if std::env::var_os("QWRENDER_WRITE_SOURCES").is_some() {
            std::fs::write(list, &now).unwrap();
        }
        let then = std::fs::read_to_string(list).unwrap().replace('\r', "");
        assert_eq!(then, now, "run crates/qwrender/shaders/compile.sh");
    }
}
