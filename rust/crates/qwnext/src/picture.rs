//! `--picture`: a frame into a file, without a window. `qwnext-view` of the C++ client takes the same options, to compare the two.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qwcore::client::camera::Camera;
use qwcore::client::live::Session;
use qwcore::client::particles::Particles;
use qwcore::client::scene::{Entity, Scene, Who};
use qwcore::fs::Vfs;
use qwrender::{Frame, Overlay, Renderer};

use crate::Failure;
use crate::assets::{Stage, load};
use crate::game::{Game, Input};

/// How much longer than asked the map may take to come.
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
}

pub fn write_ppm(file: &Path, [w, h]: [u32; 2], rgba: &[u8]) -> std::io::Result<()> {
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    let texels = rgba.as_chunks::<4>().0;
    out.extend(texels.iter().flat_map(|&[r, g, b, _]| [r, g, b]));
    std::fs::write(file, out)
}

pub fn take(shot: Shot) -> Result<(), Failure> {
    let map = format!("maps/{}.bsp", shot.map);
    let names: Vec<_> = shot.models.iter().map(|e| e.model.clone()).collect();
    let loaded = load(
        Vfs::new(&shot.base, b""),
        map.as_bytes(),
        &names,
        &[],
        false,
    )?;
    let mut r = Renderer::offscreen(shot.size)?;
    let mut stage = Stage::new(loaded, &mut r)?;
    let (origin, angles) = shot.from.map_or(stage.spawn(), |at| (at, shot.angles));
    let mut scene = Scene {
        entities: shot.models,
        ..Default::default()
    };
    for (i, e) in scene.entities.iter_mut().enumerate() {
        e.who = Who::Entity(900 + i);
    }
    let mut particles = Particles::default();
    let draws = stage.resolve(&mut scene, shot.time, None, &mut particles, &mut r)?;
    r.draw(&Frame {
        camera: Some(Camera {
            origin,
            angles,
            fov: shot.fov,
            time: shot.time,
        }),
        draws: &draws,
        lights: &[],
        particles: &[],
        overlay: &Overlay::default(),
        gamma: 1.0,
        contrast: 1.0,
    })?;
    write_ppm(&shot.out, shot.size, &r.pixels())?;
    println!("{} drew {map} into {}", r.gpu(), shot.out.display());
    Ok(())
}

/// What a game on a server shows after a time. One who joins to play stands still.
pub fn of_game(
    session: Session,
    base: PathBuf,
    out: &Path,
    size: [u32; 2],
    fov: f32,
    time: Duration,
) -> Result<(), Failure> {
    let mut r = Renderer::offscreen(size)?;
    let mut game = Game::new(session, base, fov, 1.0, &mut r)?;
    game.sound.set_muted(true);
    let start = Instant::now();
    let mut frames = 0;
    while start.elapsed() < time || !game.is_shown() {
        if start.elapsed() > time + PATIENCE {
            return Err("the map did not come".into());
        }
        game.frame(&Input::default(), &mut r)?;
        frames += 1;
    }
    write_ppm(out, size, &r.pixels())?;
    game.leave();
    println!(
        "{frames} frames with {}, the last in {}",
        r.gpu(),
        out.display()
    );
    Ok(())
}
