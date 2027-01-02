//! Vulkan 1.3 for the client: the card, memory, pictures, pipelines, the recording of commands and the window's images.
//! Matches the resource half of `src/render/renderer.cpp`; what is drawn belongs to the renderer above it.
//!
//! This crate is where `unsafe` lives, so that the renderer needs none. What holds everywhere:
//! - Everything made here keeps the device alive, and is destroyed only when no recording begun before its drop is still
//!   open or on the card. So a resource may be dropped right after the command that uses it was recorded.
//! - All submissions go to one queue, one thread at a time, in the order of `Commands::submit`.
//! - A card that stops answering, or refuses a submission, is never used again: what it may still read is left to the end
//!   of the process.
//!
//! What the types do not hold: shaders and the numbers in index buffers are ours, never a server's, and are trusted; the
//! uses given to `Commands::transition` must be true (the validation layers check both; the tests run with them).

mod commands;
mod device;
mod memory;
mod pipeline;
mod resource;
mod temporal;
pub use temporal::{Temporal, TemporalFrame};
mod upload;
mod window;

pub use ash::vk;
pub use commands::{Color, Commands, Cull, Depth, Drawing, Load, Pass, Rect, Use};
pub use device::{Gpu, GpuOptions, Ticket, has_extension, has_layer};
pub use memory::Life;
pub use pipeline::{
    Binding, Bindings, Blend, ComputePipeline, DepthTest, Pipeline, PipelineDesc, SetLayout, Slot,
    VertexBuffer,
};
pub use resource::{Buffer, HostBuffer, Image, ImageDesc, Sampler, SamplerDesc, Shape, full_mips};
pub use upload::Uploads;
pub use window::{Frame, Pace, Window, headless_surface};

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A call of Vulkan that failed.
    Vulkan(&'static str, vk::Result),
    /// The computer has no Vulkan at all.
    NoVulkan(String),
    /// No card with Vulkan 1.3; the cards seen, with their version.
    NoCard(String),
    /// The card gave no answer for 10 s, now or before.
    Stalled,
    /// A request that makes no sense, found before it reached the driver.
    Invalid(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vulkan(call, result) => write!(f, "{call} returned {result:?}"),
            Self::NoVulkan(why) => write!(f, "Vulkan is not installed: {why}"),
            Self::NoCard(seen) => write!(
                f,
                "QWNext needs a graphics card and driver with Vulkan 1.3. Update the video driver first.{seen}"
            ),
            Self::Stalled => write!(f, "the graphics card stopped answering for 10 s"),
            Self::Invalid(what) => write!(f, "invalid use of the graphics card: {what}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Names the call in the error.
trait Named<T> {
    fn named(self, call: &'static str) -> Result<T>;
}

impl<T> Named<T> for std::result::Result<T, vk::Result> {
    fn named(self, call: &'static str) -> Result<T> {
        self.map_err(|r| Error::Vulkan(call, r))
    }
}

/// A lock whose holder cannot leave it half done: every section here is a few assignments.
fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
