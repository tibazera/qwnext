//! QuakeWorld protocol 28 and its extensions, as `src/proto/` in C++. What each field means: `docs/modulos/proto.md`.
//!
//! Text from the wire stays as bytes: Quake's character set is not UTF-8. [`text`] turns it into something to show.

pub mod checksum;
mod chktbl;
pub mod consts;
pub mod info;
pub mod msg;
mod scan;
pub mod svc;
pub mod text;
