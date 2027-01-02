//! Draws a map from a place, as `qwnext-view` of the C++ client does, into a PPM: `tools/compat/check_view.py` compares the
//! two pictures.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use qwcore::client::art::{Art, NewArt, Prepared};
use qwcore::client::camera::Camera;
use qwcore::fs::Vfs;
use qwcore::world::lightmap::FloorLight;
use qwcore::world::mdl::mdl_pose;
use qwgpu::*;
use qwrender::{Dynamic, Entity, Look, Model, Renderer, Thing, View, World, texture};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut at = args.iter().map(String::as_str);
    let (mut basedir, mut map, mut out) = ("", "", "");
    let mut camera = Camera::default();
    let (mut w, mut h, mut samples, mut bench) = (640, 480, 1, false);
    let mut look = Look::default();
    let mut asked = Vec::new();
    let mut shell = None;
    let mut art = NewArt::default();
    while let Some(arg) = at.next() {
        let mut number = || at.next().unwrap().parse::<f32>().unwrap();
        match arg {
            "--pos" => camera.origin = [number(), number(), number()],
            "--angles" => camera.angles = [number(), number(), number()],
            "--fov" => camera.fov_x = number(),
            "--time" => camera.time = number(),
            "--water" => look.water = number(),
            "--caustics" => look.caustics = number(),
            "--contrast" => look.contrast = number(),
            "--map-light" => look.map_light = number(),
            "--msaa" => samples = number() as u32,
            "--aniso" => look.filter.anisotropy = number(),
            "--size" => (w, h) = (number() as u32, number() as u32),
            "--sky3d" => look.deep_sky = true,
            "--outline" => look.world_outline = number(),
            "--shell" => shell = Some(0x40_80_ff),
            "--bench" => bench = true,
            "--newart" => {
                let list = at.next().unwrap();
                let has = |what| i32::from(list == "all" || list.contains(what));
                art.world = if list.contains("competitive") {
                    6
                } else {
                    has("world")
                };
                (art.weapons, art.items, art.players) =
                    (has("weapons"), has("items"), has("players"));
            }
            "--model" => {
                let name = at.next().unwrap();
                let mut number = || at.next().unwrap().parse::<f32>().unwrap();
                let origin = [number(), number(), number()];
                asked.push((name, origin, number(), number() as i32));
            }
            "--basedir" => basedir = at.next().unwrap(),
            "--map" => map = at.next().unwrap(),
            "--out" => out = at.next().unwrap(),
            other => panic!("what is {other}?"),
        }
    }

    let vfs = Vfs::new(basedir, "qw");
    let palette: [u8; 768] = vfs.read("gfx/palette.lmp", false, 0).unwrap()[..768]
        .try_into()
        .unwrap();

    let gpu = Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation") && !bench,
        device: None,
        instance_extensions: Vec::new(),
    })
    .unwrap();
    let samples = gpu.samples(samples);
    let began = std::time::Instant::now();
    let art = Art {
        vfs: &vfs,
        palette: &palette,
        settings: &art,
        skins: &Default::default(),
        cache: None,
    };
    let names: Vec<String> = asked.iter().map(|m| m.0.to_owned()).collect();
    let ready = Mutex::new(Vec::new());
    let prepared = art.prepare(map, &names, &AtomicBool::new(false), |i, t| {
        let mut up = Uploads::new(&gpu);
        let image = texture(&gpu, &mut up, t, &palette).unwrap();
        up.send().unwrap();
        let mut ready = ready.lock().unwrap();
        if ready.len() <= i {
            ready.resize(i + 1, None);
        }
        ready[i] = Some(image);
    });
    let Prepared {
        world,
        item_brushes,
        atlas,
        ..
    } = prepared.unwrap().unwrap();
    let floor = FloorLight::new(&world);
    let mut up = Uploads::new(&gpu);
    let mut renderer = Renderer::new(&gpu).unwrap();
    let on_card = World::new(
        &gpu,
        &mut up,
        &world,
        &atlas,
        &palette,
        ready.into_inner().unwrap(),
    )
    .unwrap();
    renderer.set_world(Some(on_card)).unwrap();
    let entities: Vec<Entity> = asked
        .iter()
        .map(|&(name, origin, yaw, frame)| {
            let mut e = if let Some(&part) = item_brushes.get(name) {
                Entity::new(Thing::Brush(part))
            } else {
                let loaded = art.read_model(name);
                let (mdl, skin) = (loaded.mdl.unwrap(), loaded.skins.first());
                let skin = skin.and_then(Option::as_ref);
                let model = Model::new(&gpu, &mut up, &mdl, &palette, skin).unwrap();
                let id = renderer.add_model(model).unwrap();
                let pose = mdl_pose(&mdl, frame, 0.0);
                Entity {
                    pose,
                    before: pose,
                    shell,
                    shaded: true,
                    light: floor.at(&atlas, origin).clamp(0.3, 1.0),
                    ..Entity::new(Thing::Model(id))
                }
            };
            e.origin = origin;
            e.angles[1] = yaw;
            e
        })
        .collect();
    if let Some(ticket) = up.send().unwrap() {
        gpu.wait(ticket).unwrap();
    }
    println!("view: ready in {} ms", began.elapsed().as_millis());

    let (rgba, drawn) = (
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
    );
    let target = |format, samples, usage| {
        let desc = ImageDesc {
            samples,
            usage,
            ..ImageDesc::flat(w, h, format)
        };
        Image::new(&gpu, &desc).unwrap()
    };
    let color = target(rgba, 1, drawn);
    let many = target(rgba, samples, vk::ImageUsageFlags::COLOR_ATTACHMENT);
    let zs = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT;
    let depth = target(gpu.depth_format(), samples, zs);
    let whole = Rect {
        width: w,
        height: h,
        ..Rect::default()
    };
    let back = HostBuffer::for_reading(&gpu, u64::from(w) * u64::from(h) * 4).unwrap();
    let frames = if bench { 3000 } else { 1 };
    let mut tickets = [None; 3];
    let began = std::time::Instant::now();
    for i in 0..frames {
        let slot = i % 3;
        if let Some(ticket) = tickets[slot] {
            gpu.wait(ticket).unwrap();
        }
        let mut commands = Commands::new(&gpu).unwrap();
        renderer
            .begin(
                &mut commands,
                slot,
                rgba,
                samples,
                &look,
                &Dynamic::default(),
                None,
            )
            .unwrap();
        for image in [&color, &many] {
            commands.discard(image, Use::CopySource, Use::ColorTarget);
        }
        commands.discard(&depth, Use::DepthTarget, Use::DepthTarget);
        let mut pass = commands
            .draw(&Pass {
                colors: &[Color {
                    image: if samples > 1 { &many } else { &color },
                    load: Load::Clear([0.0, 0.0, 0.0, 1.0]),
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
            camera,
            entities: &entities,
            part: whole,
        };
        renderer.draw(&mut pass, &view).unwrap();
        drop(pass);
        commands.transition(&color, Use::ColorTarget, Use::CopySource);
        if i + 1 == frames {
            commands.copy_from_image(&color, &back).unwrap();
        }
        tickets[slot] = Some(commands.submit().unwrap());
    }
    gpu.settle().unwrap();
    if bench {
        let each = began.elapsed().as_secs_f64() / f64::from(frames as u32);
        println!("view: {:.1} us a frame", each * 1e6);
    }
    let pixels = back.read(0, back.size() as usize).unwrap();
    let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
    ppm.extend(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]]),
    );
    std::fs::write(out, ppm).unwrap();
    println!(
        "view: {map}, validation messages {}",
        gpu.validation_messages()
    );
}
