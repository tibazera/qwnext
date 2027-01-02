//! What the pages are made of, apart from who lays them out and who draws them.

pub mod minimap;
pub mod netgraph;
pub mod tint;
pub mod words;

use crate::world::Picture;

/// A corner: pixels, color already multiplied by its opacity, place in the picture.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub color: [u8; 4],
    pub uv: [f32; 2],
    /// 0 near to 1 far.
    pub z: f32,
}

/// Some triangles of an [`Overlay`] with one picture.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub first: u32,
    pub count: u32,
    /// 0 = plain white.
    pub picture: u32,
    pub shift: [f32; 2],
    /// Nothing is drawn outside `clip`, if not 0.
    pub cut: i32,
    /// x, y, width, height.
    pub clip: [i32; 4],
    /// Kind (0 picture, 1 linear, 2 radial, 3 conic gradient), repeating, first stop, from it to the last. Of a picture, the
    /// second is how much of it is missing.
    pub mode: [f32; 4],
    /// Linear: from where, and how far. Radial: middle and radii. Conic: middle and angle.
    pub geo: [f32; 4],
}

impl Default for Draw {
    fn default() -> Self {
        Self {
            first: 0,
            count: 0,
            picture: 0,
            shift: [0.0; 2],
            cut: 0,
            clip: [0; 4],
            mode: [0.0, 0.0, 0.0, 1.0],
            geo: [0.0; 4],
        }
    }
}

/// Everything flat that goes over a frame, from back to front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub draws: Vec<Draw>,
}

impl Overlay {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
    }

    /// Puts another one over this.
    pub fn append(&mut self, other: &Self) {
        let (vertex, index) = (self.vertices.len() as u32, self.indices.len() as u32);
        self.vertices.extend_from_slice(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|i| i + vertex));
        self.draws.extend(other.draws.iter().map(|d| Draw {
            first: d.first + index,
            ..*d
        }));
    }
}

/// What who draws must do with the pictures before the next [`Overlay`] that names them.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureChange {
    /// Its color is already multiplied by its opacity. `tiles`: drawn again and again.
    New {
        id: u32,
        picture: Picture,
        tiles: bool,
    },
    Gone(u32),
}

/// Multiplies the color by the opacity, as [`Overlay`] wants its pictures.
pub fn premultiply(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
}
