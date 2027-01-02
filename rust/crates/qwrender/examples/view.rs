//! Draws a map from a place, as `qwnext-view` of the C++ client does, into a PPM: `tools/compat/check_view.py` compares the
//! two pictures.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]

use qwcore::client::art::NewArt;
use qwcore::client::camera::Camera;
use qwcore::client::looks::color_pair;
use qwcore::client::scene::{Scene, SceneEntity, SceneOptions, build_scene};
use qwcore::demo::player::DemoPlayer;
use qwcore::fs::Vfs;
use qwgpu::*;
use qwrender::{Assets, Dynamic, Files, Flats, LightOptions, Look, Renderer, View};
use qwui::{Drawn, Host, Ui, default_fonts};

struct Told;
impl Host for Told {
    fn log(&mut self, _serious: bool, text: &str) {
        println!("rmlui: {text}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut at = args.iter().map(String::as_str);
    let (mut basedir, mut map, mut out) = ("", "", "");
    let mut camera = Camera::default();
    let (mut w, mut h, mut samples, mut bench) = (640, 480, 1, false);
    let mut look = Look::default();
    let (mut scene, mut precache) = (Scene::default(), Vec::new());
    let (mut demo, mut track) = ("", -1);
    let (mut rml, mut ui_folder) = ("", "ui");
    let mut shell = -1;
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
            "--shell" => shell = 0x40_80_ff,
            "--rml" => rml = at.next().unwrap(),
            "--ui" => ui_folder = at.next().unwrap(),
            "--demo" => demo = at.next().unwrap(),
            "--track" => track = number() as i32,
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
                let n = scene.entities.len();
                let mut e = SceneEntity {
                    model: name.into(),
                    origin: [number(), number(), number()],
                    angles: [0.0, number(), 0.0],
                    frame: number() as i32,
                    number: 900 + n,
                    shell,
                    ..SceneEntity::default()
                };
                if name == "progs/player.mdl" {
                    let color = [4, 13, 22][n % 3];
                    (e.colors, e.slot) = (color_pair(color, color), n as i32);
                }
                precache.push(name.to_owned());
                scene.entities.push(e);
            }
            "--basedir" => basedir = at.next().unwrap(),
            "--map" => map = at.next().unwrap(),
            "--out" => out = at.next().unwrap(),
            other => panic!("what is {other}?"),
        }
    }

    let vfs = Vfs::new(basedir, "qw");
    let palette = vfs.read("gfx/palette.lmp", false, 0).unwrap()[..768]
        .try_into()
        .unwrap();
    let mut styles = None;
    if !demo.is_empty() {
        let mut player = DemoPlayer::open(demo).unwrap();
        loop {
            let left = f64::from(camera.time) - player.time();
            player.advance(left.min(0.02)).unwrap();
            if player.time() >= f64::from(camera.time) || player.finished() {
                break;
            }
        }
        let p = &player.parser;
        build_scene(p, track, &mut scene, &SceneOptions::default());
        styles = Some(p.lightstyles.clone());
        let text = |n: &Vec<u8>| String::from_utf8_lossy(n).into_owned();
        precache = p.models.iter().map(text).collect();
        (camera.origin, camera.angles) = (scene.eye, scene.angles);
    }
    let map = if demo.is_empty() { map } else { &*scene.map };

    let gpu = Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation") && !bench,
        device: None,
        instance_extensions: Vec::new(),
    })
    .unwrap();
    let samples = gpu.samples(samples);
    let began = std::time::Instant::now();
    let mut renderer = Renderer::new(&gpu).unwrap();
    let files = Files {
        skins: Default::default(),
        cache: None,
        vfs,
        palette,
    };
    let mut assets = Assets::new(&gpu, files, NewArt::default());
    assets.begin(&mut renderer, map, &precache, art).unwrap();
    assets.step(&mut renderer, true).unwrap();
    println!("view: ready in {} ms", began.elapsed().as_millis());
    let time = f64::from(camera.time);
    if let Some(styles) = &styles {
        assets.animate(styles, time, false);
    }
    // the first look asks for what nobody announced
    let mut entities = assets.resolve(&mut renderer, &scene, time);
    while assets.busy() {
        assets.step(&mut renderer, true).unwrap();
        entities = assets.resolve(&mut renderer, &scene, time);
    }
    let lights = assets.lights(&scene, &LightOptions::default());
    for problem in assets.take_problems() {
        println!("{problem}");
    }
    println!("view: {} entities, {} lights", entities.len(), lights.len());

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
    let mut flats = Flats::new(&gpu).unwrap();
    let mut flat = Drawn::default();
    if !rml.is_empty() {
        let mut ui = Ui::new(Box::new(Told), w, h).unwrap();
        default_fonts(&mut ui, &format!("{ui_folder}/fonts"));
        let page = ui.open(rml).unwrap();
        ui.show(page, true);
        ui.render(&mut flat);
        println!("view: rml {rml}, {} draws", flat.overlay.draws.len());
        flats.change(&mut flat.changes).unwrap();
    }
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
                &Dynamic {
                    lights: &lights,
                    ..Dynamic::default()
                },
                assets.relight(),
            )
            .unwrap();
        flats.begin(slot, &flat.overlay).unwrap();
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
        if samples == 1 {
            let kind = (rgba, 1, Some(gpu.depth_format()));
            let size = (w, h);
            flats
                .draw(&mut pass, slot, &flat.overlay, size, kind)
                .unwrap();
        }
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
