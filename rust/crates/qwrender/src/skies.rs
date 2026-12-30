//! What the two other skies are made of: the noise of the clouds, and a cube of six pictures.

use std::thread::JoinHandle;

use ash::vk;
use qwcore::world::sky::{NOISE, noise};

use crate::Error;
use crate::gpu::{Gpu, Store, Uploads, write_picture};
use crate::pipeline::Pipelines;

/// Six pictures of one size, square, four bytes a pixel: +x, -x, +y, -y, +z and -z.
pub struct Box6 {
    pub side: u32,
    pub faces: [Vec<u8>; 6],
}

#[derive(Default)]
pub(crate) struct Skies {
    /// Of the noise: it takes a moment, so a thread makes it.
    making: Option<JoinHandle<Vec<u8>>>,
    clouds: Option<(vk::DescriptorSet, vk::ImageView)>,
    store: Store,
    boxed: Option<(vk::DescriptorSet, vk::ImageView)>,
    box_store: Store,
}

impl Skies {
    /// Begins or goes on with the clouds. `now`: waits for them.
    pub fn need_clouds(
        &mut self,
        gpu: &Gpu,
        p: &Pipelines,
        uploads: &mut Uploads,
        now: bool,
    ) -> Result<(), Error> {
        if self.clouds.is_some() {
            return Ok(());
        }
        let job = self
            .making
            .take()
            .unwrap_or_else(|| std::thread::spawn(noise));
        if !now && !job.is_finished() {
            self.making = Some(job);
            return Ok(());
        }
        // it only computes: there is nothing in it that fails
        let Ok(bytes) = job.join() else {
            return Ok(());
        };
        let side = NOISE as u32;
        let image = self.store.solid(gpu, side)?;
        uploads.solid(image, side, &bytes);
        let set = self.store.picture_set(gpu, image.view, p.repeat)?;
        self.clouds = Some((set, image.view));
        Ok(())
    }

    /// Another sky, or none. One whose faces are not of their size is none.
    pub fn set_box(
        &mut self,
        gpu: &Gpu,
        p: &Pipelines,
        uploads: &mut Uploads,
        sky: Option<Box6>,
        levels: impl Fn([u32; 2], Vec<u8>) -> Vec<Vec<u8>>,
    ) -> Result<(), Error> {
        if self.boxed.take().is_some() {
            // the last one may still be on its way there, or on the screen
            uploads.flush(gpu)?;
            gpu.wait();
            self.box_store.destroy(gpu);
        }
        let Some(sky) = sky else { return Ok(()) };
        let side = sky.side;
        let size = side as usize * side as usize * 4;
        if side == 0 || side > gpu.longest || sky.faces.iter().any(|f| f.len() != size) {
            return Ok(());
        }
        let faces = sky.faces.map(|f| levels([side; 2], f));
        let image = self.box_store.cube(gpu, side, faces[0].len() as u32)?;
        uploads.cube(image, side, &faces);
        let set = self.box_store.picture_set(gpu, image.view, p.light)?;
        self.boxed = Some((set, image.view));
        Ok(())
    }

    pub fn clouds(&self) -> Option<vk::DescriptorSet> {
        self.clouds.map(|c| c.0)
    }

    pub fn boxed(&self) -> Option<vk::DescriptorSet> {
        self.boxed.map(|b| b.0)
    }

    /// The samplers are others now; the GPU is done with the sets.
    pub fn restyle(&self, gpu: &Gpu, p: &Pipelines) {
        for (of, sampler) in [(self.clouds, p.repeat), (self.boxed, p.light)] {
            if let Some((set, view)) = of {
                write_picture(gpu, set, view, sampler);
            }
        }
    }

    /// The GPU must be done with them.
    pub fn destroy(&mut self, gpu: &Gpu) {
        self.store.destroy(gpu);
        self.box_store.destroy(gpu);
    }
}
