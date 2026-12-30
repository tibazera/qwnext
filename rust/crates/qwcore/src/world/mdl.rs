//! Quake's models (`.mdl`), as triangles for each pose, its sprites (`.spr`) and the skins of players (`.pcx`).

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use super::bsp::Vertex;
use super::lumps::{f32_at, i32_at};
use super::{Vec3, dot};

/// [`Model::flags`]: what leaves a trail, and what turns around.
pub const ROCKET: u32 = 1;
pub const GRENADE: u32 = 2;
pub const GIB: u32 = 4;
pub const ROTATE: u32 = 8;
pub const TRACER: u32 = 16;
pub const ZOMBIE_GIB: u32 = 32;
pub const TRACER2: u32 = 64;
pub const TRACER3: u32 = 128;

const MAX_SIDE: usize = 4096;
/// A small file must not ask for gigabytes.
pub(super) const MAX_CORNERS: usize = 1 << 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadModel(pub &'static str);

impl fmt::Display for BadModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad model: {}", self.0)
    }
}

impl std::error::Error for BadModel {}

pub(super) type Result<T> = std::result::Result<T, BadModel>;

/// A frame as the server names it: one pose, or several that take turns.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Frame {
    pub(super) poses: Range<u32>,
    /// When each pose ends; empty for a frame of one.
    pub(super) ends: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub flags: u32,
    pub width: u32,
    pub height: u32,
    /// Palette numbers, all of the same size.
    pub skins: Vec<Vec<u8>>,
    /// Triangles, among the vertices of one pose.
    pub indices: Vec<u32>,
    /// How many vertices each pose has.
    pub pose_size: usize,
    /// All the poses in a row. `luxel` is the normal: [`pack_normal`].
    pub vertices: Vec<Vertex>,
    pub(super) frames: Vec<Frame>,
}

/// Reads on, or says that the file ends too soon.
struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(count).ok_or(BadModel("cut"))?;
        self.0 = rest;
        Ok(now)
    }

    fn int(&mut self) -> Result<i32> {
        Ok(i32_at(self.take(4)?, 0))
    }

    /// A count or a size from 1 to `most`.
    fn count(&mut self, what: &'static str, most: usize) -> Result<usize> {
        let n = usize::try_from(self.int()?).unwrap_or(0);
        if (1..=most).contains(&n) {
            Ok(n)
        } else {
            Err(BadModel(what))
        }
    }

    fn vec3(&mut self) -> Result<Vec3> {
        let b = self.take(12)?;
        Ok([0, 4, 8].map(|at| f32_at(b, at)))
    }
}

impl Model {
    pub fn load(file: &[u8]) -> Result<Model> {
        let mut r = Input(file);
        if r.take(4)? != b"IDPO" || r.int()? != 6 {
            return Err(BadModel("not a Quake model"));
        }
        let (scale, shift) = (r.vec3()?, r.vec3()?);
        r.take(16)?; // radius and place of the eyes
        let skins = r.count("skins", 1024)?;
        let width = r.count("width of the skin", MAX_SIDE)?;
        let height = r.count("height of the skin", MAX_SIDE)?;
        let vertices = r.count("vertices", 65536)?;
        let triangles = r.count("triangles", 65536)?;
        let frames = r.count("frames", 4096)?;
        r.take(4)?;
        let flags = r.int()? as u32;
        r.take(4)?;
        let mut model = Model {
            flags,
            width: width as u32,
            height: height as u32,
            pose_size: triangles * 3,
            ..Default::default()
        };
        for _ in 0..skins {
            let mut count = 1;
            if r.int()? != 0 {
                count = r.count("skins of a group", 256)?;
                r.take(count * 4)?;
            }
            // of a group, the first
            let all = r.take(width * height * count)?;
            model.skins.push(all[..width * height].to_vec());
        }
        let places = r.take(vertices * 12)?.as_chunks::<12>().0;
        let mut corners: Vec<(usize, [f32; 2])> = Vec::with_capacity(triangles * 3);
        for t in r.take(triangles * 16)?.as_chunks::<16>().0 {
            let front = i32_at(t, 0) != 0;
            for at in [4, 8, 12] {
                let v = usize::try_from(i32_at(t, at)).unwrap_or(usize::MAX);
                let place = places.get(v).ok_or(BadModel("vertex out of range"))?;
                // what is seen from behind has its picture in the right half
                let behind = !front && i32_at(place, 0) != 0;
                let shift = if behind { (width / 2) as f32 } else { 0.0 };
                let [s, t] = [i32_at(place, 4), i32_at(place, 8)].map(|v| v as f32);
                corners.push((v, [s + shift + 0.5, t + 0.5]));
            }
        }
        for _ in 0..frames {
            let first = (model.vertices.len() / corners.len()) as u32;
            let mut count = 1;
            let mut ends = Vec::new();
            if r.int()? != 0 {
                count = r.count("poses of a group", 256)?;
                r.take(8)?;
                let times = r.take(count * 4)?.as_chunks::<4>().0;
                ends = times.iter().map(|t| f32::from_le_bytes(*t)).collect();
            }
            for _ in 0..count {
                r.take(24)?;
                let pose = r.take(vertices * 4)?.as_chunks::<4>().0;
                if model.vertices.len() + corners.len() > MAX_CORNERS {
                    return Err(BadModel("too large"));
                }
                model
                    .vertices
                    .extend(corners.iter().map(|&(v, texel)| Vertex {
                        at: [0, 1, 2].map(|k| scale[k] * f32::from(pose[v][k]) + shift[k]),
                        texel,
                        luxel: [0.0; 2],
                    }));
            }
            model.frames.push(Frame {
                poses: first..first + count as u32,
                ends,
            });
        }
        let mut skins = std::mem::take(&mut model.skins);
        skins.iter_mut().for_each(|s| model.pad_skin(s));
        model.skins = skins;
        model.weld();
        Ok(model)
    }

    /// How many frames the server can name.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn poses(&self) -> u32 {
        (self.vertices.len() / self.pose_size.max(1)) as u32
    }

    /// The pose of a frame at a time. One that the model does not have shows its first.
    pub fn pose(&self, frame: i32, time: f64) -> u32 {
        let frame = usize::try_from(frame).ok().and_then(|f| self.frames.get(f));
        let Some(frame) = frame.or(self.frames.first()) else {
            return 0;
        };
        let whole = frame.ends.last().copied().unwrap_or(0.0);
        if frame.ends.len() < 2 || whole.is_nan() || whole <= 0.0 {
            return frame.poses.start;
        }
        let now = time.rem_euclid(whole.into());
        let turn = frame.ends.iter().position(|&end| now < end.into());
        frame.poses.start + turn.unwrap_or(frame.ends.len() - 1) as u32
    }

    /// Corner `i` of the triangles of the first pose.
    fn corner(&self, i: usize) -> [f32; 2] {
        let i = self.indices.get(i).map_or(i, |&v| v as usize);
        self.vertices[i].texel
    }

    /// Gives each texel that no triangle uses the colour of the nearest one in use. The rest of a skin is a background that
    /// filtering would pull into the edges of the model from afar.
    pub fn pad_skin(&self, skin: &mut [u8]) {
        let (w, h) = (self.width as usize, self.height as usize);
        if skin.len() != w * h {
            return;
        }
        let mut used = vec![false; skin.len()];
        let mut queue = Vec::new();
        let mut work = 0;
        let corners = if self.indices.is_empty() {
            self.pose_size
        } else {
            self.indices.len()
        };
        for t in (0..corners).step_by(3) {
            let v = [0, 1, 2].map(|k| self.corner(t + k));
            let ends = |k: usize, size: usize| {
                let of = v.map(|c| c[k]);
                let last = size as f32 - 1.0;
                let low = (of[0].min(of[1]).min(of[2]) - 1.0).clamp(0.0, last);
                let high = (of[0].max(of[1]).max(of[2]) + 1.0).clamp(0.0, last);
                (low as usize, high as usize)
            };
            let ((x0, x1), (y0, y1)) = (ends(0, w), ends(1, h));
            work += (x1 - x0 + 1) * (y1 - y0 + 1);
            if work > 1 << 25 {
                return; // made to keep us busy
            }
            let across = |p: [f32; 2], q: [f32; 2], at: [f32; 2]| {
                (q[0] - p[0]) * (at[1] - p[1]) - (q[1] - p[1]) * (at[0] - p[0])
            };
            let side = if across(v[0], v[1], v[2]) < 0.0 {
                -1.0
            } else {
                1.0
            };
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let middle = [x as f32 + 0.5, y as f32 + 0.5];
                    // inside, or within 3/4 of a texel of it
                    let inside = (0..3).all(|k| {
                        let (p, q) = (v[k], v[(k + 1) % 3]);
                        let long = (q[0] - p[0]).hypot(q[1] - p[1]);
                        side * across(p, q, middle) >= -0.75 * long
                    });
                    if inside && !used[y * w + x] {
                        used[y * w + x] = true;
                        queue.push(y * w + x);
                    }
                }
            }
        }
        let mut at = 0;
        while let Some(&i) = queue.get(at) {
            at += 1;
            let (x, y) = (i % w, i / w);
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then_some(i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then_some(i + w),
            ];
            for j in near.into_iter().flatten() {
                if !used[j] {
                    used[j] = true;
                    skin[j] = skin[i];
                    queue.push(j);
                }
            }
        }
    }

    /// Joins the corners that are the same vertex in every pose, and works out the normals.
    pub(super) fn weld(&mut self) {
        let (keep, indices) = self.same(|v| [v.at[0], v.at[1], v.at[2], v.texel[0], v.texel[1]]);
        let poses = self.vertices.chunks_exact(self.pose_size);
        let joined = poses.flat_map(|pose| keep.iter().map(|&i| pose[i]));
        self.vertices = joined.collect();
        self.pose_size = keep.len();
        self.indices = indices;

        // one normal for each place, whatever the skin does there
        let (places, place) = self.same(|v| v.at);
        let mut side = 0.0;
        for pose in self.vertices.chunks_exact_mut(self.pose_size) {
            let mut sums = vec![[0.0f32; 3]; places.len()];
            let mut volume = 0.0;
            for t in self.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| pose[i as usize].at);
                let normal = cross(sub(b, a), sub(c, a));
                volume += f64::from(dot(a, normal));
                for &i in t {
                    let sum = &mut sums[place[i as usize] as usize];
                    (0..3).for_each(|k| sum[k] += normal[k]);
                }
            }
            if side == 0.0 {
                // whichever way round the triangles go, outwards
                side = if volume < 0.0 { -1.0 } else { 1.0 };
            }
            for (v, &p) in pose.iter_mut().zip(&place) {
                v.luxel = pack_normal(sums[p as usize].map(|n| n * side));
            }
        }
    }

    /// The vertices that `part` tells apart in some pose, and for every vertex which of them it is.
    fn same<const N: usize>(&self, part: impl Fn(&Vertex) -> [f32; N]) -> (Vec<usize>, Vec<u32>) {
        let mut lives = vec![DefaultHasher::new(); self.pose_size];
        for pose in self.vertices.chunks_exact(self.pose_size) {
            for (life, v) in lives.iter_mut().zip(pose) {
                part(v).map(f32::to_bits).hash(life);
            }
        }
        let mut seen = HashMap::new();
        let mut keep = Vec::new();
        let which = lives.iter().enumerate().map(|(i, life)| {
            *seen.entry(life.finish()).or_insert_with(|| {
                keep.push(i);
                keep.len() as u32 - 1
            })
        });
        let which = which.collect();
        (keep, which)
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// A direction as two numbers; `world.vert` turns them back.
pub fn pack_normal(n: Vec3) -> [f32; 2] {
    let sum = n[0].abs() + n[1].abs() + n[2].abs();
    if sum.is_nan() || sum <= 0.0 {
        return [0.0; 2];
    }
    let [x, y] = [n[0] / sum, n[1] / sum];
    let sign = |v: f32| if v >= 0.0 { 1.0 } else { -1.0 };
    if n[2] >= 0.0 {
        [x, y]
    } else {
        [(1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y)]
    }
}

/// A sprite (version 1) as one flat model per frame, whose colour 255 is see-through. A group shows its first picture.
pub fn load_sprite(file: &[u8]) -> Result<Vec<Model>> {
    let mut r = Input(file);
    if r.take(4)? != b"IDSP" || r.int()? != 1 {
        return Err(BadModel("not a Quake sprite"));
    }
    r.take(16)?;
    let frames = r.count("frames", 1024)?;
    r.take(8)?;
    let mut out = Vec::new();
    for _ in 0..frames {
        let mut count = 1;
        if r.int()? != 0 {
            count = r.count("pictures of a group", 1024)?;
            r.take(count * 4)?;
        }
        for i in 0..count {
            let [left, up] = [r.int()? as f32, r.int()? as f32];
            let width = r.count("width", MAX_SIDE)?;
            let height = r.count("height", MAX_SIDE)?;
            let skin = r.take(width * height)?;
            if i > 0 {
                continue;
            }
            let (w, h) = (width as f32, height as f32);
            // y is to the left and z up, so the angles of the camera turn it to the front
            let corner = |s: f32, t: f32| Vertex {
                at: [0.0, -(left + s), up - t],
                texel: [s, t],
                luxel: [0.0; 2],
            };
            out.push(Model {
                width: width as u32,
                height: height as u32,
                skins: vec![skin.to_vec()],
                indices: vec![0, 1, 2, 0, 2, 3],
                pose_size: 4,
                vertices: vec![
                    corner(0.0, 0.0),
                    corner(w, 0.0),
                    corner(w, h),
                    corner(0.0, h),
                ],
                frames: vec![Frame {
                    poses: 0..1,
                    ends: Vec::new(),
                }],
                ..Default::default()
            });
        }
    }
    Ok(out)
}

/// A picture that stands on its origin, twice as wide and high as `half`; it comes without its texels.
pub fn standing(size: [u32; 2], half: f32) -> Model {
    let [w, h] = size.map(|n| n as f32);
    let corner = |left: f32, up: f32, s: f32, t: f32| Vertex {
        at: [0.0, left, up],
        texel: [s, t],
        luxel: [0.0; 2],
    };
    Model {
        width: size[0],
        height: size[1],
        indices: vec![0, 1, 2, 0, 2, 3],
        pose_size: 4,
        vertices: vec![
            corner(half, 2.0 * half, 0.5, 0.5),
            corner(-half, 2.0 * half, w - 0.5, 0.5),
            corner(-half, 0.0, w - 0.5, h - 0.5),
            corner(half, 0.0, 0.5, h - 0.5),
        ],
        ..Default::default()
    }
}

/// A player's skin (`skins/NAME.pcx`), cut or filled up with 0 to a size. `None`: not one, or larger than QuakeWorld takes.
pub fn load_pcx(file: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let (head, mut data) = file.split_at_checked(128)?;
    let word = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
    if [head[0], head[2], head[3], head[65]] != [10, 1, 8, 1] || word(8) >= 320 || word(10) >= 200 {
        return None;
    }
    let w = word(8).checked_sub(word(4))? + 1;
    let h = word(10).checked_sub(word(6))? + 1;
    let stride = word(66);
    if stride < w {
        return None;
    }
    let (width, height) = (width as usize, height as usize);
    let mut out = vec![0; width * height];
    for y in 0..h {
        let mut x = 0;
        while x < stride {
            let (&first, rest) = data.split_first()?;
            data = rest;
            let (mut color, mut run) = (first, 1);
            if first & 0xc0 == 0xc0 {
                run = usize::from(first & 0x3f);
                (color, data) = data.split_first().map(|(&c, rest)| (c, rest))?;
            }
            for x in x..(x + run).min(stride) {
                if x < w && x < width && y < height {
                    out[y * width + x] = color;
                }
            }
            x += run;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(v: &[i32]) -> Vec<u8> {
        v.iter().flat_map(|i| i.to_le_bytes()).collect()
    }

    fn floats(v: &[f32]) -> Vec<u8> {
        v.iter().flat_map(|f| f.to_le_bytes()).collect()
    }

    /// Two triangles with an edge in common, one frame of one pose and one of two.
    fn model() -> Vec<u8> {
        let pose = |lift: u8| {
            let corners = [
                [0, 0, lift, 0],
                [4, 0, lift, 0],
                [4, 4, lift, 0],
                [0, 4, 0, 0],
            ];
            [vec![0; 24], corners.concat()].concat()
        };
        [
            b"IDPO".to_vec(),
            ints(&[6]),
            floats(&[1.0, 1.0, 2.0, 0.0, 0.0, -1.0]),
            vec![0; 16],
            ints(&[1, 8, 4, 4, 2, 2, 0, ROTATE as i32, 0]),
            ints(&[0]),
            (0..32).collect(),
            ints(&[1, 0, 0, 0, 3, 0, 0, 3, 3, 1, 0, 3]),
            ints(&[1, 0, 1, 2, 0, 0, 2, 3]),
            ints(&[0]),
            pose(1),
            ints(&[1, 2, 0, 0]),
            floats(&[0.1, 0.3]),
            pose(2),
            pose(3),
        ]
        .concat()
    }

    #[test]
    fn corners_are_joined_and_frames_take_turns() {
        let m = Model::load(&model()).unwrap();
        assert_eq!((m.flags, m.width, m.height), (ROTATE, 8, 4));
        // vertex 0 is on the seam: the triangle behind has it in the other half of the skin
        assert_eq!((m.indices.len(), m.pose_size, m.poses()), (6, 5, 3));
        assert_eq!(m.vertices[1].at, [4.0, 0.0, 1.0]);
        assert_eq!(m.vertices[3].texel, [4.5, 0.5]);
        assert_eq!([0.0, 0.2, 0.35].map(|t| m.pose(1, t)), [1, 2, 1]);
        assert_eq!([m.pose(0, 9.0), m.pose(7, 9.0), m.pose(-1, 9.0)], [0; 3]);
    }

    #[test]
    fn damaged_files_are_refused() {
        let good = model();
        for size in 0..good.len() {
            assert!(Model::load(&good[..size]).is_err(), "{size}");
        }
        for at in 0..good.len() {
            for value in [0, 1, 127, 255] {
                let mut bad = good.clone();
                bad[at] = value;
                if let Ok(m) = Model::load(&bad) {
                    assert!(m.indices.iter().all(|&i| (i as usize) < m.pose_size));
                    m.pose(1, 1.0);
                }
            }
        }
    }

    #[test]
    fn a_sprite_is_a_flat_model_per_frame() {
        let picture = |c: u8| [ints(&[-1, 1, 2, 2]), vec![c; 4]].concat();
        let file = [
            b"IDSP".to_vec(),
            ints(&[1, 0, 0, 0, 0, 2, 0, 0]),
            ints(&[0]),
            picture(7),
            ints(&[1, 2, 0, 0]),
            picture(8),
            picture(9),
        ]
        .concat();
        let all = load_sprite(&file).unwrap();
        assert_eq!([all[0].skins[0][0], all[1].skins[0][0]], [7, 8]);
        assert_eq!(all[0].vertices[0].at, [0.0, 1.0, 1.0]);
        for size in 0..file.len() {
            assert!(load_sprite(&file[..size]).is_err());
        }
    }

    #[test]
    fn a_skin_is_cut_to_size() {
        let mut head = [0u8; 128];
        for (at, v) in [(0, 10), (2, 1), (3, 8), (8, 2), (10, 1), (65, 1), (66, 4)] {
            head[at] = v;
        }
        let file = [&head[..], &[0xc3, 5, 6, 1, 2, 0xc1, 0xf0, 9]].concat();
        assert_eq!(load_pcx(&file, 4, 1), Some(vec![5, 5, 5, 0]));
        assert_eq!(load_pcx(&file, 3, 3).unwrap()[3..6], [1, 2, 0xf0]);
        assert_eq!(load_pcx(&file[..file.len() - 1], 4, 1), None);
    }
}
