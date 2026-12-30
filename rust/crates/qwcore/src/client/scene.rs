//! What there is to draw, out of what the server said: the eye, the entities and the lights.

use super::motion::{Motion, Pose};
use super::predict::{Solids, slot, solids};
use crate::proto::consts::MAX_CLIENTS;
use crate::proto::info;
use crate::proto::svc::Parser;
use crate::scan::atoi;
use crate::world::Vec3;
use crate::world::collision::Collision;
use crate::world::texture::Palette;

/// Quake's `DEFAULT_VIEWHEIGHT`: the eyes over the origin of a player.
pub const EYES: f32 = 22.0;
/// The segments of a bolt of lightning: 3840 units.
const MAX_SEGMENTS: usize = 128;
/// How long a segment is.
const SEGMENT: f32 = 30.0;

/// Who is drawn by the state of an entity, for what must be the same thing from one frame to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Who {
    /// New on every frame: lightning, explosions.
    #[default]
    Nobody,
    Entity(usize),
    /// One that never moves, by its place in the list.
    Static(usize),
    Player(usize),
    /// What the player holds, when it is a model of its own.
    Held(usize),
    /// The weapon at the bottom of the view.
    Hand,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entity {
    pub who: Who,
    /// `progs/NAME.mdl`, `maps/NAME.bsp`, or `*N` for a model of the map.
    pub model: Vec<u8>,
    pub frame: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    /// Of the model.
    pub skin: i32,
    /// Shirt and trousers, for a body that wears a player's.
    pub colors: Option<[u8; 2]>,
}

/// A dynamic light: what is within `radius` gets lighter the nearer it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub origin: Vec3,
    pub radius: f32,
    /// About 1 on average, so that it is as bright as Quake's white one.
    pub color: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// Whose eyes we look through.
    pub tracked: Option<usize>,
    pub eye: Vec3,
    pub angles: Vec3,
    pub entities: Vec<Entity>,
    pub lights: Vec<Light>,
}

/// The newest packet with players; 0 = none yet.
pub fn newest_players(p: &Parser) -> i32 {
    p.player_states
        .iter()
        .map(|s| s.sequence)
        .max()
        .unwrap_or(0)
}

pub fn is_spectator(p: &Parser, slot: usize) -> bool {
    info::get(&p.players[slot].userinfo, b"*spectator") == b"1"
}

/// In the newest packet, and with a body.
pub fn is_current(p: &Parser, slot: usize) -> bool {
    let newest = newest_players(p);
    newest != 0 && p.player_states[slot].sequence == newest && !is_spectator(p, slot)
}

fn colors_of(userinfo: &[u8]) -> [u8; 2] {
    [&b"topcolor"[..], b"bottomcolor"].map(|key| match atoi(info::get(userinfo, key)) {
        ..0 => 0,
        c @ 0..14 => c as u8,
        // the newer clients have more, in RGB; the old ones show blue
        _ => 13,
    })
}

/// The palette that a player's skin is drawn with: rows 1 and 6 are what the skins paint shirts and trousers with
/// (`R_TranslatePlayerSkin`).
pub fn dress(palette: &Palette, colors: [u8; 2]) -> Palette {
    let mut out = *palette;
    for (row, color) in [(1, colors[0]), (6, colors[1])] {
        let from = usize::from(color.min(13)) * 16;
        for i in 0..16 {
            // rows 8 to 13 go from light to dark
            let shade = if color < 8 { i } else { 15 - i };
            out[row * 16 + i] = palette[from + shade];
        }
    }
    out
}

fn direction(angles: Vec3) -> Vec3 {
    super::camera::axes(angles)[0]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| a[k] - b[k])
}

/// Forward along `way` from `at`.
fn along(at: Vec3, way: Vec3, far: f32) -> Vec3 {
    [0, 1, 2].map(|k| at[k] + way[k] * far)
}

/// Pitch (up is positive, as models have it) and yaw of a direction.
fn angles_to(d: Vec3) -> Vec3 {
    if d[0] == 0.0 && d[1] == 0.0 {
        return [if d[2] > 0.0 { 90.0 } else { 270.0 }, 0.0, 0.0];
    }
    let pitch = d[2].atan2(d[0].hypot(d[1])).to_degrees();
    [pitch, d[1].atan2(d[0]).to_degrees(), 0.0]
}

/// `CL_LinkPacketEntities`: a glow for quad (blue), pentagram (red) and the like.
fn glow(effects: i32, origin: Vec3) -> Option<Light> {
    let (radius, color) = match effects {
        e if e & 4 != 0 => (400.0, [1.0; 3]),
        e if e & 192 == 192 => (200.0, [1.25, 0.55, 1.5]),
        e if e & 64 != 0 => (200.0, [0.5, 0.75, 1.7]),
        e if e & 128 != 0 => (200.0, [1.6, 0.5, 0.4]),
        e if e & 8 != 0 => (200.0, [1.0; 3]),
        _ => return None,
    };
    Some(Light {
        origin,
        radius,
        color,
    })
}

/// Bodies and weapons as models of their own need the body with empty hands; without it, bodies carry what is painted on them.
pub fn held_models(names: &[Vec<u8>], is_here: impl Fn(&[u8]) -> bool) -> Vec<Vec<u8>> {
    if !names
        .first()
        .is_some_and(|body| body == b"-" || is_here(body))
    {
        return Vec::new();
    }
    let known = |name: &Vec<u8>| {
        if name == b"-" || is_here(name) {
            name.clone()
        } else {
            Vec::new()
        }
    };
    names.iter().map(known).collect()
}

/// The stat with the model at the bottom of the view.
const SEEN_WEAPON: usize = 2;

struct Builder<'a> {
    p: &'a Parser,
    m: &'a Motion,
    vwep: &'a [Vec<u8>],
    out: Scene,
}

impl Builder<'_> {
    fn model(&self, index: i32) -> &[u8] {
        let name = usize::try_from(index)
            .ok()
            .and_then(|i| self.p.models.get(i));
        name.map_or(&[], Vec::as_slice)
    }

    fn pose(&self, slot: usize) -> Pose {
        self.m.player(slot, &self.p.player_states[slot])
    }

    fn add(&mut self, e: Entity) {
        if !e.model.is_empty() {
            self.out.entities.push(e);
        }
    }

    /// The colours, when it is a body that a player left behind (or a bot of KTX).
    fn body(&self, modelindex: i32, colormap: i32) -> Option<[u8; 2]> {
        let slot = usize::try_from(colormap).ok()?.checked_sub(1)?;
        let own = self.p.player_model != 0 && modelindex == self.p.player_model;
        let player = self.p.players.get(slot).filter(|_| own)?;
        Some(colors_of(&player.userinfo))
    }

    fn packet(&mut self) {
        let p = self.p;
        // number, model, frame, skin, colormap, effects, origin, angles
        let mut all = Vec::new();
        if p.valid_sequence != 0 {
            for e in &p.frames[slot(p.valid_sequence)].entities {
                all.push((*e, e.effects));
            }
        }
        for e in &p.rd_entities {
            if p.rd_valid && e.number > MAX_CLIENTS {
                let same = crate::proto::svc::EntityState {
                    number: e.number,
                    modelindex: e.modelindex,
                    frame: e.frame,
                    colormap: e.colormap,
                    skinnum: e.skinnum,
                    origin: e.origin,
                    angles: e.angles,
                    ..Default::default()
                };
                all.push((same, e.effects as i32));
            }
        }
        for (e, effects) in all {
            let at = self.m.entity(e.number, e.origin, e.angles);
            self.out.lights.extend(glow(effects, at.origin));
            let entity = Entity {
                who: Who::Entity(e.number),
                model: self.model(e.modelindex).to_vec(),
                frame: e.frame,
                origin: at.origin,
                angles: at.angles,
                skin: e.skinnum,
                colors: self.body(e.modelindex, e.colormap),
            };
            self.add(entity);
        }
        for (i, e) in p.statics.iter().enumerate() {
            self.out.lights.extend(glow(e.effects, e.origin));
            let entity = Entity {
                who: Who::Static(i),
                model: self.model(e.modelindex).to_vec(),
                frame: e.frame,
                origin: e.origin,
                angles: e.angles,
                skin: e.skinnum,
                colors: None,
            };
            self.add(entity);
        }
    }

    /// The number of the weapon in the hands. An MVD does not say it, only what the player sees.
    fn held(&self, slot: usize) -> usize {
        const SEEN: [&[u8]; 8] = [
            b"progs/v_axe.mdl",
            b"progs/v_shot.mdl",
            b"progs/v_shot2.mdl",
            b"progs/v_nail.mdl",
            b"progs/v_nail2.mdl",
            b"progs/v_rock.mdl",
            b"progs/v_rock2.mdl",
            b"progs/v_light.mdl",
        ];
        let said = usize::from(self.p.player_states[slot].weapon);
        if !self.p.mvd {
            return said;
        }
        let model = self.model(self.p.player_stats[slot][SEEN_WEAPON]);
        SEEN.iter()
            .position(|v| *v == model)
            .map_or(said, |i| i + 1)
    }

    fn players(&mut self) {
        let p = self.p;
        let now = self.m.now();
        let empty_hands = self.vwep.first().map_or(&b""[..], Vec::as_slice);
        for (j, s) in p.player_states.iter().enumerate() {
            if !is_current(p, j) {
                continue;
            }
            let at = self.pose(j);
            self.out.lights.extend(glow(s.effects, at.origin));
            if (0.0..0.1).contains(&(now - p.muzzle_flash[j])) && p.muzzle_flash[j] >= 0.0 {
                let from = along(at.origin, direction(at.angles), 18.0);
                self.out.lights.push(Light {
                    origin: [from[0], from[1], from[2] + 16.0],
                    radius: 200.0,
                    color: [1.25, 0.98, 0.65],
                });
            }
            if self.out.tracked == Some(j) {
                continue;
            }
            let own = p.player_model != 0 && s.modelindex == p.player_model;
            let mut body = Entity {
                who: Who::Player(j),
                model: self.model(s.modelindex).to_vec(),
                frame: s.frame,
                origin: at.origin,
                // the body leans a third of the way that the player looks
                angles: [-at.angles[0] / 3.0, at.angles[1], 0.0],
                skin: s.skinnum,
                colors: own.then(|| colors_of(&p.players[j].userinfo)),
            };
            let number = self.held(j);
            let held = self.vwep.get(number).filter(|_| number > 0);
            if let Some(held) = held.filter(|h| own && !h.is_empty() && !empty_hands.is_empty()) {
                if held != b"-" {
                    let weapon = Entity {
                        who: Who::Held(j),
                        model: held.clone(),
                        colors: None,
                        skin: 0,
                        ..body.clone()
                    };
                    self.add(weapon);
                }
                body.model = if empty_hands == b"-" {
                    Vec::new()
                } else {
                    empty_hands.to_vec()
                };
            }
            self.add(body);
        }
    }

    fn explosions(&mut self) {
        let now = self.m.now();
        for x in self.p.explosions.iter().filter(|x| x.start >= 0.0) {
            let age = now - x.start;
            if !(0.0..1.0).contains(&age) {
                continue;
            }
            if age < 0.5 {
                self.out.lights.push(Light {
                    origin: x.at,
                    radius: 350.0 - 300.0 * age as f32,
                    color: [1.35, 0.88, 0.48],
                });
            }
            self.add(Entity {
                model: b"progs/s_explod.spr".to_vec(),
                frame: (age * 10.0) as i32,
                origin: x.at,
                ..Default::default()
            });
        }
    }

    fn beams(&mut self, map: Option<&Collision>) {
        let now = self.m.now();
        let mut blocks: Option<Solids> = None;
        for (i, b) in self.p.beams.iter().enumerate() {
            if b.end_time < now || !(1..=3).contains(&b.kind) {
                continue;
            }
            let (mut start, mut end) = (b.start, b.end);
            let shooter = usize::try_from(b.entity - 1).ok();
            let shooter = shooter.filter(|&s| s < MAX_CLIENTS && is_current(self.p, s));
            if let Some(shooter) = shooter {
                // The server only says ten times a second where it goes: it follows the aim on every frame, up to the map
                let at = self.pose(shooter);
                start = along(at.origin, [0.0, 0.0, 1.0], 16.0);
                if let Some(map) = map {
                    let blocks = blocks.get_or_insert_with(|| solids(self.p));
                    let to = along(start, direction(at.angles), 600.0);
                    end = map.trace_line(&blocks.ents, start, to).endpos;
                }
                if self.out.tracked == Some(shooter) {
                    start = along(self.out.eye, [0.0, 0.0, 1.0], -EYES);
                }
            }
            self.out.lights.push(Light {
                origin: end,
                radius: 180.0,
                color: [0.6, 0.85, 1.6],
            });
            let way = sub(end, start);
            let long = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
            let mut angles = angles_to(way);
            let count = (long / SEGMENT).ceil() as usize;
            for n in 0..count.min(MAX_SEGMENTS) {
                // each turned another way, and another one on every frame
                let turn = i * 59 + n * 137 + (now * 7919.0) as usize;
                angles[2] = (turn % 360) as f32;
                self.add(Entity {
                    model: [
                        &b"progs/bolt.mdl"[..],
                        b"progs/bolt2.mdl",
                        b"progs/bolt3.mdl",
                    ][usize::from(b.kind) - 1]
                        .to_vec(),
                    origin: along(start, way.map(|v| v / long), n as f32 * SEGMENT),
                    angles,
                    ..Default::default()
                });
            }
        }
    }
}

/// `track`: whose eyes to look through, if that player is in sight; the lightning of players stops at `map`. `vwep`:
/// [`Parser::vwep`] with only the files that are here, from [`held_models`].
pub fn build(
    p: &Parser,
    m: &Motion,
    track: Option<usize>,
    map: Option<&Collision>,
    vwep: &[Vec<u8>],
) -> Scene {
    let mut b = Builder {
        p,
        m,
        vwep,
        out: Scene::default(),
    };
    if let Some(slot) = track.filter(|&t| is_current(p, t)) {
        let at = b.pose(slot);
        b.out.tracked = Some(slot);
        b.out.eye = along(at.origin, [0.0, 0.0, 1.0], EYES);
        b.out.angles = at.angles;
    }
    b.packet();
    b.players();
    b.explosions();
    b.beams(map);
    b.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::svc::{Beam, EntityState};

    fn game() -> Parser {
        let mut p = Parser::new();
        p.models = [
            &b""[..],
            b"maps/a.bsp",
            b"progs/player.mdl",
            b"progs/armor.mdl",
            b"*1",
        ]
        .map(<[u8]>::to_vec)
        .to_vec();
        p.player_model = 2;
        p.now = 1.0;
        for (j, info) in [
            &b"\\name\\a\\topcolor\\4\\bottomcolor\\30"[..],
            b"\\name\\b",
            b"\\*spectator\\1",
        ]
        .into_iter()
        .enumerate()
        {
            p.players[j].userinfo = info.to_vec();
            p.player_states[j].sequence = 7;
            p.player_states[j].modelindex = 2;
            p.player_states[j].origin = [j as f32 * 100.0, 0.0, 0.0];
        }
        p
    }

    fn scene(p: &Parser, track: Option<usize>) -> Scene {
        let mut m = Motion::default();
        m.frame(p, p.now, false, None);
        build(p, &m, track, None, &p.vwep)
    }

    #[test]
    fn everyone_but_the_one_we_look_through_has_a_body() {
        let p = game();
        let s = scene(&p, Some(1));
        assert_eq!((s.tracked, s.eye), (Some(1), [100.0, 0.0, 22.0]));
        assert_eq!(s.entities.len(), 1);
        assert_eq!(s.entities[0].who, Who::Player(0));
        assert_eq!(s.entities[0].colors, Some([4, 13]));
        assert_eq!(scene(&p, Some(2)).tracked, None);
        assert_eq!(scene(&p, None).entities.len(), 2);
    }

    #[test]
    fn a_weapon_in_the_hands_is_a_model_of_its_own() {
        let mut p = game();
        p.vwep = vec![b"progs/vwplayer.mdl".to_vec(), b"progs/w_axe.mdl".to_vec()];
        p.player_states[0].weapon = 1;
        let s = scene(&p, Some(1));
        let models: Vec<_> = s.entities.iter().map(|e| &e.model[..]).collect();
        assert_eq!(models, [&b"progs/w_axe.mdl"[..], b"progs/vwplayer.mdl"]);
        assert_eq!(
            (s.entities[0].colors, s.entities[1].colors),
            (None, Some([4, 13]))
        );
    }

    #[test]
    fn an_mvd_tells_the_weapon_by_what_the_player_sees() {
        let mut p = game();
        p.mvd = true;
        p.vwep = [&b"progs/vwplayer.mdl"[..], b"", b"", b"progs/w_shot2.mdl"]
            .map(<[u8]>::to_vec)
            .to_vec();
        p.models.push(b"progs/v_shot2.mdl".to_vec());
        p.player_stats[0][SEEN_WEAPON] = p.models.len() as i32 - 1;
        let s = scene(&p, Some(1));
        assert_eq!(s.entities[0].model, b"progs/w_shot2.mdl");
    }

    #[test]
    fn a_body_left_behind_keeps_its_colours_and_quad_glows() {
        let mut p = game();
        p.valid_sequence = 7;
        p.frames[7].entities = vec![EntityState {
            number: 60,
            modelindex: 2,
            colormap: 1,
            effects: 64,
            ..Default::default()
        }];
        let s = scene(&p, None);
        assert_eq!(s.entities[0].colors, Some([4, 13]));
        assert_eq!(s.lights.len(), 1);
    }

    #[test]
    fn lightning_is_a_row_of_segments() {
        let mut p = game();
        p.beams[0] = Beam {
            entity: 200,
            kind: 2,
            start: [0.0; 3],
            end: [0.0, 100.0, 0.0],
            end_time: 1.2,
        };
        let s = scene(&p, None);
        let bolts: Vec<_> = s
            .entities
            .iter()
            .filter(|e| e.model == b"progs/bolt2.mdl")
            .collect();
        assert_eq!(bolts.len(), 4);
        assert_eq!(bolts[3].origin[1], 90.0);
        assert_eq!(bolts[0].angles[..2], [0.0, 90.0]);
    }

    #[test]
    fn shirts_and_trousers_change_colour() {
        let palette = std::array::from_fn(|i| [i as u8; 3]);
        let p = dress(&palette, [4, 13]);
        assert_eq!(
            (p[16], p[31], p[96], p[111]),
            ([64; 3], [79; 3], [223; 3], [208; 3])
        );
        assert_eq!(p[32], palette[32]);
    }

    #[test]
    fn without_the_empty_hands_nothing_is_held() {
        let names = [&b"progs/vwplayer.mdl"[..], b"-", b"progs/w_axe.mdl"].map(<[u8]>::to_vec);
        assert!(held_models(&names, |n| n != b"progs/vwplayer.mdl").is_empty());
        let some = held_models(&names, |n| n != b"progs/w_axe.mdl");
        assert_eq!(some, [names[0].clone(), names[1].clone(), Vec::new()]);
        assert!(held_models(&[], |_| true).is_empty());
    }
}
