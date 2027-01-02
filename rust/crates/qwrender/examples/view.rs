//! Draws a map from a place, as `qwnext-view` of the C++ client does, into a PPM: `tools/compat/check_view.py` compares the
//! two pictures.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]

use qwcore::client::art::NewArt;
use qwcore::client::camera::{Camera, SplitLook, angle_vectors};
use qwcore::client::effects::{Effects, Style, trail_of};
use qwcore::client::looks::color_pair;
use qwcore::client::particles::Particles;
use qwcore::client::scene::{Scene, SceneEntity, SceneOptions, build_scene, shadows_of};
use qwcore::demo::player::DemoPlayer;
use qwcore::fs::Vfs;
use qwcore::proto::effects::TempEvent;
use qwcore::world::collision::{CONTENTS_WATER, Collision};
use qwgpu::*;
use qwrender::*;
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
    let (mut w, mut h, mut bench) = (640, 480, false);
    let mut post = Post {
        fsr: 0,
        ..Post::default()
    };
    let (mut frames, mut pan, mut shadows) = (1, 0.0, 0);
    let (mut fx, mut te) = (false, None);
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
            "--msaa" => post.samples = number() as u32,
            "--scale" => post.scale = number() as i32,
            "--fsr" => post.fsr = number() as i32,
            "--frames" => frames = number() as usize,
            "--pan" => pan = number(),
            "--bloom" => look.bloom = 0.55,
            "--refraction" => look.refraction = number() as u8,
            "--shadows" => shadows = number() as i32,
            "--fx" => fx = true,
            "--te" => te = Some((number() as u8, number())),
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
    let mut effects = Effects::default();
    for style in [
        &mut effects.blasts,
        &mut effects.trails,
        &mut effects.impacts,
        &mut effects.gore,
        &mut effects.gates,
        &mut effects.bolts,
    ] {
        *style = Style::Fire;
    }
    let mut classic = Particles::default();
    let now = f64::from(camera.time);
    let solid = |map: &str| Collision::load(&vfs.read(map, false, 0)?).ok();
    if !demo.is_empty() {
        let mut player = DemoPlayer::open(demo).unwrap();
        let mut hulls: Option<(Vec<u8>, Option<Collision>)> = None;
        loop {
            let left = now - player.time();
            player.advance(left.min(0.02)).unwrap();
            let p = &player.parser;
            if !fx {
                classic.feed(p, p.now);
            } else if now - player.time() <= 4.0 + now.fract() {
                if let Some(map) = p.models.get(1)
                    && hulls.as_ref().is_none_or(|h| h.0 != *map)
                {
                    hulls = Some((map.clone(), solid(&String::from_utf8_lossy(map))));
                }
                effects.feed(p, hulls.as_ref().and_then(|h| h.1.as_ref()), None);
                build_scene(p, track, &mut scene, &SceneOptions::default());
                for e in &scene.entities {
                    let flags = match &*e.model {
                        "progs/missile.mdl" => 1,
                        "progs/grenade.mdl" => 2,
                        _ => continue,
                    };
                    if e.number != 0 {
                        effects.trail(e.number, trail_of(flags, 1), e.origin, p.now);
                    }
                }
            }
            if player.time() >= now || player.finished() {
                break;
            }
        }
        let p = &player.parser;
        build_scene(p, track, &mut scene, &SceneOptions::default());
        styles = Some(p.lightstyles.clone());
        let text = |n: &Vec<u8>| String::from_utf8_lossy(n).into_owned();
        precache = p.models.iter().map(text).collect();
        (camera.origin, camera.angles) = (scene.eye, scene.angles);
        if fx {
            scene.entities.retain(|e| &*e.model != "progs/s_explod.spr");
        }
    }
    let map = if demo.is_empty() {
        map.to_owned()
    } else {
        scene.map.to_string()
    };
    let map = &*map;
    let hulls = solid(map);
    if let Some((kind, age)) = te {
        event(
            &mut effects,
            &mut classic,
            hulls.as_ref(),
            &camera,
            kind,
            age,
            fx,
        );
    }
    let mut fresh = Vec::new();
    let mut clear = false;
    if fx {
        effects.flames(&scene, camera.origin, now);
        clear = effects.take(&mut fresh, hulls.as_ref());
    }
    let clock = effects.clock(now);
    camera.wet = hulls
        .as_ref()
        .is_some_and(|h| h.point_contents(&camera.origin) == CONTENTS_WATER);

    let gpu = Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation") && !bench,
        device: None,
        instance_extensions: Vec::new(),
    })
    .unwrap();
    let began = std::time::Instant::now();
    let mut renderer = Renderer::new(&gpu).unwrap();
    let files = Files {
        skins: Default::default(),
        cache: None,
        vfs,
        palette,
    };
    let mut assets = Assets::new(&gpu, files, NewArt::default());
    assets.options.own_fire = fx;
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
    println!(
        "view: {} entities, {} lights, {} particles",
        entities.len(),
        lights.len(),
        fresh.len() + classic.live().len()
    );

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
    let rgba = vk::Format::R8G8B8A8_UNORM;
    let mut screen = renderer.screen([w, h], post, look.bloom > 0.0).unwrap();
    let round = shadows_of(&scene, shadows, camera.origin);
    let frames = if bench { 3000 } else { frames };
    camera.angles[1] -= pan * (frames - 1) as f32; // the last one looks where it was asked to
    let (mut tickets, mut back) = ([None; 3], None);
    let began = std::time::Instant::now();
    for i in 0..frames {
        let slot = i % 3;
        if let Some(ticket) = tickets[slot] {
            gpu.wait(ticket).unwrap();
        }
        let mut commands = Commands::new(&gpu).unwrap();
        let image = screen
            .render(
                &mut renderer,
                &mut commands,
                slot,
                &look,
                &Dynamic {
                    lights: &lights,
                    shadows: &round,
                },
                assets.relight(),
                &[CameraView {
                    camera,
                    entities: &entities,
                }],
                &SplitLook::default(),
                &EffectsFrame {
                    classic: classic.live(),
                    new: if i == 0 { &fresh } else { &[] },
                    clear: clear && i == 0,
                    clock,
                },
            )
            .unwrap();
        if !rml.is_empty() {
            flats.begin(slot, &flat.overlay).unwrap();
            commands.transition(image, Use::ColorTarget, Use::ColorTarget);
            let mut pass = commands
                .draw(&Pass {
                    colors: &[Color {
                        image,
                        load: Load::Keep,
                        resolve: None,
                        keep: true,
                    }],
                    depth: None,
                })
                .unwrap();
            flats
                .draw(&mut pass, slot, &flat.overlay, (w, h), (rgba, 1, None))
                .unwrap();
        }
        if i + 1 == frames {
            back = Some(screenshot(&gpu, &mut commands, image).unwrap());
        }
        tickets[slot] = Some(commands.submit().unwrap());
        camera.angles[1] += pan;
    }
    gpu.settle().unwrap();
    if bench {
        let each = began.elapsed().as_secs_f64() / f64::from(frames as u32);
        println!("view: {:.1} us a frame", each * 1e6);
    }
    if post.fsr >= 2 {
        println!("view: temporal {}", screen.temporal_active());
    }
    let back = back.unwrap();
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

/// As `--te` of qwnext-view: a temporary entity, or 100 and 101 for a trail and 102 for lightning.
fn event(
    effects: &mut Effects,
    classic: &mut Particles,
    solid: Option<&Collision>,
    camera: &Camera,
    kind: u8,
    age: f32,
    fx: bool,
) {
    let now = f64::from(camera.time);
    let [f, right, _] = angle_vectors(camera.angles);
    let mut pos = std::array::from_fn(|k| camera.origin[k] + f[k] * 160.0);
    if let Some(hulls) = solid {
        let t = hulls.trace_line(&[Default::default()], &camera.origin, &pos);
        let off = match (t.fraction < 1.0, kind) {
            (false, _) => 0.0,
            (_, 3) => 8.0,
            _ => 1.0,
        };
        pos = std::array::from_fn(|k| t.endpos[k] - f[k] * off);
    }
    let time = f64::from(camera.time - age);
    let beside = |s: f32, up: f32| {
        [
            pos[0] + right[0] * s,
            pos[1] + right[1] * s,
            pos[2] + s * up,
        ]
    };
    let one = TempEvent {
        kind,
        count: 4,
        pos,
        time,
    };
    match kind {
        102 if fx => {
            for i in 0..=12 {
                let at = beside((i - 12) as f32 * 5.0, 0.0);
                effects.bolt(at, solid, time - f64::from(12 - i) * 0.04);
            }
        }
        100.. if fx => {
            for i in 0..=40 {
                let at = beside((i - 20) as f32 * 8.0, 0.15);
                let flags = if kind == 100 { 1 } else { 2 };
                effects.trail(1, flags, at, time - f64::from(40 - i) * 0.01);
            }
        }
        _ if fx => effects.effect(one, solid),
        _ => {
            classic.effect(one);
            let mut t = time;
            while t < now {
                classic.run(t);
                t += 0.02;
            }
        }
    }
}
