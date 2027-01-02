//! On the way to the card: buffers and pictures, from any thread.

use crate::commands::{Commands, Use};
use crate::device::{Gpu, Ticket};
use crate::resource::{Buffer, HostBuffer, Image, ImageDesc, block, level_size};
use crate::{Error, Result, vk};

/// Gathers copies and sends them together. Each thread has its own. What was given is ready for every submission after
/// [`Uploads::send`], in the order of the queue: nobody needs to wait for the ticket.
pub struct Uploads {
    gpu: Gpu,
    commands: Option<Commands>,
}

impl Uploads {
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            gpu: gpu.clone(),
            commands: None,
        }
    }

    /// A copy of the bytes that the card can read. It may be dropped as soon as its copy is recorded.
    fn staged(&self, bytes: &[u8]) -> Result<HostBuffer> {
        let mut staging =
            HostBuffer::new(&self.gpu, bytes.len() as u64, vk::BufferUsageFlags::empty())?;
        staging.write(0, bytes)?;
        Ok(staging)
    }

    fn commands(&mut self) -> Result<&mut Commands> {
        if self.commands.is_none() {
            self.commands = Some(Commands::new(&self.gpu)?);
        }
        self.commands
            .as_mut()
            .ok_or(Error::Invalid("nothing to record with"))
    }

    pub fn buffer(&mut self, to: &Buffer, at: u64, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let staging = self.staged(bytes)?;
        let len = bytes.len() as u64;
        self.commands()?.copy_buffer(&staging, 0, to, at, len)
    }

    /// Fills a new picture, for shaders to read. The bytes are all its levels, largest first, or only the first: the card
    /// then makes the others, which needs `TRANSFER_SRC` and a format of plain pixels.
    pub fn image(&mut self, to: &Image, bytes: &[u8]) -> Result<()> {
        let desc = *to.desc();
        let all = sizes(&desc)?;
        let given = bytes.len() as u64;
        let made = given != all.iter().sum::<u64>();
        if made && given != all[0] {
            return Err(Error::Invalid("bytes of a picture"));
        }
        let compressed = block(desc.format).is_some_and(|(_, side)| side > 1);
        if made && (compressed || !desc.usage.contains(vk::ImageUsageFlags::TRANSFER_SRC)) {
            return Err(Error::Invalid("levels of a picture missing"));
        }
        let staging = self.staged(bytes)?;
        let commands = self.commands()?;
        commands.discard(to, Use::Nothing, Use::CopyTarget);
        let mut at = 0;
        for (mip, size) in (0..).zip(all.iter().take(if made { 1 } else { all.len() })) {
            commands.copy_to_image(&staging, at, to, mip, None)?;
            at += size;
        }
        if made {
            commands.make_mips(to);
        } else {
            commands.transition(to, Use::CopyTarget, Use::Sampled);
        }
        Ok(())
    }

    /// None: there was nothing to send.
    pub fn send(&mut self) -> Result<Option<Ticket>> {
        let Some(mut commands) = self.commands.take() else {
            return Ok(None);
        };
        commands.copies_end();
        commands.submit().map(Some)
    }
}

fn sizes(desc: &ImageDesc) -> Result<Vec<u64>> {
    (0..desc.mips)
        .map(|mip| level_size(desc, mip).ok_or(Error::Invalid("format of a picture")))
        .collect()
}
