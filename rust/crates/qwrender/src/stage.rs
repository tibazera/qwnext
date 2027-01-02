//! Maps, models and pictures on their way to the card: from any thread, while frames are drawn.

use std::collections::BTreeMap;

use qwcore::world::Picture;
use qwcore::world::bsp::{BspWorld, TextureAnim, WorldTexture, texture_anims, world_creases};
use qwcore::world::lightmap::LightmapAtlas;
use qwcore::world::mdl::{MDL_SPRITE_FLAG, MdlModel};
use qwcore::world::picture::palette_to_rgba;
use qwcore::world::sky::{SkyTones, cut_holes, has_holes, is_sky, sky_alpha, sky_tones};
use qwgpu::{Buffer, Error, Gpu, Image, ImageDesc, Life, Result, Uploads, full_mips, vk};

const RGBA: vk::Format = vk::Format::R8G8B8A8_UNORM;
/// Position, texture, lightmap (of a model: its packed normal).
pub(crate) const VERTEX: usize = 28;

pub(crate) fn put(out: &mut Vec<u8>, pos: [f32; 3], st: [f32; 2], lm: [f32; 2]) {
    for v in pos.into_iter().chain(st).chain(lm) {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn buffer(
    gpu: &Gpu,
    up: &mut Uploads,
    bytes: &[u8],
    usage: vk::BufferUsageFlags,
    life: Life,
) -> Result<Buffer> {
    let b = Buffer::new(
        gpu,
        bytes.len() as u64,
        usage | vk::BufferUsageFlags::TRANSFER_DST,
        life,
    )?;
    up.buffer(&b, 0, bytes)?;
    Ok(b)
}

fn indices(gpu: &Gpu, up: &mut Uploads, all: &[u32], life: Life) -> Result<Buffer> {
    let bytes: Vec<u8> = all.iter().flat_map(|i| i.to_le_bytes()).collect();
    buffer(gpu, up, &bytes, vk::BufferUsageFlags::INDEX_BUFFER, life)
}

/// For [`crate::Renderer::add_skin`], and for what lives longer than a map.
pub fn picture(gpu: &Gpu, up: &mut Uploads, p: &Picture) -> Result<Image> {
    send(gpu, up, p, Life::Long, true)
}

fn send(gpu: &Gpu, up: &mut Uploads, p: &Picture, life: Life, levels: bool) -> Result<Image> {
    if p.w == 0 || p.h == 0 {
        return Err(Error::Invalid("picture without a size"));
    }
    // packed for the card, with all its sizes; `rgba` is then a thumbnail, for cards that cannot read it
    if let Some(small) = p.packed.as_ref().filter(|_| gpu.reads_bc7()) {
        let flat = ImageDesc::flat(small.w, small.h, vk::Format::BC7_UNORM_BLOCK);
        let desc = ImageDesc {
            mips: full_mips(small.w, small.h),
            life,
            ..flat
        };
        let image = Image::new(gpu, &desc)?;
        up.image(&image, &small.bc7)?;
        return Ok(image);
    }
    let flat = ImageDesc::flat(p.w, p.h, RGBA);
    let image = Image::new(
        gpu,
        &ImageDesc {
            mips: if levels { full_mips(p.w, p.h) } else { 1 },
            usage: flat.usage | vk::ImageUsageFlags::TRANSFER_SRC,
            life,
            ..flat
        },
    )?;
    up.image(&image, &p.rgba)?;
    Ok(image)
}

/// A grey checker.
fn missing() -> Picture {
    let grey = |i| {
        if (i % 8 / 4 + i / 8 / 4) % 2 == 1 {
            96
        } else {
            160
        }
    };
    Picture {
        w: 8,
        h: 8,
        rgba: (0..64)
            .flat_map(|i| [grey(i), grey(i), grey(i), 0])
            .collect(),
        packed: None,
    }
}

/// What the map itself has for a texture, or a checker when it has nothing.
fn own_picture(t: &WorldTexture, palette: &[u8; 768]) -> Result<Picture> {
    let holes = |p: &mut Picture| cut_holes(t, p).map_err(Error::Invalid);
    if !t.picture.rgba.is_empty() {
        let mut p = t.picture.clone(); // a pack's, but the holes are where the map has them
        holes(&mut p)?;
        return Ok(p);
    }
    if t.pixels.is_empty() || t.width == 0 || t.height == 0 {
        return Ok(missing());
    }
    let mut p = Picture {
        w: t.width,
        h: t.height,
        rgba: palette_to_rgba(&t.pixels, palette),
        packed: None,
    };
    if is_sky(&t.name) {
        sky_alpha(t, &mut p.rgba).map_err(Error::Invalid)?;
    }
    if has_holes(&t.name) {
        holes(&mut p)?;
    }
    Ok(p)
}

/// A texture of a map, for [`World::new`]: the slow part, so several threads may share it.
pub fn texture(
    gpu: &Gpu,
    up: &mut Uploads,
    t: &WorldTexture,
    palette: &[u8; 768],
) -> Result<Image> {
    if t.picture.rgba.is_empty() || has_holes(&t.name) {
        send(gpu, up, &own_picture(t, palette)?, Life::Map, true)
    } else {
        send(gpu, up, &t.picture, Life::Map, true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Wall,
    Holes,
    Liquid,
    Sky,
}

pub(crate) struct Surface {
    pub image: Image,
    pub size: [f32; 2],
    pub kind: Kind,
    /// Which of [`crate::Look::dyes`].
    pub dye: Option<usize>,
    pub tones: SkyTones,
    pub anim: TextureAnim,
}

/// Faces of one part of the map with the same texture.
pub(crate) struct Batch {
    pub first: u32,
    pub count: u32,
    pub surface: usize,
    pub lit: bool,
}

/// The edges of the map, four corners each: this end of the line, the other, and the indices.
pub(crate) struct Lines {
    pub ends: [Buffer; 2],
    pub corners: Buffer,
    /// First and count, for each part.
    pub parts: Vec<(u32, u32)>,
}

/// A map on the card.
pub struct World {
    pub(crate) palette: [u8; 768],
    pub(crate) surfaces: Vec<Surface>,
    pub(crate) lightmap: Image,
    pub(crate) vertices: Buffer,
    pub(crate) indices: Buffer,
    pub(crate) batches: Vec<Batch>,
    /// The batches of each part; the first is the map, the others its doors and lifts.
    pub(crate) parts: Vec<std::ops::Range<usize>>,
    pub(crate) lines: Option<Lines>,
}

fn dye(name: &str) -> Option<usize> {
    let low = name.to_ascii_lowercase();
    if is_sky(name) {
        return Some(4);
    }
    low.starts_with('*').then(|| {
        let kinds = [("lava", 2), ("slime", 1), ("tele", 3)];
        let found = kinds.iter().find(|(part, _)| low.contains(part));
        found.map_or(0, |(_, dye)| *dye)
    })
}

impl World {
    /// `ready`: what [`texture`] made of each texture; those without one are made here.
    pub fn new(
        gpu: &Gpu,
        up: &mut Uploads,
        w: &BspWorld,
        atlas: &LightmapAtlas,
        palette: &[u8; 768],
        ready: Vec<Option<Image>>,
    ) -> Result<Self> {
        let corners = w.vertices.len();
        if w.indices.iter().any(|&i| i as usize >= corners) {
            return Err(Error::Invalid("corner outside the map"));
        }
        let mut ready = ready.into_iter();
        let mut surfaces = Vec::with_capacity(w.textures.len() + 1);
        for (t, anim) in w.textures.iter().zip(texture_anims(&w.textures)) {
            let side = |n: u32| if n == 0 { 64.0 } else { n as f32 };
            let kind = if t.name.starts_with('*') {
                Kind::Liquid
            } else if is_sky(&t.name) {
                Kind::Sky
            } else if has_holes(&t.name) {
                Kind::Holes
            } else {
                Kind::Wall
            };
            surfaces.push(Surface {
                image: match ready.next().flatten() {
                    Some(image) => image,
                    None => texture(gpu, up, t, palette)?,
                },
                size: [side(t.width), side(t.height)],
                kind,
                dye: dye(&t.name),
                tones: if kind == Kind::Sky {
                    sky_tones(t, palette)
                } else {
                    SkyTones::default()
                },
                anim,
            });
        }
        surfaces.push(Surface {
            image: send(gpu, up, &missing(), Life::Map, false)?,
            size: [64.0; 2],
            kind: Kind::Wall,
            dye: None,
            tones: SkyTones::default(),
            anim: TextureAnim::default(),
        });

        let grey = [128; 4];
        let channels = atlas.channels.max(1) as usize;
        let light = if atlas.size == 0 {
            grey.get(..channels).unwrap_or(&grey)
        } else {
            &atlas.pixels
        };
        let side = atlas.size.max(1);
        let format = if channels == 4 {
            RGBA
        } else {
            vk::Format::R8_UNORM
        };
        let lightmap = Image::new(
            gpu,
            &ImageDesc {
                life: Life::Map,
                ..ImageDesc::flat(side, side, format)
            },
        )?;
        up.image(&lightmap, light)?;

        let (mut order, mut batches, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        for m in &w.models {
            let mut groups = BTreeMap::<(usize, bool), Vec<u32>>::new();
            let faces = m.first_face as usize..m.first_face as usize + m.num_faces as usize;
            let outside = Error::Invalid("faces outside the map");
            for f in w.faces.get(faces).ok_or(outside.clone())? {
                let known = usize::try_from(f.texture).ok();
                let known = known.filter(|&t| t < w.textures.len());
                let range = f.first_index as usize..f.first_index as usize + f.index_count as usize;
                let group = (known.unwrap_or(w.textures.len()), f.lm_w > 0);
                let corners = w.indices.get(range).ok_or(outside.clone())?;
                groups.entry(group).or_default().extend(corners);
            }
            let start = batches.len();
            for ((surface, lit), corners) in groups {
                batches.push(Batch {
                    first: order.len() as u32,
                    count: corners.len() as u32,
                    surface,
                    lit,
                });
                order.extend(corners);
            }
            parts.push(start..batches.len());
        }
        if order.is_empty() {
            return Err(Error::Invalid("map without faces"));
        }

        let mut wet = vec![false; corners];
        for f in w.faces.iter().filter(|f| f.wet) {
            let first = f.first_index as usize;
            for &i in w.indices.iter().skip(first).take(f.index_count as usize) {
                wet[i as usize] = true;
            }
        }
        let mut bytes = Vec::with_capacity(corners * VERTEX);
        for (v, wet) in w.vertices.iter().zip(wet) {
            // the shader has no room for a flag: a place 2 further says "under water"
            let lm = [v.lm[0] + if wet { 2.0 } else { 0.0 }, v.lm[1]];
            put(&mut bytes, v.pos, v.st, lm);
        }
        Ok(Self {
            palette: *palette,
            surfaces,
            lightmap,
            vertices: buffer(
                gpu,
                up,
                &bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                Life::Map,
            )?,
            indices: indices(gpu, up, &order, Life::Map)?,
            batches,
            parts,
            lines: lines(gpu, up, w)?,
        })
    }
}

fn lines(gpu: &Gpu, up: &mut Uploads, w: &BspWorld) -> Result<Option<Lines>> {
    let (mut ends, mut corners, mut parts) = ([Vec::new(), Vec::new()], Vec::new(), Vec::new());
    for (i, m) in w.models.iter().enumerate() {
        let start = corners.len() as u32;
        let made;
        let creases = match w.creases.get(i) {
            Some(known) => known,
            None => {
                made = world_creases(w, m);
                &made
            }
        };
        for &[ax, ay, az, bx, by, bz] in creases {
            let at = (ends[0].len() / VERTEX) as u32;
            let (a, b) = ([ax, ay, az], [bx, by, bz]);
            for c in 0..4 {
                let (this, other) = if c < 2 { (a, b) } else { (b, a) };
                // seen from the other end the sides swap
                let side = if c == 0 || c == 3 { 1.0 } else { -1.0 };
                put(&mut ends[0], this, [side, 0.0], [0.0; 2]);
                put(&mut ends[1], other, [0.0; 2], [0.0; 2]);
            }
            corners.extend([0, 1, 2, 2, 1, 3].map(|c| at + c));
        }
        parts.push((start, corners.len() as u32 - start));
    }
    if corners.is_empty() {
        return Ok(None);
    }
    let mut end = |k: usize| {
        let usage = vk::BufferUsageFlags::VERTEX_BUFFER;
        buffer(gpu, up, &ends[k], usage, Life::Map)
    };
    Ok(Some(Lines {
        ends: [end(0)?, end(1)?],
        corners: indices(gpu, up, &corners, Life::Map)?,
        parts,
    }))
}

/// A model on the card, with the picture that it wears unless an entity asks for another skin. Cheap to clone; the next map
/// may take it over.
#[derive(Clone)]
pub struct Model {
    pub(crate) vertices: Buffer,
    pub(crate) indices: Buffer,
    pub(crate) count: u32,
    pub(crate) per_pose: u32,
    pub(crate) poses: u32,
    pub(crate) sprite: bool,
    pub(crate) skin_size: [f32; 2],
    /// The box around all its poses.
    pub(crate) low: [f32; 3],
    pub(crate) high: [f32; 3],
    pub(crate) image: Image,
}

impl Model {
    /// `skin`: of any size, in place of the model's own first one.
    pub fn new(
        gpu: &Gpu,
        up: &mut Uploads,
        m: &MdlModel,
        palette: &[u8; 768],
        skin: Option<&Picture>,
    ) -> Result<Self> {
        let sprite = m.flags & MDL_SPRITE_FLAG != 0;
        let own;
        let skin = match skin {
            Some(p) => p,
            None => {
                let mut rgba = palette_to_rgba(&m.skin, palette);
                if sprite {
                    for (c, &index) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(&m.skin) {
                        c[3] = if index == 255 { 0 } else { 255 };
                    }
                }
                own = Picture {
                    w: m.skin_width,
                    h: m.skin_height,
                    rgba,
                    packed: None,
                };
                &own
            }
        };
        let first = m.poses.first();
        let poses = (m.poses.len() as u32).checked_div(m.verts_per_pose);
        let (Some(first), Some(poses @ 1..)) = (first, poses) else {
            return Err(Error::Invalid("model without poses"));
        };
        let plain: Vec<u32>;
        let order = if m.indices.is_empty() {
            plain = (0..m.verts_per_pose).collect();
            &plain
        } else {
            &m.indices
        };
        if order.iter().any(|&i| i >= m.verts_per_pose) {
            return Err(Error::Invalid("corner outside a model"));
        }
        let (mut low, mut high) = (first.pos, first.pos);
        let mut bytes = Vec::with_capacity(m.poses.len() * VERTEX);
        for p in &m.poses {
            put(&mut bytes, p.pos, p.st, p.normal);
            for k in 0..3 {
                low[k] = low[k].min(p.pos[k]);
                high[k] = high[k].max(p.pos[k]);
            }
        }
        let usage = vk::BufferUsageFlags::VERTEX_BUFFER;
        Ok(Self {
            image: picture(gpu, up, skin)?,
            vertices: buffer(gpu, up, &bytes, usage, Life::Long)?,
            indices: indices(gpu, up, order, Life::Long)?,
            count: order.len() as u32,
            per_pose: m.verts_per_pose,
            poses,
            sprite,
            skin_size: [m.skin_width as f32, m.skin_height as f32],
            low,
            high,
        })
    }
}
