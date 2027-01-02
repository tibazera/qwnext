//! The part of the frame that the server's module makes, or our own prediction of its weapons: what flies, the weapon in the
//! hand and the sounds of our own shots, at once.

use std::collections::BTreeSet;
use std::sync::Arc;

use qwcore::client::camera::axes;
use qwcore::client::config::Config;
use qwcore::client::gameside::Shown;
use qwcore::client::live::Session;
use qwcore::client::live::game::Eyes;
use qwcore::client::look::Look;
use qwcore::client::motion::{Ahead, Motion, OwnSettings, OwnView, Pose};
use qwcore::client::particles::Particles;
use qwcore::client::scene::{Entity, Scene, Who, is_current};
use qwcore::fs::Vfs;
use qwcore::proto::svc::Sound as Heard;
use qwsound::Sound;

/// Seconds between two looks at the settings.
const LOOK_AGAIN: f64 = 0.25;

#[derive(Default)]
pub struct Predicted {
    settings: Arc<Config>,
    settings_at: f64,
    /// Sounds that a module named and that are not here.
    missing: BTreeSet<Vec<u8>>,
}

impl Predicted {
    /// What the player wants of the prediction, before anything of the frame moves.
    pub fn settle(&mut self, c: &Config, motion: &mut Motion, own: &mut OwnView) {
        motion.ahead = Ahead::of(c);
        own.settings = OwnSettings::of(c);
    }

    /// Before the scene is built: with it, the player may be somewhere else.
    pub fn show(
        &mut self,
        session: &mut Session,
        config: &Config,
        motion: &mut Motion,
        own: &mut OwnView,
        mut eyes: Eyes,
    ) -> Shown {
        let now = motion.now();
        if !session.has_game() {
            motion.lifts.clear();
            return Shown::default();
        }
        if !(0.0..LOOK_AGAIN).contains(&(now - self.settings_at)) {
            self.settings_at = now;
            if *self.settings != *config {
                self.settings = Arc::new(config.clone());
                session.use_settings(&self.settings);
            }
        }
        let p = session.parser();
        let playing = !p.spectator;
        if playing {
            eyes.origin[2] -= own.crouch(); // the module climbs the stairs by itself
        } else if let Some(slot) = eyes.track.filter(|&s| is_current(p, s)) {
            let s = &p.player_states[slot];
            let at = motion.player(slot, s);
            (eyes.origin, eyes.angles, eyes.velocity) = (at.origin, at.angles, s.velocity);
        }
        if p.intermission {
            return Shown::default();
        }
        let shown = session.show_game(motion, eyes).unwrap_or_default();
        motion.lifts = if playing { session.lifts() } else { Vec::new() };
        let p = session.parser();
        if playing && shown.drawn && shown.moved && p.stats[0] > 0 {
            own.velocity = shown.velocity;
            let at = Pose {
                origin: shown.origin,
                angles: eyes.angles,
            };
            motion.place(p.playernum, at);
        }
        shown
    }

    /// The sounds of the server that were played already are not to be played again: gives their numbers. Then come the new
    /// ones of ours.
    pub fn sounds(&mut self, session: &mut Session, from: u64, sound: &mut Sound, files: &Vfs) {
        let p = session.parser();
        let count = p.sound_event_count;
        let kept = p.sound_events.len();
        let new = usize::try_from(count.saturating_sub(from)).map_or(kept, |n| n.min(kept));
        let events: Vec<_> = p.sound_events.range(kept - new..).copied().collect();
        for (number, event) in (count - new as u64..).zip(events) {
            let Heard::Listed(at) = event.sound else {
                continue;
            };
            let name = session.parser().sounds.get(at).cloned();
            if name.is_some_and(|name| session.heard(&event, &name)) {
                sound.leave_out(number);
            }
        }
        for noise in session.take_noises() {
            if !noise.name.is_empty() && self.missing.contains(&noise.name) {
                continue;
            }
            if !sound.make(&noise, files) {
                eprintln!("without {}", String::from_utf8_lossy(&noise.name));
                self.missing.insert(noise.name);
            }
        }
    }
}

/// The entities, lights and trails of a module, as the player wants to see them.
pub fn add(shown: &Shown, scene: &mut Scene, look: &Look, particles: &mut Particles, now: f64) {
    if !shown.drawn {
        return;
    }
    if !shown.engine_entities {
        scene.entities.clear();
    }
    for e in shown.entities.iter().filter(|e| !look.hides(e)) {
        let mut e = e.clone();
        if let Some((color, bright)) = look.plain(&e.model) {
            e.tint = Some((color, 0));
            e.shines = bright;
        }
        scene.entities.push(e);
    }
    scene.lights.extend(&shown.lights);
    if look.particles != 0 {
        for t in &shown.trails {
            for at in [t.from, t.to] {
                particles.trail(t.key, look.trail_of(t.flags), at, now);
            }
        }
    }
}

/// The weapons that a module puts before the eye.
pub fn hands(shown: &Shown, scene: &mut Scene, eye: [f32; 3], angles: [f32; 3]) {
    let [forward, right, up] = axes(angles);
    for gun in &shown.weapons {
        let [ahead, left, high] = gun.origin;
        let place = |k| eye[k] + forward[k] * ahead - right[k] * left + up[k] * high;
        let [pitch, yaw, roll] = gun.angles;
        scene.entities.push(Entity {
            who: Who::Hand,
            origin: [0, 1, 2].map(place),
            angles: [pitch - angles[0], yaw + angles[1], roll + angles[2]],
            ..gun.clone()
        });
    }
}
