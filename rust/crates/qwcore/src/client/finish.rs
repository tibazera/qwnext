//! What goes over Quake's look, by the names that the C++ client gives it: effects, lines, fog, light, sky, and what is done
//! to the finished picture. [`super::look::Look`] holds it and passes on what it does not know by itself.

use super::look::{Rgb, change, real, rgb, whole};
use super::scene::{Scene, Who};
use crate::world::Vec3;
use crate::world::collision::{LAVA, SLIME, WATER};

/// `fx_explosions` and the like: how a kind of effect looks with `r_particles 2`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Make {
    None,
    /// Plasma, waves, ribbons and motes.
    #[default]
    New,
    /// Fire, smoke and sparks.
    Fire,
}

impl Make {
    fn of(value: &str) -> Make {
        match whole(value) {
            0 => Make::None,
            1 => Make::New,
            _ => Make::Fire,
        }
    }
}

/// How the effects of `r_particles 2` look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectLook {
    pub explosions: Make,
    pub trails: Make,
    pub impacts: Make,
    pub blood: Make,
    pub teleports: Make,
    pub lightning: Make,
    /// `fx_marks`: what the new ones leave on walls and floors.
    pub marks: bool,
    /// `fx_amount`, `fx_size`, `fx_time`: how many small pieces, how large, and how long they last.
    pub amount: f32,
    pub size: f32,
    pub time: f32,
    /// `fx_alpha`, `fx_explosions_alpha`: how visible all of them and the explosions are.
    pub alpha: f32,
    pub blast_alpha: f32,
    /// `r_blood`: how much of it.
    pub gore: f32,
    /// `fx_explosion_color`, `fx_trail_color`, `fx_blood_color`. `None`: as made.
    pub blast_color: Option<Rgb>,
    pub trail_color: Option<Rgb>,
    pub blood_color: Option<Rgb>,
}

/// `r_fx_fog` and what belongs to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogLook {
    /// 0 none, 1 always, 2 only with the eyes in water, slime or lava.
    pub mode: i32,
    pub model: u8,
    pub start: f32,
    pub end: f32,
    /// From 0 to 1.
    pub density: f32,
    /// How much of it the sky takes.
    pub sky: f32,
    /// In air, water, slime and lava.
    pub colors: [Rgb; 4],
}

/// The fog of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// 0 from `start` to `end`, 1 and 2 by its density.
    pub model: u8,
    pub start: f32,
    pub end: f32,
    pub density: f32,
    pub sky: f32,
    pub color: Rgb,
}

/// `gl_outline`: lines around things.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub models: bool,
    /// The edges of the map.
    pub world: bool,
    pub model_color: Rgb,
    /// Of players and what they hold. `None`: as the other models.
    pub team_color: Option<Rgb>,
    pub enemy_color: Option<Rgb>,
    pub world_color: Rgb,
    /// 1 is a pixel and a half at 1080 lines.
    pub model_width: f32,
    pub world_width: f32,
    /// `gl_outline_use_player_color`: players in the colour of their shirt.
    pub shirts: bool,
}

/// What a ruleset of ezQuake takes from a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Quake's squares, neither the effects nor none at all.
    pub classic_particles: bool,
    pub no_outline: bool,
    pub no_flat: bool,
}

impl Rules {
    fn of(name: &str) -> Rules {
        let name = name.trim();
        Rules {
            classic_particles: matches!(name, "smackdown" | "smackdrive" | "qcon"),
            no_outline: name == "qcon",
            no_flat: name == "mtfl",
        }
    }
}

/// `r_bloom`, `vid_framebuffer_fxaa`, `r_fsr`: what is done to the picture of the world before the overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct After {
    /// `r_bloom` and `r_bloom_scale`.
    pub bloom: bool,
    pub bloom_scale: f32,
    pub fxaa: bool,
    /// 0 the pixels as they are, else FSR 1, where `renderscale` is below 100.
    pub fsr: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finish {
    pub effects: EffectLook,
    /// `r_telesplash`: also of the classic particles.
    pub splash: bool,
    pub outline: Outline,
    pub fog: FogLook,
    pub after: After,
    /// `gl_modulate`: the light of the map.
    pub map_light: f32,
    /// `r_shaftlook`: lightning as QWNext draws it, `r_shaftalpha`: how much of it is there.
    pub own_bolt: bool,
    pub bolt_alpha: f32,
    /// `r_sky3d`: clouds with volume.
    pub clouds: bool,
    /// `r_skyname`: six pictures of `env`. Empty: those that the map names; `off`: none.
    pub sky_name: String,
    /// `r_shadows`: 1 under players, 2 also under items; `r_shadows_scale`: how dark.
    pub shadows: u8,
    pub shadow_dark: f32,
    /// `gl_caustics`, `gl_coronas`, `gl_weather_rain`: how strong.
    pub caustics: f32,
    pub coronas: f32,
    pub rain: f32,
    /// `gl_spec_xray`: who watches a recording or QTV sees players behind walls, within this reach (0: any).
    pub xray: bool,
    pub xray_reach: f32,
    /// `gl_texturemode gl_nearest...`: the texels of near walls stay squares.
    pub squares: bool,
    pub rules: Rules,
}

impl Default for Finish {
    fn default() -> Finish {
        Finish {
            effects: EffectLook {
                explosions: Make::New,
                trails: Make::New,
                impacts: Make::New,
                blood: Make::New,
                teleports: Make::New,
                lightning: Make::New,
                marks: true,
                amount: 1.0,
                size: 1.0,
                time: 1.0,
                alpha: 1.0,
                blast_alpha: 1.0,
                gore: 1.0,
                blast_color: None,
                trail_color: None,
                blood_color: None,
            },
            splash: true,
            outline: Outline {
                models: false,
                world: false,
                model_color: [0; 3],
                team_color: None,
                enemy_color: None,
                world_color: [0; 3],
                model_width: 1.0,
                world_width: 1.0,
                shirts: false,
            },
            fog: FogLook {
                mode: 0,
                model: 2,
                start: 50.0,
                end: 800.0,
                density: 0.125 / 64.0,
                sky: 0.3,
                colors: [[153, 128, 103], [32, 64, 128], [128, 255, 0], [255, 64, 0]],
            },
            after: After {
                bloom: false,
                bloom_scale: 0.5,
                fxaa: false,
                fsr: 1,
            },
            map_light: 1.0,
            own_bolt: false,
            bolt_alpha: 1.0,
            clouds: false,
            sky_name: "off".to_owned(),
            shadows: 0,
            shadow_dark: 1.0,
            caustics: 0.0,
            coronas: 0.0,
            rain: 0.0,
            xray: false,
            xray_reach: 1500.0,
            squares: false,
            rules: Rules::default(),
        }
    }
}

/// What casts a shadow of its own with `r_shadows 2`, by the start of its name.
const ITEMS: [&[u8]; 9] = [
    b"progs/g_",
    b"progs/armor",
    b"progs/backpack",
    b"progs/quaddama",
    b"progs/invulner",
    b"progs/invisibl",
    b"progs/suit",
    b"progs/w_",
    b"progs/b_",
];
/// As many as the shader takes.
pub const MOST_SHADOWS: usize = 32;

impl Finish {
    /// Changes one option. False: not one of these. A value that cannot be read changes nothing.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let on = whole(value) != 0;
        let small = whole(value).clamp(0, 255) as u8;
        let within = |low: f32, high: f32| real(value).map(|v| v.clamp(low, high));
        let share = within(0.0, 1.0);
        let color = || rgb(value).flatten();
        // no colour, or one that cannot be read, is black
        let black = || color().unwrap_or_default();
        let (fx, line, fog, after) = (
            &mut self.effects,
            &mut self.outline,
            &mut self.fog,
            &mut self.after,
        );
        match name {
            "fx_explosions" => fx.explosions = Make::of(value),
            "fx_trails" => fx.trails = Make::of(value),
            "fx_impacts" => fx.impacts = Make::of(value),
            "fx_blood" => fx.blood = Make::of(value),
            "fx_teleports" => fx.teleports = Make::of(value),
            "fx_lightning" => fx.lightning = Make::of(value),
            "fx_marks" => fx.marks = on,
            "fx_amount" => change(&mut fx.amount, within(0.0, 3.0)),
            "fx_size" => change(&mut fx.size, within(0.2, 3.0)),
            "fx_time" => change(&mut fx.time, within(0.2, 3.0)),
            "fx_alpha" => change(&mut fx.alpha, share),
            "fx_explosions_alpha" => change(&mut fx.blast_alpha, share),
            "r_blood" => change(&mut fx.gore, within(0.0, 3.0)),
            "fx_explosion_color" => fx.blast_color = color(),
            "fx_trail_color" => fx.trail_color = color(),
            "fx_blood_color" => fx.blood_color = color(),
            "r_telesplash" => self.splash = on,
            "gl_outline" => {
                (line.models, line.world) = (whole(value) & 1 != 0, whole(value) & 2 != 0)
            }
            "gl_outline_color_model" => line.model_color = black(),
            "gl_outline_color_team" => line.team_color = color(),
            "gl_outline_color_enemy" => line.enemy_color = color(),
            "gl_outline_color_world" => line.world_color = black(),
            "gl_outline_scale_model" => change(&mut line.model_width, share),
            "gl_outline_scale_world" => change(&mut line.world_width, within(0.0, 3.0)),
            "gl_outline_use_player_color" => line.shirts = on,
            "r_fx_fog" => fog.mode = whole(value),
            "r_fx_fog_model" => fog.model = small.min(2),
            "r_fx_fog_start" => change(&mut fog.start, within(0.0, 65536.0)),
            "r_fx_fog_end" => change(&mut fog.end, within(0.0, 65536.0)),
            "r_fx_fog_density" => change(&mut fog.density, within(0.0, 64.0).map(|d| d / 64.0)),
            "r_fx_fog_sky" => change(&mut fog.sky, share),
            "r_fx_fog_color_air" => fog.colors[0] = color().unwrap_or(FOG),
            "r_fx_fog_color_water" => fog.colors[1] = color().unwrap_or(FOG),
            "r_fx_fog_color_slime" => fog.colors[2] = color().unwrap_or(FOG),
            "r_fx_fog_color_lava" => fog.colors[3] = color().unwrap_or(FOG),
            "r_bloom" => after.bloom = on,
            "r_bloom_scale" => change(&mut after.bloom_scale, within(0.02, 1.0)),
            "vid_framebuffer_fxaa" => after.fxaa = on,
            "r_fsr" => after.fsr = small,
            "gl_modulate" => change(&mut self.map_light, within(0.5, 3.0)),
            "r_shaftlook" => self.own_bolt = on,
            "r_shaftalpha" => change(&mut self.bolt_alpha, share),
            "r_sky3d" => self.clouds = on,
            "r_skyname" => self.sky_name = value.trim().to_owned(),
            "r_shadows" => self.shadows = small.min(2),
            "r_shadows_scale" => change(&mut self.shadow_dark, share),
            "gl_caustics" => change(&mut self.caustics, within(0.0, 2.0)),
            "gl_coronas" => change(&mut self.coronas, within(0.0, 2.0)),
            "gl_weather_rain" => change(&mut self.rain, within(0.0, 4.0)),
            "gl_spec_xray" => self.xray = on,
            "gl_spec_xray_distance" => change(&mut self.xray_reach, within(0.0, 65536.0)),
            "gl_texturemode" => {
                self.squares = value.trim().to_ascii_lowercase().starts_with("gl_nearest")
            }
            "ruleset" => self.rules = Rules::of(value),
            _ => return false,
        }
        true
    }

    /// The fog with the eyes in `contents`.
    pub fn fog_in(&self, contents: i32) -> Option<Fog> {
        let f = &self.fog;
        let place = match contents {
            WATER => 1,
            SLIME => 2,
            LAVA => 3,
            _ => 0,
        };
        (f.mode == 1 || f.mode == 2 && place > 0).then(|| Fog {
            model: f.model,
            start: f.start,
            end: f.end,
            density: f.density,
            sky: f.sky,
            color: f.colors[place],
        })
    }

    /// Where shadows fall and how wide they are, the nearest to the eye first.
    pub fn shadows_of(&self, scene: &Scene, eye: Vec3) -> Vec<[f32; 4]> {
        if self.shadows == 0 {
            return Vec::new();
        }
        let casts = scene.entities.iter().filter_map(|e| {
            let item = || {
                self.shadows > 1
                    && !matches!(e.who, Who::Held(_))
                    && ITEMS.iter().any(|i| e.model.starts_with(i))
            };
            let size = match e.who {
                Who::Hand => return None,
                _ if e.is_body() => 22.0,
                _ if item() => 18.0,
                _ => return None,
            };
            let [x, y, z] = e.origin;
            Some([x, y, z, size])
        });
        let mut all: Vec<_> = casts.collect();
        let far = |s: &[f32; 4]| (0..3).map(|k| (s[k] - eye[k]).powi(2)).sum::<f32>();
        all.sort_by(|a, b| far(a).total_cmp(&far(b)));
        all.truncate(MOST_SHADOWS);
        all
    }

    /// Only players within reach of `gl_spec_xray` show through walls.
    pub fn limit_xray(&self, scene: &mut Scene) {
        let (reach, eye) = (self.xray_reach, scene.eye);
        for e in scene.entities.iter_mut().filter(|e| e.xray.is_some()) {
            let far = (0..3).map(|k| (e.origin[k] - eye[k]).powi(2)).sum::<f32>();
            if reach > 0.0 && far > reach * reach {
                e.xray = None;
            }
        }
    }

    /// The name of the sky to show on a map that asks for one. Empty: none.
    pub fn sky_of<'a>(&'a self, map: &'a str) -> &'a str {
        match self.sky_name.as_str() {
            "" => map,
            "off" | "none" => "",
            name => name,
        }
    }
}

/// Where a colour cannot be read.
const FOG: Rgb = [0x99, 0x80, 0x67];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::look::Look;
    use crate::client::scene::Entity;
    use crate::proto::svc::Parser;

    #[test]
    fn the_look_passes_these_on() {
        let mut look = Look::default();
        for (name, value) in [
            ("gl_outline", "3"),
            ("GL_Outline_Color_Enemy", "255 0 0"),
            ("fx_trails", "2"),
            ("r_fx_fog", "2"),
            ("r_fx_fog_density", "32"),
            ("r_bloom_scale", "0"),
            ("gl_modulate", "9"),
        ] {
            assert!(look.set(name, value), "{name}");
        }
        assert!(!look.set("r_nothing", "1"));
        let f = &look.finish;
        assert!(f.outline.models && f.outline.world);
        assert_eq!(f.outline.enemy_color, Some([255, 0, 0]));
        assert_eq!(
            (f.effects.trails, f.after.bloom_scale, f.map_light),
            (Make::Fire, 0.02, 3.0)
        );
        assert_eq!(f.fog_in(-1), None);
        let fog = f.fog_in(WATER).unwrap();
        assert_eq!((fog.color, fog.density), ([32, 64, 128], 0.5));
    }

    #[test]
    fn a_ruleset_binds_players_only() {
        let mut look = Look::default();
        for (name, value) in [
            ("r_particles", "2"),
            ("gl_outline", "1"),
            ("ruleset", "qcon"),
        ] {
            look.set(name, value);
        }
        let mut p = Parser::new();
        let with = look.allowed(&p);
        assert_eq!((with.particles, with.finish.outline.models), (1, false));
        p.spectator = true;
        assert_eq!(look.allowed(&p), look);
        look.set("ruleset", "mtfl");
        look.set("r_drawflat", "1");
        p.spectator = false;
        assert_eq!(look.allowed(&p).draw_flat, 0);
    }

    #[test]
    fn shadows_are_of_the_nearest() {
        let one = |model: &[u8], x: f32| Entity {
            model: model.to_vec(),
            origin: [x, 0.0, 0.0],
            ..Default::default()
        };
        let scene = Scene {
            entities: vec![
                one(b"progs/armor.mdl", 5.0),
                one(b"progs/player.mdl", 9.0),
                one(b"progs/missile.mdl", 1.0),
            ],
            ..Default::default()
        };
        let mut f = Finish::default();
        assert!(f.shadows_of(&scene, [0.0; 3]).is_empty());
        f.set("r_shadows", "1");
        assert_eq!(f.shadows_of(&scene, [0.0; 3]), [[9.0, 0.0, 0.0, 22.0]]);
        f.set("r_shadows", "2");
        assert_eq!(f.shadows_of(&scene, [0.0; 3])[0], [5.0, 0.0, 0.0, 18.0]);
    }
}
