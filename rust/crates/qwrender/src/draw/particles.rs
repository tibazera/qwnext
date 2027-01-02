use super::post::EffectsFrame;
use super::*;
use qwcore::client::{camera::angle_vectors, particles::Particle};
use qwcore::world::picture::palette_to_rgba;

const MAX: usize = 32768;

pub(super) struct Ring {
    pipe: Pipeline,
    buffer: HostBuffer,
    dies: Vec<f32>,
    held: [u64; FRAMES],
    head: u64,
    tail: u64,
    clock: f32,
}

impl Ring {
    pub(super) fn new(r: &Renderer, format: vk::Format) -> Result<Self> {
        let four = vk::Format::R32G32B32A32_SFLOAT;
        let rgba = vk::Format::R8G8B8A8_UNORM;
        let pipe = Pipeline::new(
            &r.gpu,
            &PipelineDesc {
                vertex: shader!("fx.vert"),
                fragment: shader!("fx.frag"),
                variant: None,
                sets: &[&r.texture],
                push: 128,
                vertices: &[VertexBuffer {
                    stride: 64,
                    per_instance: true,
                    parts: vec![
                        (0, four, 0),
                        (1, four, 16),
                        (2, four, 32),
                        (3, rgba, 48),
                        (4, rgba, 52),
                        (5, vk::Format::R32G32_SFLOAT, 56),
                    ],
                }],
                colors: &[(format, Blend::Over)],
                depth: Some((r.gpu.depth_format(), DepthTest::Read)),
                samples: 1,
            },
        )?;
        Ok(Self {
            pipe,
            buffer: HostBuffer::new(&r.gpu, MAX as u64 * 64, vk::BufferUsageFlags::VERTEX_BUFFER)?,
            dies: vec![0.; MAX],
            held: [u64::MAX; FRAMES],
            head: 0,
            tail: 0,
            clock: 0.,
        })
    }

    pub(super) fn update(&mut self, slot: usize, fx: &EffectsFrame<'_>) -> Result<bool> {
        self.clock = fx.clock;
        if fx.clear {
            self.tail = self.head
        }
        let at = |i: u64| i as usize % MAX;
        while self.tail < self.head && self.dies[at(self.tail)] <= fx.clock {
            self.tail += 1
        }
        self.held[slot] = u64::MAX;
        let held = self.held.into_iter().fold(self.tail, u64::min);
        for p in fx.new {
            if self.head - held >= MAX as u64 {
                break;
            }
            let i = at(self.head);
            self.buffer.write(i as u64 * 64, &p.to_ne_bytes())?;
            self.dies[i] = p.born + p.life;
            self.head = self
                .head
                .checked_add(1)
                .ok_or(Error::Invalid("particle counter"))?;
        }
        if self.head == self.tail {
            return Ok(false);
        }
        self.held[slot] = self.tail;
        Ok(true)
    }

    pub(super) fn draw(
        &self,
        d: &mut Drawing<'_>,
        depth: &Bindings,
        look: &Look,
        view: &View<'_>,
        eye: Mat4,
    ) -> Result<()> {
        let c = &view.camera;
        let [_, right, up] = angle_vectors(c.angles);
        let mut pc = Push([0; 32]);
        pc.set(0, eye);
        pc.set(16, right);
        pc.set(19, [self.clock]);
        pc.set(20, up);
        pc.set(23, [f32::from(c.wet)]);
        pc.set(24, c.origin);
        let z = c.reach;
        let boost = 1. + 0.7 * (look.bloom / 0.55).clamp(0., 1.);
        let pixel = (c.fov_x * std::f32::consts::PI / 360.).tan() / view.part.width as f32;
        let through = if look.water > 0. && look.water < 1. && !look.fast_liquids {
            1. - look.water
        } else {
            1.
        };
        pc.set(
            27,
            [z / (z - 4.), -4. * z / (z - 4.), boost, pixel, through],
        );
        set(d, &self.pipe, DepthTest::Read)?;
        d.bind(0, depth)?;
        d.vertices(0, &self.buffer, 0)?;
        pc.send(d)?;
        let first = (self.tail % MAX as u64) as u32;
        let n = (self.head - self.tail) as u32;
        let part = n.min(MAX as u32 - first);
        d.draw(0, 6, first..first + part)?;
        d.draw(0, 6, 0..n - part)
    }
}

pub(super) struct Classic {
    palette: [u8; 768],
    colors: Bindings,
    vertices: [Option<HostBuffer>; FRAMES],
    bytes: Vec<u8>,
}

impl Classic {
    pub(super) fn prepare(
        old: &mut Option<Self>,
        r: &Renderer,
        views: &[View<'_>],
        particles: &[Particle],
    ) -> Result<()> {
        let Some(w) = &r.world else { return Ok(()) };
        let palette = w.world.palette;
        if old.as_ref().is_none_or(|o| o.palette != palette) {
            let image = Image::new(&r.gpu, &ImageDesc::flat(256, 1, vk::Format::R8G8B8A8_UNORM))?;
            let mut up = Uploads::new(&r.gpu);
            up.image(
                &image,
                &palette_to_rgba(&std::array::from_fn::<_, 256, _>(|i| i as u8), &palette),
            )?;
            up.send()?;
            *old = Some(Self {
                palette,
                colors: r.bindings(&image, &r.flat)?,
                vertices: Default::default(),
                bytes: Vec::new(),
            });
        }
        let Some(this) = old else { return Ok(()) };
        this.bytes.clear();
        for view in views {
            let cam = &view.camera;
            let [f, right, up] = angle_vectors(cam.angles);
            for p in particles {
                let mut distance = 0.;
                for (i, v) in f.into_iter().enumerate() {
                    distance += (p.org[i] - cam.origin[i]) * v
                }
                let s = 0.75
                    * if distance < 20. {
                        1.
                    } else {
                        1. + distance * 0.004
                    };
                for (x, y) in [
                    (-1., -1.),
                    (1., -1.),
                    (1., 1.),
                    (-1., -1.),
                    (1., 1.),
                    (-1., 1.),
                ] {
                    let pos = std::array::from_fn(|k| p.org[k] + (right[k] * x + up[k] * y) * s);
                    crate::stage::put(&mut this.bytes, pos, [p.color as f32 + 0.5, 0.5], [0.; 2]);
                }
            }
        }
        let size = this.bytes.len() as u64;
        let b = &mut this.vertices[r.now.slot];
        if b.as_ref().is_none_or(|v| v.size() < size) {
            *b = Some(HostBuffer::new(
                &r.gpu,
                size.max(65536),
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?);
        }
        if let Some(v) = b {
            v.write(0, &this.bytes)?
        }
        Ok(())
    }

    pub(super) fn draw(
        &self,
        d: &mut Drawing<'_>,
        s: &Scene<'_>,
        index: usize,
        count: usize,
        read: bool,
    ) -> Result<()> {
        let Some(buf) = &self.vertices[s.r.now.slot] else {
            return Ok(());
        };
        if read {
            set(d, &s.p.water, DepthTest::Read)?
        } else {
            set(d, &s.p.plain, DepthTest::Write)?
        }
        d.cull(Cull::None);
        d.bind(0, &self.colors)?;
        d.bind(1, &s.world.lightmap)?;
        d.bind(2, s.uniforms)?;
        both(d, buf, 0, 0)?;
        let mut pc = Push([0; 32]);
        pc.set(0, s.eye);
        pc.set(Push::SIZE, [256., 1.]);
        pc.set(Push::AMBIENT, [1.]);
        pc.send(d)?;
        d.draw((index * count * 6) as u32, (count * 6) as u32, 0..1)
    }
}
