//! The pipelines: the shaders of the C++ client, and what each draws with.
#![allow(unsafe_code)]

use std::io::Cursor;
use std::mem::{offset_of, size_of};

use ash::vk;
use qwcore::client::effects::Piece;
use qwcore::world::bsp::Vertex;

use crate::gpu::{During, Gpu};
use crate::{Corner, DEPTH, Error};

const WORLD_VERT: &[u8] = include_bytes!("../shaders/world.vert.spv");
const WORLD_FRAG: &[u8] = include_bytes!("../shaders/world.frag.spv");
const UI_VERT: &[u8] = include_bytes!("../shaders/ui.vert.spv");
const UI_FRAG: &[u8] = include_bytes!("../shaders/ui.frag.spv");
const FX_VERT: &[u8] = include_bytes!("../shaders/fx.vert.spv");
const FX_FRAG: &[u8] = include_bytes!("../shaders/fx.frag.spv");
const POST_VERT: &[u8] = include_bytes!("../shaders/post.vert.spv");
const POST_FRAG: &[u8] = include_bytes!("../shaders/post.frag.spv");
const FXAA_FRAG: &[u8] = include_bytes!("../shaders/fxaa.frag.spv");
const FSR_FRAG: &[u8] = include_bytes!("../shaders/fsr.frag.spv");
const SKY_FRAG: &[u8] = include_bytes!("../shaders/sky.frag.spv");
const SKYBOX_FRAG: &[u8] = include_bytes!("../shaders/skybox.frag.spv");

/// Of a picture that keeps the light above 1, for the bloom.
pub(crate) const HOT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;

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
const _: () = assert!(size_of::<Piece>() == 64 && offset_of!(Piece, shape) == 56);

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

pub(crate) fn piece_bytes(v: &[Piece]) -> &[u8] {
    // SAFETY: `Piece` is `repr(C)`, f32 and bytes that fill four each, without padding, as the size above says.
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
    /// Those that only some options need, made when they do.
    more: Vec<(Kind, vk::Pipeline)>,
    color: vk::Format,
    style: Style,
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
            more: Vec::new(),
            color,
            style,
        };
        let made = p.make(gpu);
        if made.is_err() {
            p.destroy(gpu);
        }
        made.map(|()| p)
    }

    fn make(&mut self, gpu: &Gpu) -> Result<(), Error> {
        let style = self.style;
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
        self.world = self.pipeline(gpu, Kind::World)?;
        self.plain = self.pipeline(gpu, Kind::Plain)?;
        self.glass = self.pipeline(gpu, Kind::Glass)?;
        self.overlay = self.pipeline(gpu, Kind::Overlay)?;

        let smooth = vk::Filter::LINEAR;
        let repeat = vk::SamplerAddressMode::REPEAT;
        let clamp = vk::SamplerAddressMode::CLAMP_TO_EDGE;
        let anisotropy = gpu.anisotropy.min(style.anisotropy as f32);
        let exact = vk::Filter::NEAREST;
        // only near ones: far away, squares would shimmer
        let near = if style.squares { exact } else { smooth };
        self.repeat = sampler(gpu, [near, smooth], repeat, anisotropy, 0.0)?;
        self.walls = sampler(gpu, [near, smooth], repeat, anisotropy, style.level as f32)?;
        self.light = sampler(gpu, [smooth; 2], clamp, 1.0, 0.0)?;
        self.exact = sampler(gpu, [exact; 2], clamp, 1.0, 0.0)?;
        Ok(())
    }

    /// Makes one of those that are not always there.
    pub fn need(&mut self, gpu: &Gpu, kind: Kind) -> Result<(), Error> {
        if self.more.iter().all(|m| m.0 != kind) {
            let made = self.pipeline(gpu, kind)?;
            self.more.push((kind, made));
        }
        Ok(())
    }

    /// `None`: nobody needed it.
    pub fn get(&self, kind: Kind) -> Option<vk::Pipeline> {
        self.more.iter().find(|m| m.0 == kind).map(|m| m.1)
    }

    fn pipeline(&self, gpu: &Gpu, kind: Kind) -> Result<vk::Pipeline, Error> {
        let scene = if self.style.hot { HOT } else { self.color };
        let (vert, frag, color) = match kind {
            Kind::World | Kind::Plain | Kind::Glass | Kind::Behind => {
                (WORLD_VERT, WORLD_FRAG, scene)
            }
            Kind::Clouds => (WORLD_VERT, SKY_FRAG, scene),
            Kind::Boxed => (WORLD_VERT, SKYBOX_FRAG, scene),
            Kind::Effects => (FX_VERT, FX_FRAG, scene),
            Kind::Overlay => (UI_VERT, UI_FRAG, self.color),
            Kind::Shrink | Kind::Spread => (POST_VERT, POST_FRAG, HOT),
            Kind::Composite => (POST_VERT, POST_FRAG, self.color),
            Kind::Smooth => (POST_VERT, FXAA_FRAG, self.color),
            Kind::Enlarge => (POST_VERT, FSR_FRAG, self.color),
        };
        let samples = if kind.is_world() {
            self.style.samples
        } else {
            vk::SampleCountFlags::TYPE_1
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
        if frag_is_world(kind) {
            frag_stage = frag_stage.specialization_info(&plain);
        }
        let stages = [stage(vert, vk::ShaderStageFlags::VERTEX), frag_stage];

        use vk::Format as F;
        // how many buffers, how long each corner is, and what is in it
        let (buffers, stride, attributes) = match kind {
            Kind::Overlay => {
                let list = vec![
                    (0, 0, F::R32G32_SFLOAT, offset_of!(Corner, at)),
                    (1, 0, F::R8G8B8A8_UNORM, offset_of!(Corner, color)),
                    (2, 0, F::R32G32_SFLOAT, offset_of!(Corner, texel)),
                    (3, 0, F::R32_SFLOAT, offset_of!(Corner, depth)),
                ];
                (1, size_of::<Corner>(), list)
            }
            Kind::Effects => {
                let list = vec![
                    (0, 0, F::R32G32B32A32_SFLOAT, offset_of!(Piece, at)),
                    (1, 0, F::R32G32B32A32_SFLOAT, offset_of!(Piece, velocity)),
                    (2, 0, F::R32G32B32A32_SFLOAT, offset_of!(Piece, drag)),
                    (3, 0, F::R8G8B8A8_UNORM, offset_of!(Piece, colors)),
                    (4, 0, F::R8G8B8A8_UNORM, offset_of!(Piece, colors) + 4),
                    (5, 0, F::R32G32_SFLOAT, offset_of!(Piece, shape)),
                ];
                (1, size_of::<Piece>(), list)
            }
            _ if kind.is_world() => {
                // the second buffer is another pose of a model
                let list = vec![
                    (0, 0, F::R32G32B32_SFLOAT, offset_of!(Vertex, at)),
                    (1, 0, F::R32G32_SFLOAT, offset_of!(Vertex, texel)),
                    (2, 0, F::R32G32_SFLOAT, offset_of!(Vertex, luxel)),
                    (3, 1, F::R32G32B32_SFLOAT, offset_of!(Vertex, at)),
                ];
                (2, size_of::<Vertex>(), list)
            }
            _ => (0, 0, Vec::new()),
        };
        let attributes = attributes.into_iter();
        let attributes: Vec<_> = attributes
            .map(
                |(location, binding, format, offset)| vk::VertexInputAttributeDescription {
                    location,
                    binding,
                    format,
                    offset: offset as u32,
                },
            )
            .collect();
        let bindings = [0, 1].map(|binding| vk::VertexInputBindingDescription {
            binding,
            stride: stride as u32,
            // a piece of an effect is an instance of six corners, which the shader knows
            input_rate: if kind == Kind::Effects {
                vk::VertexInputRate::INSTANCE
            } else {
                vk::VertexInputRate::VERTEX
            },
        });
        let bindings = &bindings[..buffers];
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
        let few = samples.as_raw() <= vk::SampleCountFlags::TYPE_4.as_raw();
        let has_depth = kind.is_world() || kind == Kind::Effects;
        let samples =
            vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(samples);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(has_depth)
            .depth_write_enable(kind.is_world() && !matches!(kind, Kind::Glass | Kind::Behind))
            .depth_compare_op(if kind == Kind::Behind {
                vk::CompareOp::GREATER
            } else {
                vk::CompareOp::LESS
            });
        // these colours come multiplied by their opacity; those of the bloom are only added
        let rest = if kind == Kind::Spread {
            vk::BlendFactor::ONE
        } else {
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA
        };
        let blends = matches!(
            kind,
            Kind::Overlay | Kind::Glass | Kind::Behind | Kind::Effects | Kind::Spread
        );
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(blends)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(rest)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(rest)];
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
            .depth_attachment_format(if has_depth {
                DEPTH
            } else {
                vk::Format::UNDEFINED
            });
        let keep = vk::FragmentShadingRateCombinerOpKHR::KEEP;
        let mut coarse = vk::PipelineFragmentShadingRateStateCreateInfoKHR::default()
            .fragment_size(vk::Extent2D {
                width: 2,
                height: 2,
            })
            .combiner_ops([keep; 2]);
        let mut info = [vk::GraphicsPipelineCreateInfo::default()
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
        if kind == Kind::Clouds && gpu.coarse && few {
            info[0] = info[0].push_next(&mut coarse);
        }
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
            let more = self.more.drain(..).map(|m| m.1);
            for p in more.chain([self.world, self.plain, self.glass, self.overlay]) {
                gpu.device.destroy_pipeline(p, None);
            }
            gpu.device.destroy_pipeline_layout(self.layout, None);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    World,
    Plain,
    Glass,
    Overlay,
    /// Only where the world hides it.
    Behind,
    /// The two skies: clouds with volume, and six pictures.
    Clouds,
    Boxed,
    Effects,
    /// The bloom: each level from the one above, back into it, and over the picture.
    Shrink,
    Spread,
    Composite,
    /// FXAA.
    Smooth,
    /// FSR 1, and its sharpening.
    Enlarge,
}

impl Kind {
    /// Of the corners of the world, with its samples and its depth.
    fn is_world(self) -> bool {
        use Kind::*;
        matches!(self, World | Plain | Glass | Behind | Clouds | Boxed)
    }
}

/// `world.frag` alone has what `Plain` sets.
fn frag_is_world(kind: Kind) -> bool {
    kind.is_world() && !matches!(kind, Kind::Clouds | Kind::Boxed)
}

/// What the pipelines and samplers are made for: another one needs others.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Style {
    pub samples: vk::SampleCountFlags,
    pub anisotropy: u32,
    /// The first level of the textures of the walls that is shown.
    pub level: u32,
    /// The picture of the world keeps the light above 1.
    pub hot: bool,
    /// The texels of near walls stay squares.
    pub squares: bool,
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
    [near, far]: [vk::Filter; 2],
    edge: vk::SamplerAddressMode,
    anisotropy: f32,
    level: f32,
) -> Result<vk::Sampler, Error> {
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(near)
        .min_filter(far)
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
        let now = [
            "world.vert",
            "world.frag",
            "ui.vert",
            "ui.frag",
            "fx.vert",
            "fx.frag",
            "post.vert",
            "post.frag",
            "fxaa.frag",
            "fsr.frag",
            "sky.frag",
            "skybox.frag",
        ];
        let now = now.map(source);
        let now = now.concat();
        let list = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders/sources.txt");
        if std::env::var_os("QWRENDER_WRITE_SOURCES").is_some() {
            std::fs::write(list, &now).unwrap();
        }
        let then = std::fs::read_to_string(list).unwrap().replace('\r', "");
        assert_eq!(then, now, "run crates/qwrender/shaders/compile.sh");
    }
}
