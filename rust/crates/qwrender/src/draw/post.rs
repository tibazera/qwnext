mod motion;
use super::*;
use qwcore::client::camera::{Kind, SplitLook, part_fov, view_part};
use qwcore::client::effects::FxParticle;
use qwcore::client::particles::Particle;
use qwgpu::{Color, Depth, Load, Pass};

const LDR: vk::Format = vk::Format::R8G8B8A8_UNORM;
const HDR: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
type Size = [u32; 2];

#[derive(Clone, Copy)]
pub struct Post {
    pub scale: i32,
    pub fsr: i32,
    pub fxaa: bool,
    pub keep_color: bool,
    pub samples: u32,
}

impl Default for Post {
    fn default() -> Self {
        Self {
            scale: 100,
            fsr: 1,
            fxaa: false,
            keep_color: false,
            samples: 1,
        }
    }
}

impl Post {
    pub fn size(&self, display: Size) -> Size {
        display.map(|v| {
            (u64::from(v) * self.scale.clamp(25, 200) as u64 / 100).clamp(1, u32::MAX as u64) as u32
        })
    }
}

pub fn jitter(index: u32, width: u32, display: u32) -> Result<[f32; 2]> {
    if width == 0 || display < width {
        return Err(Error::Invalid("temporal resolution"));
    }
    let ratio = display as f32 / width as f32;
    let phases = (8.0 * ratio.powi(2)) as u32;
    Ok([2, 3].map(|base| {
        let mut i = index % phases + 1;
        let (mut weight, mut sum) = (1.0, 0.0);
        while i != 0 {
            weight /= base as f32;
            sum += weight * (i % base) as f32;
            i /= base;
        }
        sum - 0.5
    }))
}

struct Target {
    image: Image,
    set: Bindings,
}

fn image(
    gpu: &Gpu,
    [width, height]: Size,
    format: vk::Format,
    samples: u32,
    usage: vk::ImageUsageFlags,
) -> Result<Image> {
    Image::new(
        gpu,
        &ImageDesc {
            samples,
            usage,
            ..ImageDesc::flat(width, height, format)
        },
    )
}

impl Target {
    fn new(r: &Renderer, size: Size, format: vk::Format) -> Result<Self> {
        use vk::ImageUsageFlags as U;
        let image = image(
            &r.gpu,
            size,
            format,
            1,
            U::COLOR_ATTACHMENT | U::SAMPLED | U::TRANSFER_SRC | U::TRANSFER_DST,
        )?;
        Ok(Self {
            set: r.bindings(&image, &r.flat)?,
            image,
        })
    }

    fn size(&self) -> Size {
        let d = self.image.desc();
        [d.width, d.height]
    }
}

fn color(image: &Image, load: Load<[f32; 4]>) -> Color<'_> {
    Color {
        image,
        load,
        resolve: None,
        keep: true,
    }
}

struct FilterPass {
    pipe: Pipeline,
    out: Target,
}

fn filter(r: &Renderer, code: &[u32], format: vk::Format, blend: Blend) -> Result<Pipeline> {
    Pipeline::new(
        &r.gpu,
        &PipelineDesc {
            vertex: shader!("post.vert"),
            fragment: code,
            variant: None,
            sets: &[&r.texture, &r.texture],
            push: 16,
            vertices: &[],
            colors: &[(format, blend)],
            depth: None,
            samples: 1,
        },
    )
}

impl FilterPass {
    fn new(r: &Renderer, size: Size, code: &[u32]) -> Result<Self> {
        Ok(Self {
            pipe: filter(r, code, LDR, Blend::Replace)?,
            out: Target::new(r, size, LDR)?,
        })
    }
}

fn triangle(
    cmd: &mut Commands,
    pipe: &Pipeline,
    src: &Target,
    second: Option<&Target>,
    dst: &Target,
    mode: f32,
    strength: f32,
) -> Result<()> {
    let load = if mode == 2. {
        cmd.transition(&dst.image, Use::Sampled, Use::ColorTarget);
        Load::Keep
    } else {
        cmd.discard(&dst.image, Use::Sampled, Use::ColorTarget);
        Load::Discard
    };
    let mut d = cmd.draw(&Pass {
        colors: &[color(&dst.image, load)],
        depth: None,
    })?;
    d.pipeline(pipe)?;
    d.bind(0, &src.set)?;
    d.bind(1, &second.unwrap_or(src).set)?;
    let [w, h] = if dst.size() != src.size() && dst.image.desc().format == LDR && strength == 0. {
        dst.size()
    } else {
        src.size()
    };
    d.push(
        [1. / w as f32, 1. / h as f32, mode, strength]
            .map(f32::to_le_bytes)
            .as_flattened(),
    )?;
    d.draw(0, 3, 0..1)?;
    drop(d);
    cmd.transition(&dst.image, Use::ColorTarget, Use::Sampled);
    Ok(())
}

struct Bloom {
    down: Pipeline,
    up: Pipeline,
    levels: Vec<Target>,
    composite: FilterPass,
}

impl Bloom {
    fn new(r: &Renderer, size: Size) -> Result<Self> {
        let code = shader!("post.frag");
        let levels = (2..=5)
            .map(|i| Target::new(r, size.map(|v| (v >> i).max(1)), HDR))
            .collect::<Result<_>>()?;
        Ok(Self {
            down: filter(r, code, HDR, Blend::Replace)?,
            up: filter(r, code, HDR, Blend::Add)?,
            levels,
            composite: FilterPass::new(r, size, code)?,
        })
    }

    fn draw(&self, cmd: &mut Commands, src: &Target, strength: f32, keep: bool) -> Result<()> {
        let mut prev = src;
        for (i, dst) in self.levels.iter().enumerate() {
            triangle(cmd, &self.down, prev, None, dst, f32::from(i != 0), 1.)?;
            prev = dst;
        }
        for pair in self.levels.windows(2).rev() {
            triangle(cmd, &self.up, &pair[1], None, &pair[0], 2., 0.8)?;
        }
        triangle(
            cmd,
            &self.composite.pipe,
            src,
            self.levels.first(),
            &self.composite.out,
            if keep { 4. } else { 3. },
            strength * 1.14,
        )
    }
}

/// One camera and the entities visible to it. The first is the main view.
pub struct CameraView<'a> {
    pub camera: Camera,
    pub entities: &'a [Entity],
}

#[derive(Default)]
pub struct EffectsFrame<'a> {
    pub classic: &'a [Particle],
    /// Only the new instances returned by Effects::take.
    pub new: &'a [FxParticle],
    pub clear: bool,
    pub clock: f32,
}

pub struct Screen {
    display: Size,
    history: Option<motion::History>,
    failed: bool,
    size: Size,
    post: Post,
    scene: Target,
    depth: Image,
    ms: Option<(Image, Image)>,
    bloom: Option<Bloom>,
    fxaa: Option<FilterPass>,
    fsr: Option<[FilterPass; 2]>,
    scaled: Option<Image>,
    water: Option<(Pipeline, Target)>,
    depth_set: Option<Bindings>,
    fx: Option<super::particles::Ring>,
    classic: Option<super::particles::Classic>,
}

impl Renderer {
    /// Recreate on a change of output size, post settings or bloom switch.
    pub fn screen(&self, display: Size, mut post: Post, bloom: bool) -> Result<Screen> {
        use vk::ImageUsageFlags as U;
        if display.contains(&0) {
            return Err(Error::Invalid("empty display"));
        }
        let size = post.size(display);
        let format = if bloom { HDR } else { LDR };
        let depth = self.gpu.depth_format();
        let z = U::DEPTH_STENCIL_ATTACHMENT;
        post.samples = self.gpu.samples(post.samples);
        let ms = if post.samples > 1 {
            Some((
                image(&self.gpu, size, format, post.samples, U::COLOR_ATTACHMENT)?,
                image(&self.gpu, size, depth, post.samples, z)?,
            ))
        } else {
            None
        };
        let fsr = if post.fsr > 0 && (size[0] < display[0] || size[1] < display[1]) {
            let code = shader!("fsr.frag");
            Some([
                FilterPass::new(self, display, code)?,
                FilterPass::new(self, display, code)?,
            ])
        } else {
            None
        };
        let scaled = if fsr.is_none() && size != display {
            Some(image(
                &self.gpu,
                display,
                LDR,
                1,
                U::COLOR_ATTACHMENT | U::TRANSFER_SRC | U::TRANSFER_DST,
            )?)
        } else {
            None
        };
        Ok(Screen {
            display,
            history: None,
            failed: false,
            size,
            post,
            scene: Target::new(self, size, format)?,
            depth: image(&self.gpu, size, depth, 1, z | U::SAMPLED)?,
            ms,
            bloom: bloom.then(|| Bloom::new(self, size)).transpose()?,
            fxaa: post
                .fxaa
                .then(|| FilterPass::new(self, size, shader!("fxaa.frag")))
                .transpose()?,
            fsr,
            scaled,
            water: None,
            depth_set: None,
            fx: None,
            classic: None,
        })
    }
}

impl Screen {
    fn process(
        &mut self,
        cmd: &mut Commands,
        look: &Look,
        r: &Renderer,
        temporal: Option<&View<'_>>,
        fx: bool,
    ) -> Result<&Image> {
        let mut src = &self.scene;
        if temporal.is_some() || self.bloom.is_some() || self.fxaa.is_some() || self.fsr.is_some() {
            cmd.transition(&src.image, Use::ColorTarget, Use::Sampled);
            if let Some(b) = &self.bloom {
                b.draw(
                    cmd,
                    src,
                    look.bloom,
                    self.post.keep_color && temporal.is_none(),
                )?;
                src = &b.composite.out;
            }
            if let (Some(view), Some(history), Some(depth)) =
                (temporal, &mut self.history, &self.depth_set)
            {
                let result = history.draw(
                    cmd,
                    r,
                    view,
                    &src.image,
                    &self.depth,
                    depth,
                    fx.then_some(&self.scene.image),
                );
                if result.is_err() {
                    self.failed = true
                }
                return result;
            }
            if let Some(f) = &self.fxaa {
                triangle(cmd, &f.pipe, src, None, &f.out, 0., 0.5)?;
                src = &f.out;
            }
            if let Some([a, b]) = &self.fsr {
                triangle(cmd, &a.pipe, src, None, &a.out, 0., 0.)?;
                triangle(cmd, &b.pipe, &a.out, None, &b.out, 1., 0.2)?;
                src = &b.out;
            }
            cmd.transition(&src.image, Use::Sampled, Use::ColorTarget);
        }
        if let Some(out) = &self.scaled {
            cmd.transition(&src.image, Use::ColorTarget, Use::CopySource);
            cmd.discard(out, Use::ColorTarget, Use::CopyTarget);
            // larger: its dots stay sharp; smaller again: an average of what is there
            cmd.blit(&src.image, out, self.size[0] > self.display[0])?;
            cmd.transition(out, Use::CopyTarget, Use::ColorTarget);
            return Ok(out);
        }
        Ok(&src.image)
    }
}

pub fn screenshot(gpu: &Gpu, cmd: &mut Commands, image: &Image) -> Result<HostBuffer> {
    let d = image.desc();
    if d.format != LDR || d.samples != 1 || !d.usage.contains(vk::ImageUsageFlags::TRANSFER_SRC) {
        return Err(Error::Invalid("screenshot needs an RGBA8 transfer source"));
    }
    let buffer = HostBuffer::for_reading(gpu, u64::from(d.width) * u64::from(d.height) * 4)?;
    cmd.transition(image, Use::ColorTarget, Use::CopySource);
    cmd.copy_from_image(image, &buffer)?;
    cmd.transition(image, Use::CopySource, Use::ColorTarget);
    cmd.copies_end();
    Ok(buffer)
}

impl Screen {
    pub fn temporal_active(&self) -> bool {
        self.history.is_some() && !self.failed
    }
    fn water(&mut self, r: &Renderer) -> Result<()> {
        if self.water.is_none() {
            let format = self.scene.image.desc().format;
            let pipe = Pipeline::new(
                &r.gpu,
                &PipelineDesc {
                    vertex: shader!("world.vert"),
                    fragment: shader!("refract.frag"),
                    variant: None,
                    sets: &[&r.texture, &r.texture, &r.uniforms, &r.texture],
                    push: 128,
                    vertices: &world_vertices(),
                    colors: &[(format, Blend::Over)],
                    depth: Some((r.gpu.depth_format(), DepthTest::Read)),
                    samples: 1,
                },
            )?;
            self.water = Some((pipe, Target::new(r, self.size, format)?));
        }
        Ok(())
    }

    /// As with Renderer::begin, wait for the slot before reusing it. The returned color target is ready for the HUD.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        r: &mut Renderer,
        cmd: &mut Commands,
        slot: usize,
        look: &Look,
        now: &Dynamic<'_>,
        lit: Option<Lit<'_>>,
        cameras: &[CameraView<'_>],
        split: &SplitLook,
        effects: &EffectsFrame<'_>,
    ) -> Result<&Image> {
        use super::particles::{Classic, Ring};
        let n = cameras.len().min(4);
        if n == 0 || self.bloom.is_some() != (look.bloom > 0.) {
            return Err(Error::Invalid("screen views or bloom switch"));
        }
        let [w, h] = self.size;
        let views: Vec<_> = cameras
            .iter()
            .take(n)
            .enumerate()
            .map(|(i, v)| {
                let [x, y, width, height] = view_part(i as u32, n as u32, w, h, split);
                let mut camera = v.camera;
                if n > 1 {
                    camera.fov_x = part_fov(
                        camera.fov_x,
                        w as f32 / h as f32,
                        width as f32 / height as f32,
                    )
                }
                View {
                    camera,
                    entities: v.entities,
                    part: Rect {
                        x,
                        y,
                        width,
                        height,
                    },
                }
            })
            .collect();
        let format = self.scene.image.desc().format;
        let mut look = *look;
        let mut offset = [0.; 2];
        let temporal = if self.post.fsr >= 2
            && self.post.scale <= 100
            && n == 1
            && !self.failed
            && r.has_world()
        {
            if self.history.is_none() {
                if let Some(ctx) = qwgpu::Temporal::new(&r.gpu, self.size, self.display) {
                    self.history = Some(motion::History::new(r, self.size, self.display, ctx)?);
                } else {
                    self.failed = true
                }
            }
            if let Some(history) = &mut self.history {
                offset = history.next(self.size)?;
                look.filter.bias = (self.post.scale.clamp(25, 200) as f32 / 100.).log2() - 1.;
                true
            } else {
                false
            }
        } else {
            if let Some(history) = &mut self.history {
                history.reset()
            }
            false
        };
        let look = &look;
        r.begin(cmd, slot, format, self.post.samples, look, now, lit)?;
        r.now.jitter = offset;
        let classic = &effects.classic[..effects.classic.len().min(65536)];
        if !classic.is_empty() {
            Classic::prepare(&mut self.classic, r, &views, classic)?
        }
        if !effects.new.is_empty() && self.fx.is_none() {
            self.fx = Some(Ring::new(r, format)?)
        }
        let fx = if let Some(fx) = &mut self.fx {
            fx.update(slot, effects)? && r.has_world()
        } else {
            false
        };
        let bent = n == 1
            && look.refraction > 0
            && !look.fast_liquids
            && look.water > 0.
            && look.water < 1.
            && r.world
                .as_ref()
                .is_some_and(|p| p.world.surfaces.iter().any(|s| s.dye == Some(0)));
        if bent {
            self.water(r)?
        }
        if (bent || fx || temporal) && self.depth_set.is_none() {
            let point = Sampler::new(
                &r.gpu,
                &SamplerDesc {
                    smooth: false,
                    ..Default::default()
                },
            )?;
            self.depth_set = Some(Bindings::new(
                &r.gpu,
                &r.texture,
                &[Binding::Depth(&self.depth, &point)],
            )?);
        }
        let src = &self.scene.image;
        let z = &self.depth;
        cmd.discard(src, Use::ColorTarget, Use::ColorTarget);
        cmd.discard(z, Use::DepthTarget, Use::DepthTarget);
        let (target, depth) = if let Some((a, b)) = &self.ms {
            cmd.discard(a, Use::ColorTarget, Use::ColorTarget);
            cmd.discard(b, Use::DepthTarget, Use::DepthTarget);
            (a, b)
        } else {
            (src, z)
        };
        let mut pass = cmd.draw(&Pass {
            colors: &[Color {
                image: target,
                load: Load::Clear([0.; 4]),
                resolve: self.ms.as_ref().map(|_| src),
                keep: self.ms.is_none(),
            }],
            depth: Some(Depth {
                image: depth,
                load: Load::Clear(1.),
                resolve: self
                    .ms
                    .as_ref()
                    .filter(|_| fx || bent || temporal)
                    .map(|_| z),
                keep: self.ms.is_none() && (fx || bent || temporal),
            }),
        })?;
        let small = split.kind == Kind::Small && n > 1;
        let mut read = false;
        for (i, view) in views.iter().enumerate() {
            if small && i > 0 {
                pass.clear_view(view.part)?
            }
            let Some(mut s) = r.scene(view) else {
                continue;
            };
            s.solid(&mut pass)?;
            if let (true, Some((pipe, under)), Some(depth_set)) =
                (bent && s.water_left, &self.water, &self.depth_set)
            {
                drop(pass);
                cmd.transition(src, Use::ColorTarget, Use::CopySource);
                cmd.discard(&under.image, Use::Sampled, Use::CopyTarget);
                cmd.copy_image(src, &under.image)?;
                cmd.transition(&under.image, Use::CopyTarget, Use::Sampled);
                cmd.transition(src, Use::CopySource, Use::ColorTarget);
                cmd.transition(z, Use::DepthTarget, Use::DepthRead);
                read = true;
                pass = read_pass(cmd, src, z)?;
                s.finish(&mut pass, Some((pipe, &under.set, depth_set)))?;
            } else {
                s.finish(&mut pass, None)?
            }
            if let (false, Some(c)) = (classic.is_empty(), &self.classic) {
                c.draw(&mut pass, &s, i, classic.len(), read)?
            }
        }
        drop(pass);
        if let (true, Some(ring), Some(depth)) = (fx, &self.fx, &self.depth_set) {
            if temporal && let Some(history) = &mut self.history {
                history.opaque(&r.gpu, cmd, &self.scene)?
            }
            if !read {
                cmd.transition(z, Use::DepthTarget, Use::DepthRead);
                read = true
            }
            cmd.transition(src, Use::ColorTarget, Use::ColorTarget);
            let mut d = read_pass(cmd, src, z)?;
            for (i, v) in views.iter().enumerate() {
                let p = v.part;
                d.viewport(p, 0., 1.)?;
                let eye = r.clip(v);
                let mut draw = |rect: Rect| -> Result<()> {
                    if rect.width == 0 || rect.height == 0 {
                        return Ok(());
                    }
                    d.scissor(rect)?;
                    ring.draw(&mut d, depth, look, v, eye)
                };
                if small && i == 0 {
                    let a = views[1].part;
                    let b = views[n - 1].part;
                    let end = a.y.max(b.y) + a.height;
                    let edge = if split.left { a.x + a.width } else { a.x };
                    draw(Rect {
                        x: if split.left { edge } else { 0 },
                        width: if split.left { w - edge } else { edge },
                        ..p
                    })?;
                    let side = Rect {
                        x: if split.left { 0 } else { edge },
                        width: if split.left { edge } else { w - edge },
                        ..p
                    };
                    draw(Rect {
                        height: a.y.min(b.y),
                        ..side
                    })?;
                    draw(Rect {
                        y: end,
                        height: h - end,
                        ..side
                    })?;
                } else {
                    draw(p)?
                }
            }
        }
        if temporal && !read {
            cmd.transition(z, Use::DepthTarget, Use::DepthRead)
        }
        if !temporal && read {
            cmd.transition(z, Use::DepthRead, Use::DepthTarget)
        }
        self.process(cmd, look, r, temporal.then_some(&views[0]), fx)
    }
}

fn read_pass<'a>(cmd: &'a mut Commands, src: &Image, z: &Image) -> Result<Drawing<'a>> {
    cmd.draw_read_depth(&Pass {
        colors: &[color(src, Load::Keep)],
        depth: Some(Depth {
            image: z,
            load: Load::Keep,
            resolve: None,
            keep: true,
        }),
    })
}
