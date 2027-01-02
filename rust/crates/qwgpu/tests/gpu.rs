//! On a real card, or lavapipe, under the validation layers: any message of theirs fails the test.
//! Without Vulkan the tests say so and pass, unless `QWNEXT_REQUIRE_GPU` is set, as in CI.
#![allow(clippy::unwrap_used, clippy::panic, unsafe_code)]

use qwgpu::*;

fn words(bytes: &[u8]) -> Vec<u32> {
    let (chunks, rest) = bytes.as_chunks::<4>();
    assert!(rest.is_empty());
    chunks.iter().map(|c| u32::from_le_bytes(*c)).collect()
}
macro_rules! shader {
    ($name:literal) => {
        words(include_bytes!(concat!("shaders/", $name, ".spv")))
    };
}

fn gpu(extensions: &[&std::ffi::CStr]) -> Option<Gpu> {
    let required = std::env::var_os("QWNEXT_REQUIRE_GPU").is_some();
    let layers = has_layer(c"VK_LAYER_KHRONOS_validation");
    assert!(layers || !required, "the validation layers are missing");
    let made = Gpu::new(&GpuOptions {
        validation: layers,
        device: None,
        instance_extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
    });
    match made {
        Ok(gpu) => {
            println!("{} (validation: {layers})", gpu.name());
            Some(gpu)
        }
        Err(e) => {
            assert!(!required, "{e}");
            println!("skipped: {e}");
            None
        }
    }
}

const RGBA: vk::Format = vk::Format::R8G8B8A8_UNORM;
const DRAWN: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw()
        | vk::ImageUsageFlags::SAMPLED.as_raw(),
);

fn bytes_of(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// Two quads, one over the other, with a texture.
struct Scene {
    gpu: Gpu,
    pipeline: Pipeline,
    plain: Pipeline,
    corners: Buffer,
    places: Buffer,
    indices: Buffer,
    texture: Bindings,
    samples: u32,
}

impl Scene {
    fn new(gpu: &Gpu, format: vk::Format, samples: u32) -> Self {
        let layout = SetLayout::new(gpu, &[Slot::Texture]).unwrap();
        let (vertex, fragment) = (shader!("quad.vert"), shader!("quad.frag"));
        let make = |variant, blend| {
            Pipeline::new(
                gpu,
                &PipelineDesc {
                    vertex: &vertex,
                    fragment: &fragment,
                    variant,
                    sets: &[&layout],
                    push: 20,
                    vertices: &[
                        VertexBuffer {
                            stride: 8,
                            per_instance: false,
                            parts: vec![(0, vk::Format::R32G32_SFLOAT, 0)],
                        },
                        VertexBuffer {
                            stride: 16,
                            per_instance: true,
                            parts: vec![(1, vk::Format::R32G32B32A32_SFLOAT, 0)],
                        },
                    ],
                    colors: &[(format, blend)],
                    depth: Some((gpu.depth_format(), DepthTest::Write)),
                    samples,
                },
            )
            .unwrap()
        };
        let mut uploads = Uploads::new(gpu);
        let mut filled = |usage, bytes: &[u8]| {
            let b = Buffer::new(gpu, bytes.len() as u64, usage, Life::Map).unwrap();
            uploads.buffer(&b, 0, bytes).unwrap();
            b
        };
        let vertex = vk::BufferUsageFlags::VERTEX_BUFFER;
        let corners = filled(vertex, &bytes_of(&[0., 0., 1., 0., 1., 1., 0., 1.]));
        // the whole picture, and its left half
        let places = filled(vertex, &bytes_of(&[-1., -1., 2., 2., -1., -1., 1., 2.]));
        let indices: Vec<u8> = [0u16, 1, 2, 0, 2, 3]
            .iter()
            .flat_map(|i| i.to_le_bytes())
            .collect();
        let indices = filled(vk::BufferUsageFlags::INDEX_BUFFER, &indices);
        let mut desc = ImageDesc::flat(16, 8, RGBA);
        desc.mips = full_mips(16, 8);
        desc.usage |= vk::ImageUsageFlags::TRANSFER_SRC;
        desc.life = Life::Map;
        let picture = Image::new(gpu, &desc).unwrap();
        uploads
            .image(&picture, &[200, 100, 50, 255].repeat(128))
            .unwrap();
        uploads.send().unwrap().unwrap();
        let sampler = Sampler::new(
            gpu,
            &SamplerDesc {
                smooth_mips: true,
                repeat: true,
                anisotropy: 16.0,
                ..SamplerDesc::default()
            },
        )
        .unwrap();
        // the picture and its sampler go out of sight here: the bindings keep them
        let texture = Bindings::new(gpu, &layout, &[Binding::Texture(&picture, &sampler)]).unwrap();
        Self {
            pipeline: make(None, Blend::Replace),
            plain: make(Some(1), Blend::Add),
            gpu: gpu.clone(),
            corners,
            places,
            indices,
            texture,
            samples,
        }
    }

    /// The texture everywhere; then red added in the left half, and something behind it that must not show.
    fn draw(&self, commands: &mut Commands, target: &Image, last: Use) {
        let (width, height) = (target.desc().width, target.desc().height);
        let many = |format, usage| {
            let desc = ImageDesc {
                samples: self.samples,
                usage,
                ..ImageDesc::flat(width, height, format)
            };
            Image::new(&self.gpu, &desc).unwrap()
        };
        let usage = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT;
        let depth = many(self.gpu.depth_format(), usage);
        commands.discard(&depth, Use::Nothing, Use::DepthTarget);
        commands.discard(target, last, Use::ColorTarget);
        let sampled = (self.samples > 1).then(|| {
            let image = many(target.desc().format, vk::ImageUsageFlags::COLOR_ATTACHMENT);
            commands.discard(&image, Use::Nothing, Use::ColorTarget);
            image
        });
        let color = Color {
            image: sampled.as_ref().unwrap_or(target),
            load: Load::Clear([0., 0., 0., 1.]),
            resolve: sampled.as_ref().map(|_| target),
            keep: sampled.is_none(),
        };
        let mut pass = commands
            .draw(&Pass {
                colors: &[color],
                depth: Some(Depth {
                    image: &depth,
                    load: Load::Clear(1.0),
                    resolve: None,
                    keep: false,
                }),
            })
            .unwrap();
        assert!(pass.draw(0, 3, 0..1).is_err(), "no pipeline yet");
        pass.pipeline(&self.pipeline).unwrap();
        pass.vertices(0, &self.corners, 0).unwrap();
        pass.vertices(1, &self.places, 0).unwrap();
        pass.indices(&self.indices, 0, false).unwrap();
        pass.push(&bytes_of(&[1., 1., 1., 1., 0.5])).unwrap();
        assert!(pass.draw_indexed(0, 6, 0, 0..1).is_err(), "no bindings yet");
        pass.bind(0, &self.texture).unwrap();
        pass.draw_indexed(0, 6, 0, 0..1).unwrap();
        pass.pipeline(&self.plain).unwrap();
        assert!(
            pass.draw_indexed(0, 6, 0, 1..2).is_err(),
            "no constants yet"
        );
        pass.push(&bytes_of(&[0.2, 0., 0., 0., 0.25])).unwrap();
        pass.draw_indexed(0, 6, 0, 1..2).unwrap();
        pass.push(&bytes_of(&[0., 0., 1., 0., 0.75])).unwrap();
        pass.draw_indexed(0, 6, 0, 0..1).unwrap();
        assert!(
            pass.draw_indexed(1, 6, 0, 0..1).is_err(),
            "past the indices"
        );
        assert!(
            pass.draw_indexed(0, 6, 0, 2..3).is_err(),
            "past the instances"
        );
        assert!(pass.draw(2, 3, 0..1).is_err(), "past the vertices");
    }
}

fn read(gpu: &Gpu, mut commands: Commands, image: &Image) -> Vec<u8> {
    let d = image.desc();
    let size = d.width as usize * d.height as usize * 4;
    let back = HostBuffer::for_reading(gpu, size as u64).unwrap();
    commands.copy_from_image(image, &back).unwrap();
    commands.copies_end();
    gpu.wait(commands.submit().unwrap()).unwrap();
    back.read(0, size).unwrap()
}

fn near(got: &[u8], want: [u8; 4]) {
    let close = got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1);
    assert!(close, "{got:?} instead of {want:?}");
}

fn target(gpu: &Gpu, width: u32, height: u32) -> Image {
    let desc = ImageDesc {
        usage: DRAWN,
        ..ImageDesc::flat(width, height, RGBA)
    };
    Image::new(gpu, &desc).unwrap()
}

#[test]
fn draws_in_every_size() {
    let Some(gpu) = gpu(&[]) else { return };
    for samples in [1, gpu.samples(4)] {
        let scene = Scene::new(&gpu, RGBA, samples);
        for (width, height) in [(64, 48), (1, 1), (333, 77), (64, 48)] {
            let image = target(&gpu, width, height);
            let mut commands = Commands::new(&gpu).unwrap();
            scene.draw(&mut commands, &image, Use::Nothing);
            commands.transition(&image, Use::ColorTarget, Use::CopySource);
            let pixels = read(&gpu, commands, &image);
            let pixel = |x: u32| &pixels[(height / 2 * width + x) as usize * 4..][..4];
            if width > 1 {
                near(pixel(width / 4), [251, 100, 50, 255]);
                near(pixel(width - 1), [200, 100, 50, 255]);
            }
        }
    }
    assert_eq!(gpu.validation_messages(), 0);
}

#[test]
fn computes_copies_and_makes_levels() {
    let Some(gpu) = gpu(&[]) else { return };
    let usage = vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::TRANSFER_SRC;
    let from = target(&gpu, 32, 32);
    let to = Image::new(
        &gpu,
        &ImageDesc {
            usage: usage | vk::ImageUsageFlags::TRANSFER_DST,
            mips: 2,
            ..ImageDesc::flat(32, 32, RGBA)
        },
    )
    .unwrap();
    let layout = SetLayout::new(&gpu, &[Slot::Texture, Slot::Target, Slot::Uniforms]).unwrap();
    let pipeline = ComputePipeline::new(&gpu, &shader!("invert.comp"), &[&layout], 0).unwrap();
    let sampler = Sampler::new(&gpu, &SamplerDesc::default()).unwrap();
    let mut factor = HostBuffer::new(&gpu, 16, vk::BufferUsageFlags::UNIFORM_BUFFER).unwrap();
    factor.write(0, &bytes_of(&[1., 0.5, 0., 0.])).unwrap();
    assert!(factor.write(8, &[0; 9]).is_err());
    let given = [
        Binding::Texture(&from, &sampler),
        Binding::Target(&to),
        Binding::Uniforms(&factor, 0, 16),
    ];
    assert!(Bindings::new(&gpu, &layout, &given[..2]).is_err());
    let set = Bindings::new(&gpu, &layout, &given).unwrap();

    let mut commands = Commands::new(&gpu).unwrap();
    commands.discard(&from, Use::Nothing, Use::CopyTarget);
    commands.clear(&from, [0.2, 0.4, 0.6, 1.0]);
    commands.transition(&from, Use::CopyTarget, Use::CopyTarget); // one write after the other
    // a part of it, as the lights of a map change
    let mut part = HostBuffer::new(&gpu, 4 * 4 * 2, vk::BufferUsageFlags::empty()).unwrap();
    part.write(0, &[255; 32]).unwrap();
    let rect = Rect {
        x: 28,
        y: 0,
        width: 4,
        height: 2,
    };
    commands
        .copy_to_image(&part, 0, &from, 0, Some(rect))
        .unwrap();
    let outside = Some(Rect { x: 29, ..rect });
    assert!(commands.copy_to_image(&part, 0, &from, 0, outside).is_err());
    commands.transition(&from, Use::CopyTarget, Use::Sampled);
    commands.discard(&to, Use::Nothing, Use::ComputeTarget);
    commands
        .compute(&pipeline, &[&set], &[], [4, 4, 1])
        .unwrap();
    assert!(commands.compute(&pipeline, &[], &[], [4, 4, 1]).is_err());
    commands.transition(&to, Use::ComputeTarget, Use::CopySource);
    // everything that was used may go before it is sent
    drop((part, set, factor, pipeline, layout, sampler, from));
    let small = target(&gpu, 32, 32);
    commands.discard(&small, Use::Nothing, Use::CopyTarget);
    commands.blit(&to, &small, false).unwrap();
    commands.transition(&small, Use::CopyTarget, Use::CopySource);
    let pixels = read(&gpu, commands, &small);
    near(&pixels[16 * 32 * 4..], [204, 204, 255, 255]);
    near(&pixels[31 * 4..], [0, 128, 255, 255]);
    gpu.settle().unwrap();
    assert_eq!(gpu.waiting_to_go(), 0);
    assert_eq!(gpu.validation_messages(), 0);
}

#[test]
fn fills_cubes_volumes_and_packed_pictures() {
    let Some(gpu) = gpu(&[]) else { return };
    let mut uploads = Uploads::new(&gpu);
    let flat = ImageDesc::flat(8, 8, RGBA);
    let cube = ImageDesc {
        shape: Shape::Cube,
        ..flat
    };
    let volume = ImageDesc {
        shape: Shape::Volume,
        depth: 4,
        mips: 2,
        ..flat
    };
    let mut all = vec![(cube, 8 * 8 * 4 * 6), (volume, (8 * 8 * 4 + 4 * 4 * 2) * 4)];
    if gpu.reads_bc7() {
        let format = vk::Format::BC7_UNORM_BLOCK;
        let packed = ImageDesc {
            format,
            mips: 4,
            ..flat
        };
        all.push((packed, (4 + 1 + 1 + 1) * 16));
    }
    for (desc, bytes) in all {
        let image = Image::new(&gpu, &desc).unwrap();
        uploads.image(&image, &vec![7; bytes]).unwrap();
        assert!(uploads.image(&image, &vec![7; bytes - 1]).is_err());
    }
    gpu.wait(uploads.send().unwrap().unwrap()).unwrap();
    assert!(Image::new(&gpu, &ImageDesc { height: 4, ..cube }).is_err());
    assert_eq!(gpu.validation_messages(), 0);
}

#[test]
fn refuses_what_makes_no_sense() {
    let Some(gpu) = gpu(&[]) else { return };
    let usage = vk::BufferUsageFlags::VERTEX_BUFFER;
    assert!(Buffer::new(&gpu, 0, usage, Life::Map).is_err());
    let flat = |w, h| Image::new(&gpu, &ImageDesc::flat(w, h, RGBA));
    assert!(flat(0, 4).is_err() && flat(4, 1 << 20).is_err());
    let small = flat(4, 4).unwrap();
    let mut uploads = Uploads::new(&gpu);
    assert!(uploads.image(&small, &[0; 63]).is_err());
    assert!(uploads.send().unwrap().is_none());
    let (vertex, fragment) = (shader!("quad.vert"), shader!("quad.frag"));
    let desc = PipelineDesc {
        vertex: &vertex[1..],
        fragment: &fragment,
        variant: None,
        sets: &[],
        push: 20,
        vertices: &[],
        colors: &[(RGBA, Blend::Over)],
        depth: None,
        samples: 1,
    };
    assert!(Pipeline::new(&gpu, &desc).is_err());
    let buffer = Buffer::new(&gpu, 16, usage, Life::Map).unwrap();
    let mut commands = Commands::new(&gpu).unwrap();
    assert!(commands.copy_buffer(&buffer, 0, &buffer, 8, 9).is_err());
    assert!(
        commands
            .copy_buffer(&buffer, u64::MAX, &buffer, 0, 2)
            .is_err()
    );
    assert_eq!(gpu.validation_messages(), 0);
}

/// Maps come and go while other threads load: nothing is destroyed under the card, and nothing stays.
#[test]
fn threads_load_while_frames_are_drawn() {
    let Some(gpu) = gpu(&[]) else { return };
    let scene = Scene::new(&gpu, RGBA, 1);
    std::thread::scope(|threads| {
        for n in 0..3u8 {
            let gpu = gpu.clone();
            threads.spawn(move || {
                for round in 0..20u32 {
                    let side = 16 << (round % 5);
                    let mut desc = ImageDesc::flat(side, side, RGBA);
                    desc.mips = full_mips(side, side);
                    desc.usage |= vk::ImageUsageFlags::TRANSFER_SRC;
                    desc.life = [Life::Map, Life::Long, Life::Own][usize::from(n)];
                    let mut uploads = Uploads::new(&gpu);
                    let image = Image::new(&gpu, &desc).unwrap();
                    uploads
                        .image(&image, &vec![n; (side * side * 4) as usize])
                        .unwrap();
                    if round % 3 == 0 {
                        gpu.close(Life::Map);
                    }
                    // every fourth is given up instead
                    if round % 4 != 3 {
                        uploads.send().unwrap();
                    }
                }
            });
        }
        for _ in 0..40 {
            let image = target(&gpu, 64, 64);
            let mut commands = Commands::new(&gpu).unwrap();
            scene.draw(&mut commands, &image, Use::Nothing);
            commands.submit().unwrap();
        }
    });
    gpu.settle().unwrap();
    assert_eq!(gpu.waiting_to_go(), 0);
    assert_eq!(gpu.validation_messages(), 0);
}

#[test]
fn shows_on_a_window_that_changes() {
    let headless = c"VK_EXT_headless_surface";
    let surface = c"VK_KHR_surface";
    let Some(gpu) = gpu(&[]) else { return };
    if !has_extension(headless) {
        // drivers of Windows do not have it; CI runs this on lavapipe
        assert!(std::env::var_os("QWNEXT_REQUIRE_GPU").is_none());
        return println!("skipped: no VK_EXT_headless_surface");
    }
    drop(gpu);
    let Some(gpu) = self::gpu(&[surface, headless]) else {
        return;
    };
    // SAFETY: the instance has the extension, and the window takes the surface.
    let mut window = unsafe {
        let surface = headless_surface(&gpu).unwrap();
        Window::new(&gpu, surface).unwrap()
    };
    let mut shown = 0;
    let mut scene: Option<(vk::Format, Scene)> = None;
    let sizes = [(320, 200), (640, 480), (0, 0), (640, 480), (17, 33)];
    for round in 0..120 {
        let size = sizes[round / 12 % sizes.len()];
        let pace = [Pace::Vsync, Pace::TearFree, Pace::Free][round / 40];
        let Some(mut frame) = window.begin(size, pace).unwrap() else {
            assert_eq!(size, (0, 0));
            continue;
        };
        let d = *frame.image.desc();
        assert_eq!((d.width, d.height), size);
        if round % 10 == 9 {
            continue; // given up: the same image comes again
        }
        if scene.as_ref().is_none_or(|(format, _)| *format != d.format) {
            scene = Some((d.format, Scene::new(&gpu, d.format, 1)));
        }
        let (_, scene) = scene.as_ref().unwrap();
        scene.draw(&mut frame.commands, &frame.image, Use::Shown);
        window.show(frame, Use::ColorTarget).unwrap();
        shown += 1;
    }
    assert!(shown > 80, "{shown}");
    drop(window);
    assert_eq!(gpu.validation_messages(), 0);
}
