//! What goes over the scene besides the models: the effects of `r_particles 2`, rain, halos, fog and shadows.

use qwcore::client::camera::axes;
use qwcore::client::look::Look;
use qwcore::client::particles::Particles;
use qwcore::client::scene::Scene;
use qwcore::proto::svc::{Parser, TempEvent};
use qwcore::world::collision::{Collision, Physent, WATER};
use qwcore::world::extras::Extras;
use qwcore::world::{Vec3, mdl};
use qwrender::{Mood, Renderer};

/// `r_particles` with the effects of [`qwcore::client::effects`].
const OURS: u8 = 2;

/// Before the models are looked up, as the fire of the torches of the map is drawn by the effects then.
pub fn begin(
    all: &mut Particles,
    p: &Parser,
    now: f64,
    scene: &mut Scene,
    look: &Look,
    map: &Collision,
) {
    if look.particles == OURS {
        all.effects.feed(p, now, scene, look, Some(map));
        all.effects.flames(scene, now);
    }
}

/// After that, when the trails are there too.
pub fn send(
    all: &mut Particles,
    now: f64,
    scene: &Scene,
    look: &Look,
    (map, extras): (&Collision, &Extras),
    r: &mut Renderer,
) -> Result<(), qwrender::Error> {
    let (finish, eye): (_, Vec3) = (&look.finish, scene.eye);
    let inside = map.world_contents(eye);
    r.set_mood(Mood {
        fog: finish.fog_in(inside),
        shadows: finish.shadows_of(scene, eye),
        wet: inside == WATER,
    });
    if look.particles != OURS {
        return Ok(());
    }
    let effects = &mut all.effects;
    effects.coronas(&extras.lamps, eye, now, finish.coronas);
    effects.rain(map, &extras.sky, eye, now, finish.rain);
    let (new, clear) = effects.take(Some(map));
    r.add_effects(&new, effects.clock(now), clear)
}

/// Where `--te` puts its effect: 160 units ahead, or on the wall that is before that.
pub fn spot(map: &Collision, (eye, angles): (Vec3, Vec3), kind: i32) -> (Vec3, Vec3, i32) {
    let [ahead, right, _] = axes(angles);
    let to = [0, 1, 2].map(|k| eye[k] + ahead[k] * 160.0);
    let t = map.trace_line(&[Physent::WORLD], eye, to);
    let back = match t.fraction < 1.0 {
        true if kind == EXPLOSION => 8.0,
        true => 1.0,
        false => 0.0,
    };
    let at = [0, 1, 2].map(|k| t.endpos[k] - ahead[k] * back);
    (at, right, kind)
}

const EXPLOSION: i32 = 3;

/// Puts an event of the game there, or what flew by until then: 100 a rocket, 101 a grenade, 102 lightning over the wall. As
/// `--te` of `qwnext-view` does.
pub fn put(
    all: &mut Particles,
    p: &mut Parser,
    look: &Look,
    map: &Collision,
    (at, right, kind): (Vec3, Vec3, i32),
    then: f64,
) {
    let past = |step: i32, long: f64| then - f64::from(step) * long;
    all.frame(p, past(50, 0.01), look);
    match kind {
        102 => {
            for i in (0..=12).rev() {
                let far = i as f32 * -5.0;
                let end = [0, 1, 2].map(|k| at[k] + right[k] * far);
                let scene = Scene {
                    beams: vec![(0, end)],
                    ..Default::default()
                };
                all.effects.feed(p, past(i, 0.041), &scene, look, Some(map));
            }
        }
        100 | 101 => {
            all.effects
                .feed(p, past(50, 0.01), &Scene::default(), look, Some(map));
            let flags = if kind == 100 {
                mdl::ROCKET
            } else {
                mdl::GRENADE
            };
            for i in 0..=40 {
                let far = (i - 20) as f32 * 8.0;
                let mut at = [0, 1, 2].map(|k| at[k] + right[k] * far);
                at[2] += far * 0.15;
                all.trail(1, look.trail_of(flags), at, past(40 - i, 0.01));
            }
        }
        _ => p.add_temp_event(TempEvent {
            kind: u8::try_from(kind).ok(),
            count: 4,
            at,
            time: then,
        }),
    }
}
