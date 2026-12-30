//! `--picture`: a frame into a file, without a window. `qwnext-view` of the C++ client takes the same options, to compare the two.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qwcore::client::camera::Camera;
use qwcore::client::look::Look;
use qwcore::client::particles::Particles;
use qwcore::client::scene::{Entity, Scene, Who};
use qwcore::fs::Vfs;
use qwcore::proto::svc::Parser;
use qwrender::{Frame, Overlay, Renderer};

use crate::assets::{Stage, load};
use crate::client::{Client, Setup};
use crate::sky::Sky;
use crate::{Failure, effects};

/// How long the map may take to come.
const PATIENCE: Duration = Duration::from_secs(30);

pub struct Shot {
    pub out: PathBuf,
    /// `NAME` of `maps/NAME.bsp`.
    pub map: String,
    pub base: PathBuf,
    pub size: [u32; 2],
    pub fov: f32,
    /// `None`: where a player appears.
    pub from: Option<[f32; 3]>,
    pub angles: [f32; 3],
    pub time: f64,
    pub models: Vec<Entity>,
    pub look: Look,
    /// `--te`: the number of a [`TempEvent`] in front of the camera, or 100 a rocket, 101 a grenade, 102 lightning; and for how
    /// long it has been there.
    pub effect: Option<[f32; 2]>,
}

pub fn write_ppm(file: &Path, [w, h]: [u32; 2], rgba: &[u8]) -> std::io::Result<()> {
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    let texels = rgba.as_chunks::<4>().0;
    out.extend(texels.iter().flat_map(|&[r, g, b, _]| [r, g, b]));
    std::fs::write(file, out)
}

pub fn take(shot: Shot) -> Result<(), Failure> {
    let map_file = format!("maps/{}.bsp", shot.map);
    let names: Vec<_> = shot.models.iter().map(|e| e.model.clone()).collect();
    let loaded = load(
        Vfs::new(&shot.base, b""),
        map_file.as_bytes(),
        &names,
        &[],
        &shot.look,
    )?;
    let mut r = Renderer::offscreen(shot.size)?;
    r.set_look(&shot.look);
    let mut stage = Stage::new(loaded, &mut r)?;
    let (origin, angles) = shot.from.map_or(stage.spawn(), |at| (at, shot.angles));
    let mut scene = Scene {
        entities: shot.models,
        ..Default::default()
    };
    for (i, e) in scene.entities.iter_mut().enumerate() {
        e.who = Who::Entity(900 + i);
        if e.is_body() {
            // a player of our team, in the colours of the model when there are no others
            e.colors = Some([1, 6]);
            shot.look.wear(e, true, String::new(), 0);
        }
    }
    scene.eye = origin;
    let (look, now) = (&shot.look, shot.time);
    let mut particles = Particles::default();
    stage.light(&[const { Vec::new() }; 64], now, look, &mut r);
    let mut p = Parser::new();
    if let Some([kind, age]) = shot.effect {
        let then = now - f64::from(age);
        let spot = effects::spot(&stage.hulls, (origin, angles), kind as i32);
        effects::put(&mut particles, &mut p, look, &stage.hulls, spot, then);
        for i in 1..=(age * 50.0) as i32 {
            particles.frame(&p, then + f64::from(i) * 0.02, look);
        }
    }
    particles.frame(&p, now, look);
    effects::begin(&mut particles, &p, now, &mut scene, look, &stage.hulls);
    let draws = stage.resolve(&mut scene, now, look, &mut particles, &mut r)?;
    let (extras, of_map) = stage.extras();
    let around = (&stage.hulls, extras);
    effects::send(&mut particles, now, &scene, look, around, &mut r)?;
    Sky::default().wait(look, of_map, (&shot.base, b""), &mut r)?;
    let live = particles.live().iter();
    let live: Vec<_> = live.map(|p| (p.at, p.color)).collect();
    r.draw(&Frame {
        camera: Some(Camera {
            origin,
            angles,
            fov: shot.fov,
            time: shot.time,
        }),
        draws: &draws,
        lights: &scene.lights,
        particles: &live,
        overlay: &Overlay::default(),
        gamma: shot.look.gamma,
        contrast: shot.look.contrast,
    })?;
    write_ppm(&shot.out, shot.size, &r.pixels())?;
    println!("{} drew {map_file} into {}", r.gpu(), shot.out.display());
    Ok(())
}

/// What the program shows after a time: the menu, or a game on a server. One who joins to play stands still.
pub fn of_client(
    setup: Setup,
    server: Option<(String, bool)>,
    out: &Path,
    size: [u32; 2],
    commands: &str,
    time: Duration,
) -> Result<(), Failure> {
    let mut r = Renderer::offscreen(size)?;
    let mut client = Client::new(setup, &mut r)?;
    client.sound.set_muted(true);
    if let Some((server, watch)) = &server {
        client.join(server, *watch);
    }
    let start = Instant::now();
    let mut waits = server.is_some();
    let mut begun = start;
    let mut frames = 0;
    while waits || begun.elapsed() < time {
        if waits && client.is_shown() || !waits && frames == 0 {
            (waits, begun) = (false, Instant::now());
            client.shell.add(commands);
        }
        if waits && !client.joins() && !client.error().is_empty() {
            return Err(client.error().into());
        }
        if waits && start.elapsed() > PATIENCE {
            return Err("the map did not come".into());
        }
        client.frame(&mut r)?;
        frames += 1;
    }
    write_ppm(out, size, &r.pixels())?;
    client.leave();
    println!(
        "{frames} frames with {}, the last in {}",
        r.gpu(),
        out.display()
    );
    Ok(())
}
