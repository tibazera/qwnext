//! The bundled AMD SDK. Without the Vulkan SDK at build time the caller falls back to spatial scaling.
#![allow(unsafe_code)]
use crate::{Commands, Error, Gpu, Image, Result};

pub struct TemporalFrame<'a> {
    pub color: &'a Image,
    pub depth: &'a Image,
    pub motion: &'a Image,
    /// Opaque, blended and the mask to write.
    pub effects: Option<[&'a Image; 3]>,
    pub output: &'a Image,
    pub jitter: [f32; 2],
    pub milliseconds: f32,
    pub reach: f32,
    pub fov_y: f32,
    pub reset: bool,
}

#[cfg(not(fsr2))]
pub enum Temporal {}
#[cfg(not(fsr2))]
impl Temporal {
    pub fn new(_: &Gpu, _: [u32; 2], _: [u32; 2]) -> Option<Self> {
        None
    }
    pub fn record(&mut self, _: &mut Commands, _: &TemporalFrame<'_>) -> Result<()> {
        Err(Error::Invalid("FSR 2 unavailable"))
    }
}

#[cfg(fsr2)]
pub use native::Temporal;

#[cfg(fsr2)]
mod native {
    use super::*;
    use crate::{device::Garbage, vk};
    use std::{ffi::c_void, sync::Arc};

    #[derive(Default)]
    #[repr(C)]
    struct Picture {
        image: vk::Image,
        view: vk::ImageView,
        w: u32,
        h: u32,
        format: vk::Format,
    }

    #[repr(C)]
    struct Frame {
        color: Picture,
        depth: Picture,
        motion: Picture,
        effects: [Picture; 3],
        output: Picture,
        jitter: [f32; 2],
        milliseconds: f32,
        near: f32,
        far: f32,
        fov_y: f32,
        reset: bool,
    }

    unsafe extern "C" {
        fn qw_temporal(
            pd: vk::PhysicalDevice,
            device: vk::Device,
            w: u32,
            h: u32,
            dw: u32,
            dh: u32,
        ) -> *mut c_void;
        fn qw_accumulate(context: *mut c_void, cmd: vk::CommandBuffer, frame: &Frame) -> bool;
        pub(crate) fn qw_destroy_temporal(context: *mut c_void);
    }

    pub struct Temporal {
        gpu: Gpu,
        handle: usize,
        size: [u32; 2],
        display: [u32; 2],
    }

    impl Temporal {
        pub fn new(gpu: &Gpu, [w, h]: [u32; 2], [dw, dh]: [u32; 2]) -> Option<Self> {
            // The luminance pyramid starts at half size and the shader writes mip 5.
            if w.min(h) < 2
                || w.max(h) < 64
                || w > dw
                || h > dh
                || dw.max(dh) > gpu.0.limits.max_image_dimension2_d
            {
                return None;
            }
            // SAFETY: the device belongs to this physical device and stays alive through retirement.
            let handle = unsafe { qw_temporal(gpu.0.physical, gpu.0.raw.handle(), w, h, dw, dh) };
            if handle.is_null() {
                return None;
            }
            Some(Self {
                gpu: gpu.clone(),
                handle: handle as usize,
                size: [w, h],
                display: [dw, dh],
            })
        }

        /// Inputs sampled, output and optional mask in ComputeTarget. Submit frames in order.
        pub fn record(&mut self, cmd: &mut Commands, f: &TemporalFrame<'_>) -> Result<()> {
            if !Arc::ptr_eq(&cmd.gpu.0, &self.gpu.0) {
                return Err(Error::Invalid("temporal device"));
            }
            let pic = |p: &Image, size, format, usage| -> Result<Picture> {
                let d = p.desc();
                if !Arc::ptr_eq(&p.0.view.gpu, &self.gpu.0)
                    || [d.width, d.height] != size
                    || d.samples != 1
                    || d.mips != 1
                    || d.format != format
                    || !d.usage.contains(usage)
                {
                    return Err(Error::Invalid("temporal picture"));
                }
                Ok(Picture {
                    image: p.0.raw,
                    view: p.0.view.raw,
                    w: d.width,
                    h: d.height,
                    format: d.format,
                })
            };
            use vk::ImageUsageFlags as U;
            let read = |p: &Image, format| pic(p, self.size, format, U::SAMPLED);
            let rgba = vk::Format::R8G8B8A8_UNORM;
            let effects = if let Some([a, b, c]) = f.effects {
                [
                    read(a, a.desc().format)?,
                    read(b, a.desc().format)?,
                    pic(
                        c,
                        self.size,
                        vk::Format::R32_SFLOAT,
                        U::STORAGE | U::SAMPLED,
                    )?,
                ]
            } else {
                Default::default()
            };
            let frame = Frame {
                color: read(f.color, rgba)?,
                depth: read(f.depth, self.gpu.depth_format())?,
                motion: read(f.motion, vk::Format::R16G16_SFLOAT)?,
                effects,
                output: pic(f.output, self.display, rgba, U::STORAGE)?,
                jitter: f.jitter,
                milliseconds: f.milliseconds,
                near: 4.,
                far: f.reach,
                fov_y: f.fov_y,
                reset: f.reset,
            };
            // SAFETY: Frame matches Temporal::Frame. The exclusive recording and its pictures outlive this call.
            if unsafe { qw_accumulate(self.handle as *mut c_void, cmd.cmd, &frame) } {
                Ok(())
            } else {
                Err(Error::Invalid("FSR 2 dispatch"))
            }
        }
    }

    impl Drop for Temporal {
        fn drop(&mut self) {
            self.gpu.0.retire(Garbage::Temporal(self.handle))
        }
    }
}
#[cfg(fsr2)]
pub(crate) use native::qw_destroy_temporal;
