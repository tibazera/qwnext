//! Draws the world: a map, its models and its sky. But for [`Assets`] it knows nothing of files or settings: who calls says how things
//! look ([`Look`]) and what there is to see ([`View`]).
//!
//! Each frame: [`Renderer::begin`], then [`Renderer::draw`] inside a pass of the same format and samples.

mod assets;
mod draw;
mod flat;
mod stage;

pub use assets::{Assets, Files, LightOptions, Options};
pub use draw::post::{CameraView, EffectsFrame, Post, Screen, jitter, screenshot};
pub use draw::{Dynamic, Lit, PicturePart, Renderer, View};
pub use flat::Flats;
pub use stage::{Model, World, picture, texture};

/// Of this renderer: what [`Renderer::add_model`] gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelId(pub(crate) usize);

/// What [`Renderer::add_skin`] gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkinId(pub(crate) usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Model(ModelId),
    /// A part of the map: 1 and up, as in `*1`.
    Brush(u32),
}

/// A picture of an item, and how it turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stands {
    /// Flat to the camera.
    #[default]
    Facing,
    Upright,
    /// Upright, and turned to the eye.
    Turned,
    /// Upright, with the yaw of its own.
    Own,
}

/// One thing to draw. Colors are `0xRRGGBB`.
#[derive(Clone, Copy, Debug)]
pub struct Entity {
    pub thing: Thing,
    /// Of a brush: not 0 shows the other set of animated textures.
    pub pose: u32,
    /// The pose before, drawn blended by `lerp` (1 = `pose` alone).
    pub before: u32,
    pub lerp: f32,
    pub origin: [f32; 3],
    /// Pitch, yaw and roll as Quake has them.
    pub angles: [f32; 3],
    /// 1 = the texture as it is.
    pub light: f32,
    /// That light, whatever lights are near.
    pub full_light: bool,
    /// In place of the model's own.
    pub skin: Option<SkinId>,
    /// The weapon of the view: in the nearest 0.3 of the depth, so that no wall cuts it.
    pub in_hand: bool,
    pub stands: Stands,
    /// Stretches a model along its own x.
    pub length: f32,
    pub size: f32,
    pub outline: Option<u32>,
    /// Blended over what hides it.
    pub xray: Option<u32>,
    /// A wide bright line, in place of the outline.
    pub shell: Option<u32>,
    /// A box around a part of the world: only its shell is drawn.
    pub hull: bool,
    /// Its light comes from a side ([`Look::model_shade`]).
    pub shaded: bool,
    /// Below 1 less of the extra light that shining texels have with bloom.
    pub glow: f32,
    /// Below 1 a model is see-through.
    pub alpha: f32,
}

impl Entity {
    pub fn new(thing: Thing) -> Self {
        Self {
            thing,
            pose: 0,
            before: 0,
            lerp: 1.0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            light: 1.0,
            full_light: false,
            skin: None,
            in_hand: false,
            stands: Stands::Facing,
            length: 1.0,
            size: 1.0,
            outline: None,
            xray: None,
            shell: None,
            hull: false,
            shaded: false,
            glow: 1.0,
            alpha: 1.0,
        }
    }
}

/// Adds `radius - distance` to the light of what it reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    pub origin: [f32; 3],
    pub radius: f32,
    /// Multiplies what it adds.
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fade {
    /// From here to there.
    Linear(f32, f32),
    Exponential(f32),
    Squared(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    pub fade: Fade,
    pub color: u32,
    /// How much of it the sky takes, 0 to 1.
    pub sky: f32,
}

/// Walls or floors without their textures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flat {
    /// The average of each texture.
    Average,
    Color(u32),
}

/// How walls and floors without textures keep something of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlatStyle {
    #[default]
    Plain,
    /// The texture, in that color.
    Dyed,
    /// Only how bright the texture is.
    Brightness,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shade {
    #[default]
    Even,
    Smooth,
    Facets,
}

/// How textures are read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    /// 1 = none.
    pub anisotropy: f32,
    /// Up close the texels are squares.
    pub hard: bool,
    /// How many of the finest levels the map leaves out.
    pub skip: u32,
    /// Below 0 is sharper.
    pub bias: f32,
}

/// Everything that the player's settings change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub gamma: f32,
    pub contrast: f32,
    /// What the light of the map is multiplied by.
    pub map_light: f32,
    /// Into a picture of floating point, shining things get more light: how much, 0.55 and up all of it.
    pub bloom: f32,
    pub fog: Option<Fog>,
    /// Moving light on what is under water, 0 = none.
    pub caustics: f32,
    pub shadow_dark: f32,
    pub model_shade: Shade,
    /// The sky in one color.
    pub fast_sky: bool,
    /// Clouds with volume in place of Quake's two layers.
    pub deep_sky: bool,
    pub floors: Option<Flat>,
    pub walls: Option<Flat>,
    pub flat_style: FlatStyle,
    /// How opaque QWNext's own water is, 0 = Quake's.
    pub water: f32,
    pub refraction: u8,
    /// Liquids in one color.
    pub fast_liquids: bool,
    /// Pixels around models that have an outline.
    pub model_outline: f32,
    /// Pixels of a line on the edges of the map.
    pub world_outline: f32,
    pub world_outline_color: u32,
    /// Colors for water, slime, lava, teleporters and sky; zeros leave it as it is.
    pub dyes: [[f32; 3]; 5],
    pub filter: Filter,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            gamma: 1.0,
            contrast: 1.0,
            map_light: 1.0,
            bloom: 0.0,
            fog: None,
            caustics: 0.0,
            shadow_dark: 1.0,
            model_shade: Shade::Even,
            fast_sky: false,
            deep_sky: false,
            floors: None,
            walls: None,
            flat_style: FlatStyle::Plain,
            water: 0.0,
            refraction: 0,
            fast_liquids: false,
            model_outline: 0.0,
            world_outline: 0.0,
            world_outline_color: 0,
            dyes: [[0.0; 3]; 5],
            filter: Filter {
                anisotropy: 1.0,
                hard: false,
                skip: 0,
                bias: 0.0,
            },
        }
    }
}
