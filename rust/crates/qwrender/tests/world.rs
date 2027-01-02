//! A made-up room on a real card, or lavapipe, under the validation layers.
//! Without Vulkan the drawing test says so and passes, unless `QWNEXT_REQUIRE_GPU` is set, as in CI.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]

use qwcore::client::camera::Camera;
use qwcore::world::bsp::{BspModel, BspWorld, WorldFace, WorldTexture, WorldVertex};
use qwcore::world::lightmap::{build_lightmap_atlas, update_lightmap_atlas};
use qwcore::world::mdl::{MdlModel, MdlVertex};
use qwgpu::*;
use qwrender::*;
use sha1::{Digest, Sha1};

/// A wall across x = `x`, seen from the origin, with 2x2 luxels of light.
fn wall(w: &mut BspWorld, x: f32, half: f32, texture: i32, lit: bool) {
    let first = w.vertices.len() as u32;
    let corners = [(half, half), (-half, half), (-half, -half), (half, -half)];
    for (i, (y, z)) in corners.into_iter().enumerate() {
        w.vertices.push(WorldVertex {
            pos: [x, y, z],
            st: [y, z],
            lm: [[0.5, 0.5], [1.5, 0.5], [1.5, 1.5], [0.5, 1.5]][i],
        });
    }
    w.faces.push(WorldFace {
        first_index: w.indices.len() as u32,
        index_count: 6,
        texture,
        lm_w: if lit { 2 } else { 0 },
        lm_h: if lit { 2 } else { 0 },
        lightofs: if lit { 0 } else { -1 },
        styles: [if lit { 0 } else { 255 }, 255, 255, 255],
        ..WorldFace::default()
    });
    w.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
}

fn flat(name: &str, color: u8) -> WorldTexture {
    WorldTexture {
        name: name.into(),
        width: 16,
        height: 16,
        pixels: vec![color; 256],
        ..WorldTexture::default()
    }
}

#[test]
fn draws_a_room() {
    let required = std::env::var_os("QWNEXT_REQUIRE_GPU").is_some();
    let gpu = match Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation"),
        device: None,
        instance_extensions: Vec::new(),
    }) {
        Ok(gpu) => gpu,
        Err(e) => {
            assert!(!required, "{e}");
            println!("skipped: {e}");
            return;
        }
    };
    let mut palette = [0; 768];
    palette[3..12].copy_from_slice(&[200, 0, 0, 0, 200, 0, 0, 0, 200]); // 1 red, 2 green, 3 blue

    // part 0: a red wall far away; part 1: a small pane of water before it
    let mut w = BspWorld {
        textures: vec![flat("wall", 1), flat("*water", 2)],
        lighting: vec![128; 4],
        ..BspWorld::default()
    };
    wall(&mut w, 200.0, 400.0, 0, true);
    wall(&mut w, 100.0, 20.0, 1, false);
    w.models = (0..2)
        .map(|first_face| BspModel {
            first_face,
            num_faces: 1,
        })
        .collect();
    let mut atlas = build_lightmap_atlas(&mut w, &[1.0; 64]);
    // a blue triangle, nearer and to the left
    let corner = |y, z| MdlVertex {
        pos: [0.0, y, z],
        st: [0.5, 0.5],
        ..MdlVertex::default()
    };
    let mdl = MdlModel {
        skin_width: 1,
        skin_height: 1,
        skin: vec![3],
        verts_per_pose: 3,
        poses: vec![corner(-10.0, 0.0), corner(10.0, 0.0), corner(0.0, 20.0)],
        ..MdlModel::default()
    };

    let mut up = Uploads::new(&gpu);
    let mut r = Renderer::new(&gpu).unwrap();
    let world = World::new(&gpu, &mut up, &w, &atlas, &palette, Vec::new()).unwrap();
    r.set_world(Some(world)).unwrap();
    let model = Model::new(&gpu, &mut up, &mdl, &palette, None).unwrap();
    let model = r.add_model(model).unwrap();
    up.send().unwrap();

    let side = 64;
    let back = HostBuffer::for_reading(&gpu, side * side * 4).unwrap();
    let mut shot = |look: &Look, entities: &[Entity], samples: u32, lit: Option<Lit<'_>>| {
        let samples = gpu.samples(samples);
        let format = vk::Format::R8G8B8A8_UNORM;
        let image = |format, samples, usage| {
            let flat = ImageDesc::flat(side as u32, side as u32, format);
            let desc = ImageDesc {
                samples,
                usage,
                ..flat
            };
            Image::new(&gpu, &desc).unwrap()
        };
        let drawn = vk::ImageUsageFlags::COLOR_ATTACHMENT;
        let color = image(format, 1, drawn | vk::ImageUsageFlags::TRANSFER_SRC);
        let many = image(format, samples, drawn);
        let zs = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT;
        let depth = image(gpu.depth_format(), samples, zs);
        let mut commands = Commands::new(&gpu).unwrap();
        r.begin(
            &mut commands,
            0,
            format,
            samples,
            look,
            &Dynamic::default(),
            lit,
        )
        .unwrap();
        commands.discard(&color, Use::Nothing, Use::ColorTarget);
        commands.discard(&many, Use::Nothing, Use::ColorTarget);
        commands.discard(&depth, Use::Nothing, Use::DepthTarget);
        let mut pass = commands
            .draw(&Pass {
                colors: &[Color {
                    image: if samples > 1 { &many } else { &color },
                    load: Load::Clear([0.0; 4]),
                    resolve: (samples > 1).then_some(&color),
                    keep: samples == 1,
                }],
                depth: Some(Depth {
                    image: &depth,
                    load: Load::Clear(1.0),
                    resolve: None,
                    keep: false,
                }),
            })
            .unwrap();
        let view = View {
            camera: Camera::default(),
            entities,
            part: Rect {
                width: side as u32,
                height: side as u32,
                ..Rect::default()
            },
        };
        r.draw(&mut pass, &view).unwrap();
        drop(pass);
        commands.transition(&color, Use::ColorTarget, Use::CopySource);
        commands.copy_from_image(&color, &back).unwrap();
        commands.copies_end();
        gpu.wait(commands.submit().unwrap()).unwrap();
        let pixels = back.read(0, (side * side * 4) as usize).unwrap();
        move |x: usize, y: usize| {
            let at = (y * side as usize + x) * 4;
            [pixels[at], pixels[at + 1], pixels[at + 2]]
        }
    };
    let blue = Entity {
        origin: [50.0, 30.0, -8.0],
        outline: Some(0xff_ff_ff),
        ..Entity::new(Thing::Model(model))
    };
    let pane = Entity::new(Thing::Brush(1));
    let look = Look::default();

    let at = shot(&look, &[blue, pane], 1, None);
    let [red, _, _] = at(60, 5);
    assert!(red > 180 && at(60, 5)[1] == 0, "the wall: {:?}", at(60, 5));
    assert_eq!(at(32, 32), [0, 200, 0], "the water");
    assert_eq!(at(13, 32), [0, 0, 200], "the model, to the left");
    let many = shot(&look, &[blue, pane], 4, None);
    assert_eq!(many(13, 32), [0, 0, 200], "with samples");

    let clear = Look { water: 0.5, ..look };
    let [r1, g1, _] = shot(&clear, &[pane], 1, None)(32, 32);
    assert!(r1 > 20 && g1 > 20, "wall through water: {r1} {g1}");
    let white = Look {
        walls: Some(Flat::Color(0xff_ff_ff)),
        ..look
    };
    let p = shot(&white, &[], 1, None)(32, 32);
    assert!(p[1] > 100 && p[1] == p[2], "without texture: {p:?}");

    // the light goes out
    let (first, last) = update_lightmap_atlas(&mut atlas, &w, &[0.0; 64], None);
    let lit = Lit {
        atlas: &atlas,
        rows: first..last,
    };
    assert_eq!(shot(&look, &[], 1, Some(lit))(60, 5), [0; 3]);

    use qwcore::client::{
        camera::{Kind, SplitLook},
        effects::FxParticle,
        particles::Particle,
    };
    let views = [&pane, &blue].map(|e| CameraView {
        camera: Camera::default(),
        entities: std::slice::from_ref(e),
    });
    let spark = FxParticle {
        org: [20., 0., 0.],
        size0: 6.,
        size1: 6.,
        ..Default::default()
    };
    let dot = Particle {
        org: [16., 0., 0.],
        color: 3,
        ..Default::default()
    };
    for (scale, fsr, fxaa, bloom, samples, n) in [
        (100, 0, false, 0., 1, 1),
        (67, 1, true, 0.55, 1, 1),
        (67, 2, true, 0.55, 1, 1),
        (100, 3, false, 0., 1, 1),
        (150, 0, false, 0.55, 4, 2),
        (100, 0, true, 0., 1, 2),
    ] {
        let mut screen = r
            .screen(
                [128, 128],
                Post {
                    scale,
                    fsr,
                    fxaa,
                    samples,
                    ..Default::default()
                },
                bloom > 0.,
            )
            .unwrap();
        let look = Look {
            bloom,
            refraction: 2,
            model_outline: 2.,
            ..clear
        };
        let split = SplitLook {
            kind: if samples > 1 {
                Kind::Beside
            } else {
                Kind::Small
            },
            ..Default::default()
        };
        let mut pictures = Vec::new();
        for i in 0..4 {
            let mut cmd = Commands::new(&gpu).unwrap();
            let effects = EffectsFrame {
                classic: if i == 1 { &[dot] } else { &[] },
                new: if i == 2 { &[spark] } else { &[] },
                clock: if i == 3 { 2. } else { 0.1 },
                clear: false,
            };
            let image = screen
                .render(
                    &mut r,
                    &mut cmd,
                    0,
                    &look,
                    &Dynamic::default(),
                    None,
                    &views[..n],
                    &split,
                    &effects,
                )
                .unwrap();
            let shot = screenshot(&gpu, &mut cmd, image).unwrap();
            gpu.wait(cmd.submit().unwrap()).unwrap();
            pictures.push(shot.read(0, 128 * 128 * 4).unwrap());
        }
        assert!(pictures[0] != pictures[1], "classic {scale}");
        assert!(pictures[0] != pictures[2], "spark {scale}");
        if fsr >= 2 && std::env::var_os("QWNEXT_REQUIRE_TEMPORAL").is_some() {
            assert!(screen.temporal_active());
        }
        if !screen.temporal_active() {
            assert!(pictures[0] == pictures[3], "expired {scale}");
        }
    }
    gpu.settle().unwrap();
    assert_eq!(gpu.validation_messages(), 0);
}

#[test]
fn shaders_are_those_of_the_cpp_client() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let list = std::fs::read_to_string(here.join("shaders/sources.txt")).unwrap();
    for line in list.lines() {
        let (known, name) = line.split_once(' ').unwrap();
        let mut text = std::fs::read(here.join("../../../src/render").join(name)).unwrap();
        text.retain(|&c| c != b'\r');
        let now: String = Sha1::digest(&text)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(known, now, "{name} changed: run shaders/build.sh");
    }
}
