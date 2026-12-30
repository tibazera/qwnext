//! What is done to the finished picture of the world before the overlay: bloom, FXAA and FSR 1, each a step from one picture
//! to the next.
#![allow(unsafe_code)]

use ash::vk;

use crate::Error;
use crate::gpu::{Gpu, Image, Store};
use crate::pipeline::{HOT, Kind, Pipelines};

/// A quarter of the size down to 1/32.
const LEVELS: usize = 4;
/// How much FXAA softens single bright pixels: more blurs the textures.
const SPOTS: f32 = 0.5;
/// Of the FSR 1, in stops: 0 is the sharpest.
const SHARPNESS: f32 = 0.2;

/// Which of them, and how large.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub bloom: bool,
    pub fxaa: bool,
    /// Only where the target is larger.
    pub fsr: bool,
}

impl Wanted {
    pub fn any(self) -> bool {
        self != Wanted::default()
    }
}

/// `PC` of the shaders.
#[derive(Clone, Copy)]
pub(crate) struct Push {
    pub texel: [f32; 2],
    pub mode: f32,
    pub strength: f32,
}

impl Push {
    pub fn bytes(self) -> Vec<u8> {
        let [x, y] = self.texel;
        [x, y, self.mode, self.strength]
            .map(f32::to_ne_bytes)
            .concat()
    }
}

/// One triangle over a picture.
pub(crate) struct Step {
    pub kind: Kind,
    pub sets: [vk::DescriptorSet; 2],
    /// `None`: the target.
    pub to: Option<Image>,
    pub size: [u32; 2],
    pub push: Push,
    /// Added to what is there.
    pub over: bool,
}

#[derive(Default)]
pub(crate) struct After {
    pub steps: Vec<Step>,
    /// Where the picture is after them, when that is not the target.
    pub left: Option<Image>,
}

struct Shown {
    image: Image,
    set: vk::DescriptorSet,
    size: [u32; 2],
}

fn texel([w, h]: [u32; 2]) -> [f32; 2] {
    [1.0 / w as f32, 1.0 / h as f32]
}

impl After {
    /// `from`: the picture of the world. All that is made goes to `store`.
    pub fn new(
        gpu: &Gpu,
        store: &mut Store,
        p: &Pipelines,
        (from, size): (Image, [u32; 2]),
        (format, target): (vk::Format, [u32; 2]),
        wanted: Wanted,
    ) -> Result<After, Error> {
        use vk::ImageUsageFlags as Usage;
        let world = store.picture_set(gpu, from.view, p.light)?;
        let mut make = |format, size, source: vk::ImageUsageFlags| {
            let usage = Usage::COLOR_ATTACHMENT | Usage::SAMPLED | source;
            let image = store.image(gpu, size, 1, format, usage)?;
            let set = store.picture_set(gpu, image.view, p.light)?;
            Ok(Shown { image, set, size })
        };
        let mut steps = Vec::new();
        let mut glow = world;
        if wanted.bloom {
            // the first is the world itself, which is only read
            let mut levels = vec![Shown {
                image: from,
                set: world,
                size,
            }];
            for i in 0..LEVELS {
                let small = size.map(|n| (n >> (i + 2)).max(1));
                levels.push(make(HOT, small, Usage::empty())?);
            }
            glow = levels[1].set;
            let mut go = |kind, from: &Shown, to: &Shown, [mode, strength]: [f32; 2]| {
                steps.push(Step {
                    kind,
                    sets: [from.set; 2],
                    to: Some(to.image),
                    size: to.size,
                    push: Push {
                        texel: texel(from.size),
                        mode,
                        strength,
                    },
                    over: kind == Kind::Spread,
                });
            };
            for (i, two) in levels.windows(2).enumerate() {
                let mode = if i == 0 { 0.0 } else { 1.0 };
                go(Kind::Shrink, &two[0], &two[1], [mode, 1.0]);
            }
            for two in levels[1..].windows(2).rev() {
                go(Kind::Spread, &two[1], &two[0], [2.0, 0.8]);
            }
        }
        // each of these reads what the one before made; the strength of the bloom comes with the frame
        let all = [
            (wanted.bloom, Kind::Composite, size, [3.0, 0.0]),
            (wanted.fxaa, Kind::Smooth, size, [0.0, SPOTS]),
            (wanted.fsr, Kind::Enlarge, target, [0.0, SHARPNESS]),
            (wanted.fsr, Kind::Enlarge, target, [1.0, SHARPNESS]),
        ];
        let count = all.iter().filter(|a| a.0).count();
        let (mut now, mut left) = (world, Some(from));
        for (i, (_, kind, size, [mode, strength])) in all.into_iter().filter(|a| a.0).enumerate() {
            let other = if kind == Kind::Composite { glow } else { now };
            let sets = [now, other];
            left = None;
            if i + 1 < count || size != target {
                let next = make(format, size, Usage::TRANSFER_SRC)?;
                (now, left) = (next.set, Some(next.image));
            }
            steps.push(Step {
                kind,
                sets,
                to: left,
                size,
                push: Push {
                    texel: texel(size),
                    mode,
                    strength,
                },
                over: false,
            });
        }
        Ok(After { steps, left })
    }
}
