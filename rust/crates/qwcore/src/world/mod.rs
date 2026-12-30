//! The map: what is drawn, what stops a player, and how a player moves in it.

pub mod bsp;
pub mod collision;
pub mod extras;
pub mod image;
pub mod lightmap;
mod lumps;
pub mod made;
pub mod mdl;
pub mod pmove;
pub mod sky;
pub mod texture;

pub use lumps::{BadMap, Checksums, checksums, client_checksum, is_valid};

/// A point or a direction.
pub type Vec3 = [f32; 3];

pub(crate) fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// C++'s `std::min`, which is not `f32::min` for a NaN or for the two zeros: the movement must be the same to the last bit.
fn least(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// C++'s `std::max`: see [`least`].
fn most(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}
