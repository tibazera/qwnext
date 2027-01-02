use super::*;
use qwcore::client::camera::from_picture;
use qwgpu::{Temporal, TemporalFrame};
use std::time::Instant;

pub(super) struct History {
    context: Temporal,
    camera: Pipeline,
    moving: Pipeline,
    motion: Image,
    large: Target,
    sharpen: FilterPass,
    reactive: Option<(Image, Image)>,
    last: Option<(Camera, Instant)>,
    entities: Vec<Entity>,
    index: u32,
    offset: [f32; 2],
}

fn before(seen: &[Entity], i: usize, e: &Entity) -> Option<Entity> {
    let apart = |o: &Entity| {
        if e.thing != o.thing || e.in_hand != o.in_hand {
            return 1e9;
        }
        distance(e.origin, o.origin)
    };
    if let Some(o) = seen.get(i).filter(|o| apart(o) < 16.) {
        return Some(*o);
    }
    let mut best = None;
    let mut nearest = 10000.;
    for o in seen {
        let d = apart(o);
        if d < nearest {
            nearest = d;
            best = Some(*o)
        }
    }
    best
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let mut d = 0.;
    for i in 0..3 {
        d += (a[i] - b[i]) * (a[i] - b[i])
    }
    d
}

fn previous(pc: &mut Push, m: Mat4) {
    for (i, row) in [0, 1, 3].into_iter().enumerate() {
        pc.set(16 + i * 4, [m[row], m[row + 4], m[row + 8], m[row + 12]]);
    }
}

impl History {
    pub(super) fn new(r: &Renderer, size: Size, display: Size, context: Temporal) -> Result<Self> {
        use vk::ImageUsageFlags as U;
        let format = vk::Format::R16G16_SFLOAT;
        let make = |vertex: &[u32], fragment: &[u32], vertices: &[VertexBuffer], test| {
            Pipeline::new(
                &r.gpu,
                &PipelineDesc {
                    vertex,
                    fragment,
                    variant: None,
                    sets: &[&r.texture],
                    push: 128,
                    vertices,
                    colors: &[(format, Blend::Replace)],
                    depth: Some((r.gpu.depth_format(), test)),
                    samples: 1,
                },
            )
        };
        let large = image(&r.gpu, display, LDR, 1, U::STORAGE | U::SAMPLED)?;
        let mut vertices = world_vertices();
        vertices[0].parts.truncate(1);
        Ok(Self {
            context,
            camera: make(
                shader!("post.vert"),
                shader!("motion_camera.frag"),
                &[],
                DepthTest::None,
            )?,
            moving: make(
                shader!("motion.vert"),
                shader!("motion.frag"),
                &vertices,
                DepthTest::Read,
            )?,
            motion: image(&r.gpu, size, format, 1, U::COLOR_ATTACHMENT | U::SAMPLED)?,
            large: Target {
                set: r.bindings(&large, &r.flat)?,
                image: large,
            },
            sharpen: FilterPass::new(r, display, shader!("fsr.frag"))?,
            reactive: None,
            last: None,
            entities: Vec::new(),
            index: 0,
            offset: [0.; 2],
        })
    }

    pub(super) fn reset(&mut self) {
        self.last = None
    }

    pub(super) fn next(&mut self, [w, h]: Size) -> Result<[f32; 2]> {
        self.offset = jitter(self.index, w, self.large.size()[0])?;
        self.index = self.index.wrapping_add(1);
        Ok([
            2. * self.offset[0] / w as f32,
            2. * self.offset[1] / h as f32,
        ])
    }

    pub(super) fn opaque(&mut self, gpu: &Gpu, cmd: &mut Commands, src: &Target) -> Result<()> {
        use vk::ImageUsageFlags as U;
        if self.reactive.is_none() {
            self.reactive = Some((
                image(
                    gpu,
                    src.size(),
                    src.image.desc().format,
                    1,
                    U::TRANSFER_DST | U::SAMPLED,
                )?,
                image(
                    gpu,
                    src.size(),
                    vk::Format::R32_SFLOAT,
                    1,
                    U::STORAGE | U::SAMPLED,
                )?,
            ));
        }
        if let Some((opaque, _)) = &self.reactive {
            cmd.transition(&src.image, Use::ColorTarget, Use::CopySource);
            cmd.discard(opaque, Use::Sampled, Use::CopyTarget);
            cmd.copy_image(&src.image, opaque)?;
            cmd.transition(opaque, Use::CopyTarget, Use::Sampled);
            cmd.transition(&src.image, Use::CopySource, Use::ColorTarget);
        }
        Ok(())
    }

    fn vectors(
        &self,
        cmd: &mut Commands,
        scene: &Scene<'_>,
        depth: &Image,
        set: &Bindings,
        mut then: Camera,
    ) -> Result<()> {
        cmd.discard(&self.motion, Use::Sampled, Use::ColorTarget);
        let mut d = read_pass(cmd, &self.motion, depth)?;
        let view = scene.view;
        let cam = &view.camera;
        let aspect = view.part.width as f32 / view.part.height as f32;
        // Work relative to this eye to avoid subtracting large world coordinates on the GPU.
        for k in 0..3 {
            then.origin[k] -= cam.origin[k]
        }
        let was = view_projection(&then, aspect);
        let mut pc = Push([0; 32]);
        pc.set(28, scene.r.now.jitter);
        previous(&mut pc, mul(&was, &from_picture(cam, aspect)));
        d.pipeline(&self.camera)?;
        d.bind(0, set)?;
        pc.send(&mut d)?;
        d.draw(0, 3, 0..1)?;
        d.pipeline(&self.moving)?;
        for (i, e) in view.entities.iter().enumerate() {
            let Some(mut o) = before(&self.entities, i, e) else {
                continue;
            };
            let same = o.pose == e.pose && o.before == e.before;
            if !e.in_hand
                && same
                && o.lerp == e.lerp
                && o.length == e.length
                && o.origin == e.origin
                && o.angles == e.angles
            {
                continue;
            }
            let alias = matches!(e.thing, Thing::Model(_));
            pc.set(0, mul(&scene.eye, &placed(e, e.angles)));
            for k in 0..3 {
                o.origin[k] -= cam.origin[k]
            }
            previous(&mut pc, mul(&was, &placed(&o, o.angles)));
            let lerp = if alias { e.lerp } else { 1. };
            pc.set(30, [lerp, if alias && same { o.lerp } else { lerp }]);
            pc.send(&mut d)?;
            match e.thing {
                Thing::Brush(part @ 1..) => {
                    let world = &scene.world.world;
                    let Some(range) = world.parts.get(part as usize) else {
                        continue;
                    };
                    scene.map_buffers(&mut d)?;
                    d.cull(Cull::None);
                    for b in &world.batches[range.clone()] {
                        d.draw_indexed(b.first, b.count, 0, 0..1)?
                    }
                }
                Thing::Model(_) if e.alpha >= 1. => {
                    let Some((m, _)) = scene.model(e) else {
                        continue;
                    };
                    if m.sprite {
                        continue;
                    }
                    scene.model_buffers(&mut d, m, e)?;
                    d.cull(BACK);
                    if e.in_hand {
                        d.viewport(view.part, 0., 0.3)?
                    }
                    d.draw_indexed(0, m.count, 0, 0..1)?;
                    if e.in_hand {
                        d.viewport(view.part, 0., 1.)?
                    }
                }
                _ => {}
            }
        }
        drop(d);
        cmd.transition(&self.motion, Use::ColorTarget, Use::Sampled);
        cmd.transition(depth, Use::DepthRead, Use::Sampled);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        cmd: &mut Commands,
        r: &Renderer,
        view: &View<'_>,
        color: &Image,
        z: &Image,
        set: &Bindings,
        fx: Option<&Image>,
    ) -> Result<&Image> {
        let now = Instant::now();
        let cam = view.camera;
        let (mut then, at) = self.last.unwrap_or((cam, now));
        let reset = self.last.is_none() || distance(cam.origin, then.origin) > 10000.;
        if reset {
            then = cam;
            self.entities.clear();
            self.entities.extend_from_slice(view.entities)
        }
        let scene = r
            .scene(view)
            .ok_or(Error::Invalid("motion without a world"))?;
        self.vectors(cmd, &scene, z, set, then)?;
        cmd.discard(&self.large.image, Use::Sampled, Use::ComputeTarget);
        let effects = match (fx, &self.reactive) {
            (Some(blended), Some((opaque, mask))) => {
                cmd.discard(mask, Use::Sampled, Use::ComputeTarget);
                Some([opaque, blended, mask])
            }
            _ => None,
        };
        let fov_y = 2.
            * ((cam.fov_x * std::f32::consts::PI / 360.).tan() * view.part.height as f32
                / view.part.width as f32)
                .atan();
        self.context.record(
            cmd,
            &TemporalFrame {
                color,
                depth: z,
                motion: &self.motion,
                effects,
                output: &self.large.image,
                jitter: self.offset,
                milliseconds: ((now - at).as_secs_f32() * 1000.).clamp(0.05, 200.),
                reach: cam.reach,
                fov_y,
                reset,
            },
        )?;
        self.last = Some((cam, now));
        self.entities.clear();
        self.entities.extend_from_slice(view.entities);
        cmd.transition(z, Use::Sampled, Use::DepthTarget);
        cmd.transition(&self.large.image, Use::ComputeTarget, Use::Sampled);
        triangle(
            cmd,
            &self.sharpen.pipe,
            &self.large,
            None,
            &self.sharpen.out,
            1.,
            0.4,
        )?;
        cmd.transition(&self.sharpen.out.image, Use::Sampled, Use::ColorTarget);
        Ok(&self.sharpen.out.image)
    }
}
