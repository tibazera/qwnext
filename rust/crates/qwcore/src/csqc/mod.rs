//! The client-side game of a server: a QuakeC module (`csprogs.dat`) that runs here. See `docs/modulos/csqc.md`.

pub mod builtins;
pub mod module;
pub mod vm;

pub use module::{Module, Outside};
pub use vm::{Fault, Vm};

#[cfg(test)]
pub(crate) mod tests;
