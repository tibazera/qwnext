//! How the player wants the world to look: the graphics options by the names that the C++ client gives them.

use super::effects::{BLUE, GREEN, LAVA, SMOKY, THIN, WAVE};
use super::finish::{Finish, Make};
use super::scene::{Entity, Light, Who};
use crate::proto::info;
use crate::proto::svc::Parser;
use crate::scan::atoi;
use crate::world::texture::Palette;
use crate::world::{Vec3, mdl};

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// What the players of one side wear, whatever they chose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    /// `teamcolor`, `enemycolor`: shirt and trousers.
    pub colors: Option<[u8; 2]>,
    /// `teamskin`, `enemyskin`. Empty: their own.
    pub skin: String,
    /// `teamquadskin`, `teampentskin`, `teambothskin` and those of the enemy.
    pub power_skins: [String; 3],
    /// `teamforceskins`, `enemyforceskins`: a skin by 1 the name, 2 the user id or 3 the place in the team (`t1`, `e1`).
    pub by_player: u8,
    /// `r_teamskincolor`, `r_enemyskincolor`: one colour over the skin.
    pub tint: Option<Rgb>,
}

/// `gl_custom_*_color` and `_fullbright`: something that flies, in one colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plain {
    pub color: Option<Rgb>,
    pub bright: bool,
}

/// Of the textures of the map that have a colour of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dyed {
    Water,
    Slime,
    Lava,
    Teleporter,
    Sky,
}

impl Dyed {
    /// By the name of the texture.
    pub fn of(name: &[u8]) -> Option<Dyed> {
        let low = name.to_ascii_lowercase();
        let has = |part: &[u8]| low.windows(part.len()).any(|w| w == part);
        if low.starts_with(b"sky") {
            Some(Dyed::Sky)
        } else if !low.starts_with(b"*") {
            None
        } else if has(b"lava") {
            Some(Dyed::Lava)
        } else if has(b"slime") {
            Some(Dyed::Slime)
        } else if has(b"tele") {
            Some(Dyed::Teleporter)
        } else {
            Some(Dyed::Water)
        }
    }
}

/// The options. [`Look::default`] is Quake as it was; [`Look::set`] takes them by name.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// `r_fastsky`: the sky in one colour.
    pub fast_sky: bool,
    /// `r_fastturb`: liquids in one colour, still.
    pub fast_turb: bool,
    /// `r_watercolor`, `r_slimecolor`, `r_lavacolor`, `r_telecolor` and `r_skycolor`, in the order of [`Dyed`].
    pub dyes: [Option<Rgb>; 5],
    /// `r_wateralpha`: below 1 one sees through water.
    pub water_alpha: f32,
    /// Water moves as if one saw through it, though this server does not let a player do so. Only [`Look::allowed`] says it.
    pub thick_water: bool,
    /// `r_drawflat`: 1 floors and walls, 2 floors, 3 walls. Any other number is off.
    pub draw_flat: u8,
    /// `r_drawflat_mode`: 0 plain, 1 the texture in the colour, 2 only how bright it is.
    pub flat_mode: u8,
    /// `r_floorcolor`, `r_wallcolor`. `None`: the mean of each texture.
    pub floor_color: Option<Rgb>,
    pub wall_color: Option<Rgb>,
    /// `r_fullbright`: the map without its light.
    pub fullbright: bool,
    /// `r_dynamic`: rockets, explosions and powerups give light.
    pub dynamic: bool,
    /// `r_colorlights`: that light has colours.
    pub color_lights: bool,
    /// `gl_loadlitfiles`: and so has the light of the map. From the next map on.
    pub lit_files: bool,
    /// `r_dynamic_scale`, `r_shaftglow`: how strong the lights are, and the one where lightning ends.
    pub dynamic_scale: f32,
    pub shaft_glow: f32,
    /// `r_drawviewmodel`: 0 hides the weapon in the hand; below 1 it is see-through.
    pub hand_alpha: f32,
    /// `r_viewmodelsize`: from 0, half as long, to 1.
    pub hand_size: f32,
    /// `r_viewmodeloffset`: right, down and forward.
    pub hand_offset: [f32; 3],
    /// `gl_simpleitems`, `gl_simpleitems_size`: a picture in place of each item, when there is one.
    pub simple_items: bool,
    pub simple_size: f32,
    /// `gl_simpleitems_ours`: 2 the small models in place of the signs, where the pictures are those of QWNext.
    pub simple_ours: u8,
    /// `r_particles`: 0 none, 1 Quake's squares, 2 the effects of [`super::effects`].
    pub particles: u8,
    /// `v_contrast` and `gamma`: below 1 the picture is lighter.
    pub contrast: f32,
    pub gamma: f32,
    /// `r_rockettrail`, `r_grenadetrail`: see `trail_of` of the particles.
    pub rocket_trail: u8,
    pub grenade_trail: u8,
    /// `r_rocketlight`, `r_explosionlight`: 0 none, 1 Quake's.
    pub rocket_light: f32,
    pub explosion_light: f32,
    /// `r_explosiontype`: 0 Quake's, 1 only the fire, 2 a teleport, 3 small, 4 blood, 5 shots, 6 a blob, 8 with a green
    /// light, 9 only sparks, 10 nothing.
    pub explosion_type: u8,
    /// `r_powerupglow`, `cl_muzzleflash`: 0 no light, 2 not of the player that we look through.
    pub powerup_glow: u8,
    pub muzzle_flash: u8,
    /// `r_powerupglow_scale`, `cl_muzzleflash_scale`.
    pub glow_scale: f32,
    pub muzzle_scale: f32,
    /// `gl_powerupshells`: a bright line around who has quad or pentagram.
    pub powerup_shells: bool,
    /// `cl_deadbodyfilter`: 1 without the bodies that lie, 2 also without those that fall.
    pub dead_bodies: u8,
    /// `cl_gibfilter`, `cl_backpackfilter`, `cl_hidenails`, `cl_hiderockets`: true leaves them out.
    pub no_gibs: bool,
    pub no_backpacks: bool,
    pub no_nails: bool,
    pub no_rockets: bool,
    /// `r_drawflame 0`.
    pub no_flames: bool,
    /// `r_drawvweps`: players hold the weapon that they have.
    pub held_weapons: bool,
    /// `r_msaa`: samples for each pixel (0, 2, 4, 8), as many as the graphics card can.
    pub msaa: u32,
    /// `r_anisotropy`: 1 to 16.
    pub anisotropy: u32,
    /// `renderscale`: the size of the picture of the world in percent, 25 to 200.
    pub render_scale: u32,
    /// `gl_miptexlevel`: 0 to 3, less detail on the walls.
    pub texture_level: u32,
    /// `gl_smoothmodels`: light on models from above and one side; 0 in facets, 2 even.
    pub model_light: u8,
    /// `r_fullbrightskins`: 0 players lit by the place, 1 fully lit.
    pub bright_skins: f32,
    /// `noskins`: the skin of the model for all.
    pub no_skins: bool,
    pub team: Side,
    pub enemy: Side,
    /// `r_skincolormode` for [`Side::tint`]: 0 the colour alone, 2 the skin inverted, 4 added; else over the skin. And
    /// `r_skincolormodedead`, for those that fall.
    pub tint_mode: u8,
    pub tint_mode_dead: Option<u8>,
    pub lightning: Plain,
    pub rocket: Plain,
    pub grenade: Plain,
    pub spike: Plain,
    pub finish: Finish,
}

impl Default for Look {
    fn default() -> Look {
        let plain = Plain {
            color: None,
            bright: true,
        };
        Look {
            fast_sky: false,
            fast_turb: false,
            dyes: [None; 5],
            water_alpha: 1.0,
            thick_water: false,
            draw_flat: 0,
            flat_mode: 0,
            floor_color: None,
            wall_color: None,
            fullbright: false,
            dynamic: true,
            color_lights: true,
            lit_files: true,
            dynamic_scale: 1.0,
            shaft_glow: 0.3,
            hand_alpha: 1.0,
            hand_size: 1.0,
            hand_offset: [0.0; 3],
            simple_items: false,
            simple_size: 16.0,
            simple_ours: 1,
            particles: 1,
            contrast: 1.0,
            gamma: 1.0,
            rocket_trail: 1,
            grenade_trail: 1,
            rocket_light: 1.0,
            explosion_light: 1.0,
            explosion_type: 0,
            powerup_glow: 1,
            muzzle_flash: 1,
            glow_scale: 1.0,
            muzzle_scale: 1.0,
            powerup_shells: false,
            dead_bodies: 0,
            no_gibs: false,
            no_backpacks: false,
            no_nails: false,
            no_rockets: false,
            no_flames: false,
            held_weapons: true,
            msaa: 0,
            anisotropy: 8,
            render_scale: 100,
            texture_level: 0,
            model_light: 1,
            bright_skins: 1.0,
            no_skins: false,
            team: Side::default(),
            enemy: Side::default(),
            tint_mode: 0,
            tint_mode_dead: None,
            lightning: plain,
            rocket: plain,
            grenade: plain,
            spike: plain,
            finish: Finish::default(),
        }
    }
}

/// The last of Quake's colours is 13; the newer clients go on up to here.
pub const LAST_COLOR: u8 = 34;
const FIRST_NEW: u8 = 14;

/// The colours that ezQuake and unezQuake added: 0xRRGGBB.
const NEW_COLORS: [u32; 21] = [
    0xe35b13, 0xff0000, 0x141414, 0xbfff00, 0x39ff14, 0x00ff7f, 0x00ffff, 0x00bfff, 0x007fff,
    0x9400d3, 0xff00ff, 0xff1493, 0xff6450, 0xdc143c, 0xffd700, 0x008080, 0x98ff98, 0xc8a2ff,
    0x000080, 0xffffff, 0xc0c0c0,
];

/// Quake's 14 as one colour each: 0xRRGGBB.
const OLD_COLORS: [u32; 14] = [
    0xababab, 0x6b531f, 0x6b6b97, 0x4b4b0b, 0x5f0000, 0x835713, 0xbf772f, 0xa77b5f, 0x7f5b6f,
    0x8b4f6b, 0xa3877b, 0x4f6357, 0xbba70f, 0x2323bf,
];

/// A colour of shirts, for a line or a flag.
pub fn flag_color(color: u8) -> Rgb {
    let mut all = OLD_COLORS.iter().chain(&NEW_COLORS);
    let rgb = all.nth(color.into()).copied().unwrap_or(0x00c0_c0c0);
    [16, 8, 0].map(|k| (rgb >> k) as u8)
}

/// The palette that a player's skin is drawn with: rows 1 and 6 are what the skins paint shirts and trousers with
/// (`R_TranslatePlayerSkin`).
pub fn dress(palette: &Palette, colors: [u8; 2]) -> Palette {
    let mut out = *palette;
    for (row, color) in [(1, colors[0]), (6, colors[1])] {
        let new = usize::from(color.wrapping_sub(FIRST_NEW));
        let new = NEW_COLORS.get(new).filter(|_| color >= FIRST_NEW);
        let from = usize::from(color.min(13)) * 16;
        for i in 0..16 {
            // rows 8 to 13 go from light to dark
            let shade = if color < 8 { i } else { 15 - i };
            out[row * 16 + i] = new.map_or(palette[from + shade], |rgb| {
                [16, 8, 0].map(|k| ((rgb >> k & 255) * (i as u32 + 1) / 16) as u8)
            });
        }
    }
    out
}

pub(super) fn whole(text: &str) -> i32 {
    atoi(text.as_bytes())
}

pub(super) fn real(text: &str) -> Option<f32> {
    let n: f32 = text.trim().parse().ok()?;
    n.is_finite().then_some(n)
}

fn is_off(text: &str) -> bool {
    matches!(text.trim(), "" | "off" | "-1")
}

/// `"R G B"`; nothing or `off` is none. `None`: not a colour.
pub(super) fn rgb(text: &str) -> Option<Option<Rgb>> {
    if is_off(text) {
        return Some(None);
    }
    let parts = text.split_whitespace().map(|n| n.parse().ok());
    let parts: Vec<u8> = parts.collect::<Option<_>>()?;
    Some(Some(parts.try_into().ok()?))
}

/// `"TOP BOTTOM"`, or one number for both; nothing or `off` is none.
fn pair(text: &str) -> Option<Option<[u8; 2]>> {
    if is_off(text) {
        return Some(None);
    }
    let parts = text.split_whitespace().map(|n| n.parse().ok());
    let parts: Vec<u8> = parts.collect::<Option<_>>()?;
    let both = match parts[..] {
        [one] => [one; 2],
        [top, bottom] => [top, bottom],
        _ => return None,
    };
    both.iter().all(|&c| c <= LAST_COLOR).then_some(Some(both))
}

/// The name of a skin as part of the name of a file, or nothing: it may come from another player.
pub fn safe_skin(name: &[u8]) -> String {
    let plain = |c: &u8| c.is_ascii_alphanumeric() || b"-_.".contains(c);
    let good = name.len() <= 32 && name != b"base" && name.iter().all(plain);
    match std::str::from_utf8(name) {
        Ok(name) if good && !name.contains("..") => name.to_owned(),
        _ => String::new(),
    }
}

pub(super) fn change<T>(to: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *to = value;
    }
}

impl Side {
    fn set(&mut self, name: &str, value: &str) -> bool {
        match name {
            "color" => change(&mut self.colors, pair(value)),
            "skin" => self.skin = safe_skin(value.as_bytes()),
            "quadskin" => self.power_skins[0] = safe_skin(value.as_bytes()),
            "pentskin" => self.power_skins[1] = safe_skin(value.as_bytes()),
            "bothskin" => self.power_skins[2] = safe_skin(value.as_bytes()),
            "forceskins" => self.by_player = whole(value).clamp(0, 3) as u8,
            _ => return false,
        }
        true
    }
}

impl Look {
    /// Changes one option by the name that it has in the C++ client. False: not one of these. A value that cannot be read
    /// changes nothing.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let name = name.to_ascii_lowercase();
        let on = whole(value) != 0;
        let small = whole(value).clamp(0, 255) as u8;
        let within = |low: f32, high: f32| real(value).map(|v| v.clamp(low, high));
        let share = within(0.0, 1.0);
        let power = |most: u32| {
            let n = u32::try_from(whole(value)).ok()?;
            (n <= 1 || n.is_power_of_two()).then_some(n.min(most))
        };
        for (start, side) in [("team", &mut self.team), ("enemy", &mut self.enemy)] {
            if let Some(rest) = name.strip_prefix(start) {
                return side.set(rest, value);
            }
        }
        match name.as_str() {
            "r_fastsky" => self.fast_sky = on,
            "r_fastturb" => self.fast_turb = on,
            "r_watercolor" => change(&mut self.dyes[Dyed::Water as usize], rgb(value)),
            "r_slimecolor" => change(&mut self.dyes[Dyed::Slime as usize], rgb(value)),
            "r_lavacolor" => change(&mut self.dyes[Dyed::Lava as usize], rgb(value)),
            "r_telecolor" => change(&mut self.dyes[Dyed::Teleporter as usize], rgb(value)),
            "r_skycolor" => change(&mut self.dyes[Dyed::Sky as usize], rgb(value)),
            "r_wateralpha" => change(&mut self.water_alpha, within(0.1, 1.0)),
            "r_drawflat" => self.draw_flat = small,
            "r_drawflat_mode" => self.flat_mode = small.min(2),
            "r_floorcolor" => change(&mut self.floor_color, rgb(value)),
            "r_wallcolor" => change(&mut self.wall_color, rgb(value)),
            "r_fullbright" => self.fullbright = on,
            "r_dynamic" => self.dynamic = on,
            "r_colorlights" => self.color_lights = on,
            "gl_loadlitfiles" => self.lit_files = on,
            "r_dynamic_scale" => change(&mut self.dynamic_scale, share),
            "r_shaftglow" => change(&mut self.shaft_glow, share),
            "r_drawviewmodel" => change(&mut self.hand_alpha, share),
            "r_viewmodelsize" => change(&mut self.hand_size, share),
            "r_viewmodeloffset" => {
                let mut parts = value.split_whitespace().map(|n| real(n).unwrap_or(0.0));
                self.hand_offset = std::array::from_fn(|_| {
                    let n = parts.next().unwrap_or(0.0);
                    if n.abs() < 50.0 { n } else { 0.0 }
                });
            }
            "gl_simpleitems" => self.simple_items = real(value).unwrap_or(0.0) != 0.0,
            "gl_simpleitems_size" => change(&mut self.simple_size, within(1.0, 16.0)),
            "gl_simpleitems_ours" => self.simple_ours = small,
            "r_particles" => self.particles = small.min(2),
            "v_contrast" => change(&mut self.contrast, within(1.0, 3.0)),
            "gamma" => change(&mut self.gamma, within(0.3, 3.0)),
            "r_rockettrail" => self.rocket_trail = small,
            "r_grenadetrail" => self.grenade_trail = small,
            "r_rocketlight" => change(&mut self.rocket_light, share),
            "r_explosionlight" => change(&mut self.explosion_light, share),
            "r_explosiontype" => self.explosion_type = small,
            "r_powerupglow" => self.powerup_glow = small,
            "cl_muzzleflash" => self.muzzle_flash = small,
            "r_powerupglow_scale" => change(&mut self.glow_scale, share),
            "cl_muzzleflash_scale" => change(&mut self.muzzle_scale, share),
            "gl_powerupshells" => self.powerup_shells = on,
            "cl_deadbodyfilter" => self.dead_bodies = small,
            "cl_gibfilter" => self.no_gibs = on,
            "cl_backpackfilter" => self.no_backpacks = on,
            "cl_hidenails" => self.no_nails = on,
            "cl_hiderockets" => self.no_rockets = on,
            "r_drawflame" => self.no_flames = !on,
            "r_drawvweps" => self.held_weapons = on,
            "r_msaa" => change(&mut self.msaa, power(8)),
            "r_anisotropy" => change(&mut self.anisotropy, power(16).map(|n| n.max(1))),
            "renderscale" => {
                let percent = value.trim().trim_end_matches('%');
                change(
                    &mut self.render_scale,
                    real(percent).map(|v| v.clamp(25.0, 200.0) as u32),
                );
            }
            "gl_miptexlevel" => self.texture_level = u32::from(small.min(3)),
            "gl_smoothmodels" => self.model_light = small.min(2),
            "r_fullbrightskins" => change(&mut self.bright_skins, share),
            "noskins" => self.no_skins = on,
            "r_teamskincolor" => change(&mut self.team.tint, rgb(value)),
            "r_enemyskincolor" => change(&mut self.enemy.tint, rgb(value)),
            "r_skincolormode" => self.tint_mode = small,
            "r_skincolormodedead" => self.tint_mode_dead = u8::try_from(whole(value)).ok(),
            "gl_custom_lg_color" => change(&mut self.lightning.color, rgb(value)),
            "gl_custom_rocket_color" => change(&mut self.rocket.color, rgb(value)),
            "gl_custom_grenade_color" => change(&mut self.grenade.color, rgb(value)),
            "gl_custom_spike_color" => change(&mut self.spike.color, rgb(value)),
            "gl_custom_lg_fullbright" => self.lightning.bright = on,
            "gl_custom_rocket_fullbright" => self.rocket.bright = on,
            "gl_custom_grenade_fullbright" => self.grenade.bright = on,
            "gl_custom_spike_fullbright" => self.spike.bright = on,
            _ => return self.finish.set(&name, value),
        }
        true
    }

    /// What of it this server lets a player have; who only watches has it all.
    pub fn allowed(&self, p: &Parser) -> Look {
        let mut look = self.clone();
        let say = |key: &[u8]| p.serverinfo.get(key).map(Vec::as_slice);
        let fortress = say(b"*gamedir") == Some(b"fortress");
        if fortress {
            // colours there tell who is a spy
            (look.team.tint, look.enemy.tint) = (None, None);
        }
        if p.spectator {
            return look;
        }
        let rules = look.finish.rules;
        if rules.classic_particles {
            look.particles = 1;
        }
        if rules.no_outline {
            let line = &mut look.finish.outline;
            (line.models, line.world) = (false, false);
        }
        if rules.no_flat {
            look.draw_flat = 0;
        }
        let number = |key: &[u8]| {
            let text = std::str::from_utf8(say(key).unwrap_or_default());
            text.ok().filter(|t| !t.is_empty()).map(real)
        };
        // through water only as far as the server's map was made for
        let visible = number(b"watervis").flatten().unwrap_or(0.0).clamp(0.0, 1.0);
        look.thick_water = look.water_alpha < 1.0 && visible == 0.0;
        look.water_alpha = look.water_alpha.max(1.0 - visible);
        look.fullbright &= say(b"*cheats").is_some();
        let most = match number(b"fbskins") {
            Some(most) => most.unwrap_or(0.0).clamp(0.0, 1.0),
            None if fortress => 0.0,
            None => 1.0,
        };
        look.bright_skins = look.bright_skins.min(most);
        let asked = atoi(say(b"fpd").unwrap_or_default());
        let (skins, colors) = (asked & 256 != 0, asked & 512 != 0);
        if skins || colors {
            look.enemy.by_player = 0;
        }
        for side in [&mut look.team, &mut look.enemy] {
            if skins {
                side.skin.clear();
                side.power_skins = Default::default();
            }
            if colors {
                side.colors = None;
            }
            if skins || colors {
                side.tint = None;
            }
        }
        look
    }

    /// The weapon at the bottom of the view: how much longer than it is.
    pub fn hand_length(&self) -> f32 {
        0.5 + self.hand_size / 2.0
    }

    /// The trail that something with these flags of its model leaves.
    pub fn trail_of(&self, flags: u32) -> u32 {
        let own = flags & (mdl::ROCKET | mdl::GRENADE);
        let kind = match own {
            0 => return flags,
            mdl::GRENADE => self.grenade_trail,
            _ => self.rocket_trail,
        };
        // the new trails are one look: only its colour, and none at all, are not lost in it
        let fixed = self.particles == 2 && self.finish.effects.trails == Make::New;
        let new = match kind {
            0 => 0,
            _ if fixed && !matches!(kind, 8 | 10) => own,
            2 => own ^ (mdl::ROCKET | mdl::GRENADE),
            4 => mdl::ZOMBIE_GIB,
            5 => mdl::GIB,
            6 => mdl::TRACER,
            7 => mdl::TRACER2,
            // the looks of these are QWNext's: Quake's squares show them as a rocket's
            3 => mdl::ROCKET | THIN,
            8 => mdl::ROCKET | BLUE,
            9 => mdl::ROCKET | LAVA,
            10 => mdl::ROCKET | GREEN,
            11 => mdl::ROCKET | WAVE,
            12 => mdl::ROCKET | SMOKY,
            _ => own,
        };
        flags & !own | new
    }

    /// The light that a rocket gives, if any.
    pub fn rocket_shine(&self, origin: Vec3) -> Option<Light> {
        (self.rocket_light > 0.0).then_some(Light {
            origin,
            radius: 200.0 * self.rocket_light,
            color: match self.rocket_trail {
                8 => [0.45, 0.85, 1.35],
                10 => [0.45, 1.35, 0.45],
                _ => [1.35, 0.85, 0.45],
            },
        })
    }

    /// The lights as the player wants them, once all are there.
    pub fn settle(&self, lights: &mut Vec<Light>) {
        if !self.dynamic {
            lights.clear();
        }
        for light in lights {
            if !self.color_lights {
                light.color = [1.0; 3];
            }
            light.color = light.color.map(|c| c * self.dynamic_scale);
        }
    }

    /// How a player of a side looks. `effects` are those of the server: quad and pentagram have skins of their own.
    pub fn wear(&self, e: &mut Entity, mate: bool, by_player: String, effects: i32) {
        let side = if mate { &self.team } else { &self.enemy };
        e.colors = side.colors.or(e.colors);
        if self.no_skins {
            e.skin_name.clear();
        }
        let power = usize::from(effects & 64 != 0) + 2 * usize::from(effects & 128 != 0);
        let power = power.checked_sub(1).map(|i| &side.power_skins[i]);
        for name in [Some(&by_player), Some(&side.skin), power]
            .into_iter()
            .flatten()
        {
            if !name.is_empty() {
                e.skin_name.clone_from(name);
            }
        }
        if e.is_body() {
            let dead = self.tint_mode_dead.filter(|_| e.is_falling());
            let mode = dead.unwrap_or(self.tint_mode);
            // these two leave the skin as it is
            e.tint = side
                .tint
                .filter(|_| mode != 1 && mode != 3)
                .map(|c| (c, mode));
        }
    }

    /// Whether to leave it out.
    pub fn hides(&self, e: &Entity) -> bool {
        let is = |names: &[&str]| names.iter().any(|n| e.model == n.as_bytes());
        if e.is_body() || matches!(e.who, Who::Held(_)) {
            return match self.dead_bodies {
                0 => false,
                1 => matches!(e.frame, 49 | 60 | 69 | 84 | 93 | 102),
                _ => e.is_falling(),
            };
        }
        self.no_gibs
            && is(&[
                "progs/h_player.mdl",
                "progs/gib1.mdl",
                "progs/gib2.mdl",
                "progs/gib3.mdl",
            ])
            || self.no_backpacks && is(&["progs/backpack.mdl"])
            || self.no_nails && is(&["progs/spike.mdl", "progs/s_spike.mdl"])
            || self.no_rockets && is(&["progs/missile.mdl"])
            || self.no_flames
                && matches!(e.who, Who::Static(_))
                && is(&["progs/flame.mdl", "progs/flame2.mdl"])
    }

    /// `gl_custom_*`: of what flies.
    pub fn plain(&self, model: &[u8]) -> Option<(Rgb, bool)> {
        let plain = match model {
            b"progs/missile.mdl" => &self.rocket,
            b"progs/grenade.mdl" => &self.grenade,
            b"progs/spike.mdl" | b"progs/s_spike.mdl" => &self.spike,
            _ if model.starts_with(b"progs/bolt") => &self.lightning,
            _ => return None,
        };
        plain.color.map(|c| (c, plain.bright))
    }

    /// The skins that it names, to be read before they are seen.
    pub fn skin_names(&self) -> impl Iterator<Item = &String> {
        let sides = [&self.team, &self.enemy].into_iter();
        let all = sides.flat_map(|s| s.power_skins.iter().chain([&s.skin]));
        all.filter(|name| !name.is_empty())
    }

    /// Whether an explosion shows its fire (`progs/s_explod.spr`).
    pub fn has_fire(&self) -> bool {
        self.particles != 2 && matches!(self.explosion_type, 0 | 1 | 7 | 8)
    }
}

/// The skin of a player by [`Side::by_player`]. `mate`: of the team called `team`, which is not empty.
pub fn skin_of_player(p: &Parser, slot: usize, kind: u8, mate: bool, team: &[u8]) -> String {
    let field = |i: usize, key: &[u8]| info::get(&p.players[i].userinfo, key).to_vec();
    match kind {
        1 => {
            let name = crate::proto::text::readable(&field(slot, b"name"));
            let plain = |c: char| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            };
            safe_skin(name.chars().map(plain).collect::<String>().as_bytes())
        }
        2 => p.players[slot].userid.to_string(),
        3 => {
            let here = |i: usize| !field(i, b"name").is_empty() && field(i, b"*spectator") != b"1";
            let same = |i: usize| (!team.is_empty() && field(i, b"team") == team) == mate;
            let place = (0..=slot)
                .filter(|&i| (here(i) || i == slot) && same(i))
                .count();
            format!("{}{place}", if mate { 't' } else { 'e' })
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_set_by_name_and_kept_within_reach() {
        let mut look = Look::default();
        let lines = [
            ("r_skycolor", "40 80 150"),
            ("R_FastSky", "1"),
            ("teamcolor", "16"),
            ("enemycolor", "4 3"),
            ("enemyskin", "2_green"),
            ("enemyquadskin", "../2_yellow"),
            ("r_wateralpha", "0"),
            ("r_msaa", "16"),
            ("r_anisotropy", "3"),
            ("renderscale", "50%"),
            ("r_viewmodeloffset", "1 -2 70"),
            ("r_wallcolor", "off"),
        ];
        for (name, value) in lines {
            assert!(look.set(name, value), "{name}");
        }
        assert!(!look.set("teamlock", "1") && !look.set("sensitivity", "3"));
        assert_eq!(look.dyes[Dyed::Sky as usize], Some([40, 80, 150]));
        assert_eq!(
            (look.team.colors, look.enemy.colors),
            (Some([16, 16]), Some([4, 3]))
        );
        assert_eq!(look.enemy.skin, "2_green");
        assert_eq!(look.enemy.power_skins[0], "");
        assert_eq!((look.water_alpha, look.msaa, look.anisotropy), (0.1, 8, 8));
        assert_eq!(
            (look.render_scale, look.hand_offset),
            (50, [1.0, -2.0, 0.0])
        );
        look.set("teamcolor", "99");
        assert_eq!(look.team.colors, Some([16, 16]));
        look.set("teamcolor", "off");
        assert_eq!(look.team.colors, None);
    }

    #[test]
    fn a_player_has_what_the_server_lets_him() {
        let mut look = Look::default();
        for (name, value) in [
            ("r_wateralpha", "0.3"),
            ("r_fullbright", "1"),
            ("enemyskin", "a"),
            ("enemycolor", "4"),
        ] {
            look.set(name, value);
        }
        let mut p = Parser::new();
        let with = look.allowed(&p);
        assert_eq!((with.water_alpha, with.fullbright), (1.0, false));
        assert_eq!(with.enemy, look.enemy);
        for (key, value) in [("watervis", "1"), ("fpd", "768"), ("fbskins", "0.5")] {
            p.serverinfo.insert(key.into(), value.into());
        }
        let with = look.allowed(&p);
        assert_eq!((with.water_alpha, with.bright_skins), (0.3, 0.5));
        assert_eq!(with.enemy, Side::default());
        p.spectator = true;
        assert_eq!(look.allowed(&p), look);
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
        let p = dress(&palette, [15, 34]);
        assert_eq!((p[16], p[31]), ([15, 0, 0], [255, 0, 0]));
        assert_eq!(p[111], [0xc0; 3]);
    }

    #[test]
    fn textures_are_dyed_by_their_names() {
        let names = [
            &b"*Lava1"[..],
            b"*slime0",
            b"*teleport",
            b"*04mwat1",
            b"SKY4",
            b"wall",
        ];
        let all = names.map(Dyed::of);
        assert_eq!(
            all,
            [
                Some(Dyed::Lava),
                Some(Dyed::Slime),
                Some(Dyed::Teleporter),
                Some(Dyed::Water),
                Some(Dyed::Sky),
                None
            ]
        );
    }
}
