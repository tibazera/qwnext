//! What there is to draw, out of what the server said: the eye, the entities and the lights.

use super::look::{LAST_COLOR, Look, Rgb, flag_color, safe_skin, skin_of_player};
use super::motion::{Motion, Pose};
use super::predict::{Solids, slot, solids};
use crate::proto::consts::MAX_CLIENTS;
use crate::proto::info;
use crate::proto::svc::Parser;
use crate::scan::atoi;
use crate::world::collision::Collision;
use crate::world::{Vec3, made};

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
    /// Of `skins/`, for a body. Empty: that of the model.
    pub skin_name: String,
    /// One colour over the skin, and how: see [`Look::tint_mode`].
    pub tint: Option<(Rgb, u8)>,
    /// Light by itself, whatever the place.
    pub shines: bool,
    /// Around it.
    pub line: Option<Line>,
    /// Shows in this colour behind walls.
    pub xray: Option<Rgb>,
}

/// A line around a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub color: Rgb,
    /// The bright one of who has quad or pentagram, whatever the width of the others.
    pub shell: bool,
}

impl Entity {
    pub fn is_body(&self) -> bool {
        self.model == b"progs/player.mdl" || self.model == b"progs/vwplayer.mdl"
    }

    /// Of a body: dies, or lies there.
    pub fn is_falling(&self) -> bool {
        (41..=102).contains(&self.frame)
    }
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
    /// Each bolt of lightning, by its place among those of the server, and where it ends.
    pub beams: Vec<(usize, Vec3)>,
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
        c if c <= i32::from(LAST_COLOR) => c as u8,
        _ => 13,
    })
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
    look: &'a Look,
    out: Scene,
    /// The players whose bodies are among the entities, and what the server says of them.
    bodies: Vec<(usize, usize, i32)>,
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

    /// `player`: whose body it is, with its effects.
    fn add_body(&mut self, player: Option<(usize, i32)>, e: Entity) {
        if let Some((slot, effects)) = player.filter(|_| !e.model.is_empty()) {
            self.bodies.push((self.out.entities.len(), slot, effects));
        }
        self.add(e);
    }

    fn add(&mut self, e: Entity) {
        if !e.model.is_empty() {
            self.out.entities.push(e);
        }
    }

    /// Whose, when it is a body that a player left behind (or a bot of KTX).
    fn body(&self, modelindex: i32, colormap: i32) -> Option<usize> {
        let slot = usize::try_from(colormap).ok()?.checked_sub(1)?;
        let own = self.p.player_model != 0 && modelindex == self.p.player_model;
        (own && slot < self.p.players.len()).then_some(slot)
    }

    fn colors(&self, slot: usize) -> [u8; 2] {
        colors_of(&self.p.players[slot].userinfo)
    }

    fn skin_name(&self, slot: usize) -> String {
        safe_skin(info::get(&self.p.players[slot].userinfo, b"skin"))
    }

    /// The looks of each side, and what one would rather not see.
    fn dress_up(&mut self) {
        let (p, look) = (self.p, self.look);
        let me = self.out.tracked.or((!p.spectator).then_some(p.playernum));
        let team_of = |slot: usize| info::get(&p.players[slot].userinfo, b"team");
        let team = me.filter(|&m| m < p.players.len());
        let team = team.map_or(&b""[..], team_of);
        let edges = &look.finish.outline;
        let mut shells = [None; MAX_CLIENTS];
        for (at, slot, effects) in self.bodies.drain(..) {
            let mate = Some(slot) == me || (!team.is_empty() && team_of(slot) == team);
            let side = if mate { &look.team } else { &look.enemy };
            let numbered = mate && !team.is_empty();
            let own = skin_of_player(p, slot, side.by_player, numbered, team);
            look.wear(&mut self.out.entities[at], mate, own, effects);
            shells[slot] = match effects & (64 | 128) {
                64 => Some([0x30, 0x70, 0xff]),
                128 => Some([0xff, 0x28, 0x18]),
                192 => Some([0xd0, 0x40, 0xff]),
                _ => None,
            }
            .filter(|_| look.powerup_shells)
            .map(|color| Line { color, shell: true })
            .or(shells[slot]);
            if edges.models && shells[slot].is_none() {
                let side = if mate {
                    edges.team_color
                } else {
                    edges.enemy_color
                };
                let shirt = self.out.entities[at].colors.filter(|_| edges.shirts);
                let color = shirt.map(|c| flag_color(c[0])).or(side);
                let color = color.unwrap_or(edges.model_color);
                shells[slot] = Some(Line {
                    color,
                    shell: false,
                });
            }
            self.out.entities[at].line = shells[slot];
        }
        // never for who plays, nor in a live server
        let xray = look.finish.xray && p.mvd && p.spectator;
        for e in &mut self.out.entities {
            if let Who::Held(slot) = e.who {
                e.line = shells[slot];
            }
            let has = |start: &[u8]| e.model.starts_with(start);
            if e.model == b"progs/eyes.mdl" {
                e.line = None;
            } else if edges.models
                && e.line.is_none()
                && !(has(b"progs/flame") || has(b"progs/bolt") || e.model.ends_with(b".spr"))
            {
                let color = edges.model_color;
                e.line = Some(Line {
                    color,
                    shell: false,
                });
            }
            if xray && e.is_body() && matches!(e.who, Who::Player(_)) && !e.is_falling() {
                e.xray = Some(e.colors.map_or([255; 3], |c| flag_color(c[0])));
            }
            if let Some((color, bright)) = look.plain(&e.model) {
                e.tint = Some((color, 0));
                e.shines = bright;
            }
        }
        self.out.entities.retain(|e| !look.hides(e));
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
            let whose = self.body(e.modelindex, e.colormap);
            let entity = Entity {
                who: Who::Entity(e.number),
                model: self.model(e.modelindex).to_vec(),
                frame: e.frame,
                origin: at.origin,
                angles: at.angles,
                skin: e.skinnum,
                colors: whose.map(|slot| self.colors(slot)),
                skin_name: whose.map(|slot| self.skin_name(slot)).unwrap_or_default(),
                ..Default::default()
            };
            self.add_body(whose.map(|slot| (slot, 0)), entity);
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
                ..Default::default()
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
            let other = self.out.tracked != Some(j);
            let glows = match self.look.powerup_glow {
                1 => true,
                2 => other,
                _ => false,
            };
            let flashes = match self.look.muzzle_flash {
                0 => false,
                2 => other,
                _ => true,
            };
            if let Some(mut light) = glow(s.effects, at.origin).filter(|_| glows) {
                light.color = light.color.map(|c| c * self.look.glow_scale);
                self.out.lights.push(light);
            }
            if flashes
                && (0.0..0.1).contains(&(now - p.muzzle_flash[j]))
                && p.muzzle_flash[j] >= 0.0
            {
                let from = along(at.origin, direction(at.angles), 18.0);
                self.out.lights.push(Light {
                    origin: [from[0], from[1], from[2] + 16.0],
                    radius: 200.0,
                    color: [1.25, 0.98, 0.65].map(|c| c * self.look.muzzle_scale),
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
                colors: own.then(|| self.colors(j)),
                skin_name: if own {
                    self.skin_name(j)
                } else {
                    String::new()
                },
                ..Default::default()
            };
            let number = self.held(j);
            let shown = number > 0 && self.look.held_weapons;
            let held = self.vwep.get(number).filter(|_| shown);
            if let Some(held) = held.filter(|h| own && !h.is_empty() && !empty_hands.is_empty()) {
                if held != b"-" {
                    let weapon = Entity {
                        who: Who::Held(j),
                        model: held.clone(),
                        frame: body.frame,
                        origin: body.origin,
                        angles: body.angles,
                        ..Default::default()
                    };
                    self.add(weapon);
                }
                body.model = if empty_hands == b"-" {
                    Vec::new()
                } else {
                    empty_hands.to_vec()
                };
            }
            self.add_body(own.then_some((j, s.effects)), body);
        }
    }

    fn explosions(&mut self) {
        let now = self.m.now();
        for x in self.p.explosions.iter().filter(|x| x.start >= 0.0) {
            let age = now - x.start;
            if !(0.0..1.0).contains(&age) {
                continue;
            }
            if age < 0.5 && self.look.explosion_light > 0.0 {
                self.out.lights.push(Light {
                    origin: x.at,
                    radius: 150.0 + 200.0 * self.look.explosion_light - 300.0 * age as f32,
                    color: if self.look.explosion_type == 8 {
                        [0.48, 1.35, 0.48]
                    } else {
                        [1.35, 0.88, 0.48]
                    },
                });
            }
            if !self.look.has_fire() {
                continue;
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
        let mut drawn = 0;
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
            self.out.beams.push((i, end));
            if self.look.color_lights {
                let color = [0.6, 0.85, 1.6].map(|c| c * self.look.shaft_glow);
                self.out.lights.push(Light {
                    origin: end,
                    radius: 180.0,
                    color,
                });
            }
            let way = sub(end, start);
            let long = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
            let mut angles = angles_to(way);
            let count = (long / SEGMENT).ceil() as usize;
            for n in 0..count.min(MAX_SEGMENTS) {
                // each turned another way, and another one on every frame
                let turn = i * 59 + n * 137 + (now * 7919.0) as usize;
                angles[2] = (turn % 360) as f32;
                let mut model = [
                    &b"progs/bolt.mdl"[..],
                    b"progs/bolt2.mdl",
                    b"progs/bolt3.mdl",
                ][usize::from(b.kind) - 1];
                if self.look.finish.own_bolt {
                    // 40 shapes a second, whatever the frame rate
                    let shape = (now * 40.0 % 3600.0) as usize;
                    angles[2] = ((shape * 211 + drawn * 137) % 360) as f32;
                    model = made::BOLT;
                }
                drawn += 1;
                self.add(Entity {
                    model: model.to_vec(),
                    origin: along(start, way.map(|v| v / long), n as f32 * SEGMENT),
                    angles,
                    ..Default::default()
                });
            }
        }
    }
}

/// `track`: whose eyes to look through, if that player is in sight; the lightning of players stops at `map`. `vwep`:
/// [`Parser::vwep`] with only the files that are here, from [`held_models`]. `look`: what the player wants and may have.
pub fn build(
    p: &Parser,
    m: &Motion,
    track: Option<usize>,
    map: Option<&Collision>,
    vwep: &[Vec<u8>],
    look: &Look,
) -> Scene {
    let mut b = Builder {
        p,
        m,
        vwep,
        look,
        out: Scene::default(),
        bodies: Vec::new(),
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
    b.dress_up();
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

    fn seen(p: &Parser, track: Option<usize>, look: &Look) -> Scene {
        let mut m = Motion::default();
        m.frame(p, p.now, false, None);
        build(p, &m, track, None, &p.vwep, look)
    }

    fn scene(p: &Parser, track: Option<usize>) -> Scene {
        seen(p, track, &Look::default())
    }

    #[test]
    fn everyone_but_the_one_we_look_through_has_a_body() {
        let p = game();
        let s = scene(&p, Some(1));
        assert_eq!((s.tracked, s.eye), (Some(1), [100.0, 0.0, 22.0]));
        assert_eq!(s.entities.len(), 1);
        assert_eq!(s.entities[0].who, Who::Player(0));
        assert_eq!(s.entities[0].colors, Some([4, 30]));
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
            (None, Some([4, 30]))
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
        assert_eq!(s.entities[0].colors, Some([4, 30]));
        assert_eq!(s.lights.len(), 1);
    }

    #[test]
    fn each_side_wears_what_the_player_wants() {
        let mut p = game();
        p.spectator = true;
        p.players[0].userinfo = b"\\name\\a\\team\\red\\skin\\own".to_vec();
        p.players[1].userinfo = b"\\name\\b\\team\\red".to_vec();
        p.players[2].userinfo = b"\\name\\c\\team\\blue\\skin\\own".to_vec();
        p.player_states[2].effects = 64;
        let mut look = Look::default();
        for (name, value) in [
            ("teamcolor", "16"),
            ("enemycolor", "4 3"),
            ("enemyskin", "bad"),
            ("enemyquadskin", "quad"),
            ("teamforceskins", "3"),
            ("gl_powerupshells", "1"),
        ] {
            assert!(look.set(name, value));
        }
        let s = seen(&p, Some(1), &look);
        let [a, c] = [&s.entities[0], &s.entities[1]];
        assert_eq!((a.colors, &a.skin_name[..]), (Some([16; 2]), "t1"));
        assert_eq!((c.colors, &c.skin_name[..]), (Some([4, 3]), "quad"));
        let color = [0x30, 0x70, 0xff];
        let shell = Some(Line { color, shell: true });
        assert_eq!((a.line, c.line), (None, shell));
        // nobody's team: a free camera has only enemies
        assert_eq!(seen(&p, None, &look).entities[0].skin_name, "bad");
        p.player_states[2].frame = 50;
        look.set("cl_deadbodyfilter", "1");
        assert_eq!(seen(&p, Some(1), &look).entities.len(), 2);
        look.set("cl_deadbodyfilter", "2");
        assert_eq!(seen(&p, Some(1), &look).entities.len(), 1);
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
    fn without_the_empty_hands_nothing_is_held() {
        let names = [&b"progs/vwplayer.mdl"[..], b"-", b"progs/w_axe.mdl"].map(<[u8]>::to_vec);
        assert!(held_models(&names, |n| n != b"progs/vwplayer.mdl").is_empty());
        let some = held_models(&names, |n| n != b"progs/w_axe.mdl");
        assert_eq!(some, [names[0].clone(), names[1].clone(), Vec::new()]);
        assert!(held_models(&[], |_| true).is_empty());
    }
}
