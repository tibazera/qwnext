//! Draws the world with Vulkan: the map, its models, particles and what lies flat over them. It knows nothing of servers or
//! files; [`Renderer`] is given all that it shows. All the `unsafe` of the client is in this crate.

mod gpu;
mod pipeline;
mod renderer;
mod target;

use std::fmt;

use ash::vk;
use qwcore::client::camera::Camera;
use qwcore::client::scene::Light;

pub use renderer::Renderer;

const DEPTH: vk::Format = vk::Format::D32_SFLOAT;

#[derive(Debug)]
pub enum Error {
    /// The system has no Vulkan library.
    NoVulkan(String),
    /// No GPU has Vulkan 1.3 and can show a picture in the window.
    NoDevice,
    NoMemory,
    /// A compiled shader is damaged.
    Shader,
    /// The map has no faces.
    EmptyMap,
    Vulkan {
        what: &'static str,
        result: vk::Result,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoVulkan(why) => write!(f, "this system has no Vulkan: {why}"),
            Error::NoDevice => f.write_str("no graphics card with Vulkan 1.3"),
            Error::NoMemory => f.write_str("the graphics card is out of memory"),
            Error::Shader => f.write_str("a shader of the program is damaged"),
            Error::EmptyMap => f.write_str("the map has nothing to draw"),
            Error::Vulkan { what, result } => write!(f, "Vulkan refused {what}: {result}"),
        }
    }
}

impl std::error::Error for Error {}

/// A model that [`Renderer::load_model`] took. Good until the next map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelId(usize);

/// A skin that [`Renderer::add_skin`] took. Good until the next map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkinId(usize);

/// A picture for the overlay. Good as long as the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PictureId(usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// A model of the map. `pressed`: a button that shows its other textures.
    Brush { model: usize, pressed: bool },
    Model {
        model: ModelId,
        /// Of the ones it has, or one of its own.
        skin: Skin,
        /// From the first pose to the second, by `lerp`.
        poses: [u32; 2],
        lerp: f32,
        /// How light the place is; 1 is normal.
        light: f32,
        /// Shines by itself: other lights do nothing.
        bright: bool,
        /// Drawn in front of the walls that it reaches into.
        in_hand: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Skin {
    Own(usize),
    Other(SkinId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub what: What,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
}

/// A corner of the triangles of the overlay, in pixels from the top left.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corner {
    pub at: [f32; 2],
    /// 0 to 1 across the picture.
    pub texel: [f32; 2],
    pub depth: f32,
    /// Multiplied by its opacity.
    pub color: [u8; 4],
}

/// Triangles over the world, in the order they are drawn: each picture with how many corners it takes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub corners: Vec<Corner>,
    pub parts: Vec<(PictureId, u32)>,
}

impl Overlay {
    pub fn clear(&mut self) {
        self.corners.clear();
        self.parts.clear();
    }

    /// A rectangle: its place and size in pixels, and the part of the picture in it (0 to 1).
    pub fn rectangle(
        &mut self,
        picture: PictureId,
        [x, y, w, h]: [f32; 4],
        [s0, t0, s1, t1]: [f32; 4],
        color: [u8; 4],
    ) {
        let corner = |right: bool, down: bool| Corner {
            at: [if right { x + w } else { x }, if down { y + h } else { y }],
            texel: [if right { s1 } else { s0 }, if down { t1 } else { t0 }],
            depth: 0.0,
            color,
        };
        let [a, b, c, d] = [(false, false), (true, false), (true, true), (false, true)]
            .map(|(right, down)| corner(right, down));
        self.corners.extend([a, b, c, a, c, d]);
        match self.parts.last_mut() {
            Some((last, count)) if *last == picture => *count += 6,
            _ => self.parts.push((picture, 6)),
        }
    }
}

/// All that one frame shows.
pub struct Frame<'a> {
    /// `None`: only the overlay, on black.
    pub camera: Option<Camera>,
    pub draws: &'a [Draw],
    pub lights: &'a [Light],
    /// Where each particle is, and its colour in the palette.
    pub particles: &'a [([f32; 3], u8)],
    pub overlay: &'a Overlay,
    /// Below 1 is lighter.
    pub gamma: f32,
    pub contrast: f32,
}
