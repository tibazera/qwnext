//! The models of Quake 3 (`.md3`), which the art packs have in place of Quake's, and how one takes the place of another.

use super::Vec3;
use super::bsp::Vertex;
use super::lumps::{f32_at, i32_at};
use super::mdl::{BadModel, Frame, MAX_CORNERS, Model, Result};

const HEADER: usize = 108;

/// `count` things of `size` bytes from `at` on.
fn part(file: &[u8], at: usize, count: usize, size: usize) -> Result<&[u8]> {
    let end = count.checked_mul(size).and_then(|len| at.checked_add(len));
    let found = end.and_then(|end| file.get(at..end));
    found.ok_or(BadModel("cut"))
}

fn count(n: i32, what: &'static str, most: usize) -> Result<usize> {
    let n = usize::try_from(n).unwrap_or(0);
    let good = (1..=most).contains(&n);
    good.then_some(n).ok_or(BadModel(what))
}

fn header(file: &[u8], at: usize) -> Result<&[u8]> {
    let head = part(file, at, 1, HEADER)?;
    let good = head.starts_with(b"IDP3");
    good.then_some(head).ok_or(BadModel("not a Quake 3 model"))
}

/// The model, whose skin is one white texel until its picture is found, and the picture that the file asks for, when it
/// names one. `texel` of its vertices goes from 0 to 1.
pub fn load(file: &[u8]) -> Result<(Model, Vec<u8>)> {
    let head = header(file, 0)?;
    if i32_at(head, 4) != 15 {
        return Err(BadModel("not a Quake 3 model"));
    }
    let frames = count(i32_at(head, 76), "frames", 1024)?;
    let surfaces = count(i32_at(head, 84), "surfaces", 32)?;
    let mut poses = vec![Vec::new(); frames];
    let mut asked = Vec::new();
    let mut total = 0;
    let mut at = i32_at(head, 100) as u32 as usize;
    for _ in 0..surfaces {
        let head = header(file, at)?;
        let number = |k: usize| i32_at(head, 72 + k * 4);
        if usize::try_from(number(0)) != Ok(frames) {
            return Err(BadModel("a surface with other frames"));
        }
        let vertices = count(number(2), "vertices", 65536)?;
        let corners = count(number(3), "triangles", 65536)? * 3;
        total += corners * frames;
        if total > MAX_CORNERS {
            return Err(BadModel("too large"));
        }
        let from = |k: usize| at.saturating_add(number(k) as u32 as usize);
        let indices = part(file, from(4), corners, 4)?.as_chunks::<4>().0;
        let texels = part(file, from(6), vertices, 8)?.as_chunks::<8>().0;
        let places = part(file, from(7), vertices * frames, 8)?;
        let places = places.as_chunks::<8>().0;
        if asked.is_empty()
            && number(1) > 0
            && let Ok(name) = part(file, from(5), 1, 64)
        {
            asked = name.split(|&c| c == 0).next().unwrap_or_default().to_vec();
        }
        for index in indices {
            let v = usize::try_from(i32_at(index, 0)).unwrap_or(usize::MAX);
            let texel = texels.get(v).ok_or(BadModel("vertex out of range"))?;
            let texel = [f32_at(texel, 0), f32_at(texel, 4)];
            for (pose, places) in poses.iter_mut().zip(places.chunks_exact(vertices)) {
                let p = &places[v];
                let part = |k: usize| f32::from(i16::from_le_bytes([p[k], p[k + 1]])) / 64.0;
                pose.push(Vertex {
                    at: [part(0), part(2), part(4)],
                    texel,
                    luxel: [0.0; 2],
                });
            }
        }
        at = from(8);
    }
    let mut model = Model {
        flags: i32_at(head, 72) as u32,
        width: 1,
        height: 1,
        skins: vec![vec![15]],
        pose_size: total / frames,
        vertices: poses.concat(),
        frames: one_each(frames),
        ..Default::default()
    };
    model.weld();
    Ok((model, asked))
}

/// Frames of one pose each.
fn one_each(count: usize) -> Vec<Frame> {
    let frame = |i| Frame {
        poses: i..i + 1,
        ends: Vec::new(),
    };
    (0..count as u32).map(frame).collect()
}

struct Bounds {
    low: Vec3,
    high: Vec3,
}

impl Bounds {
    /// Of the first frame.
    fn of(m: &Model) -> Bounds {
        let mut b = Bounds {
            low: [1e9; 3],
            high: [-1e9; 3],
        };
        for v in pose(m, 0) {
            for k in 0..3 {
                b.low[k] = b.low[k].min(v.at[k]);
                b.high[k] = b.high[k].max(v.at[k]);
            }
        }
        b
    }

    fn size(&self, k: usize) -> f32 {
        self.high[k] - self.low[k]
    }

    fn middle(&self, k: usize) -> f32 {
        (self.high[k] + self.low[k]) / 2.0
    }

    fn most(&self) -> f32 {
        self.size(0).max(self.size(1)).max(self.size(2)).max(0.01)
    }
}

fn pose(m: &Model, frame: usize) -> &[Vertex] {
    let first = m.frames.get(frame).map_or(0, |f| f.poses.start as usize);
    let at = first * m.pose_size;
    m.vertices.get(at..at + m.pose_size).unwrap_or_default()
}

/// Makes a model stand where the game's own stands: about its size and place, with a frame for each of its frames. One
/// that is still moves as the original does. `None`: it has some other number of frames.
pub fn fit(original: &Model, mut m: Model) -> Option<Model> {
    let frames = original.frames.len();
    let empty = original.pose_size == 0 || m.pose_size == 0;
    if empty || m.frames.len() != frames && m.frames.len() != 1 {
        return None;
    }
    let (want, have) = (Bounds::of(original), Bounds::of(&m));
    let mut scale = have.most() / want.most();
    // a skin made for this place stays as it is: Quake's guns go on behind the eye, where a skin has no need to
    let edge = 0.05 * want.most();
    let made = scale > 0.4
        && (0..3).all(|k| have.low[k] > want.low[k] - edge && have.high[k] < want.high[k] + edge);
    scale = if !made && !(0.8..=1.25).contains(&scale) {
        1.0 / scale
    } else {
        1.0
    };
    if !made {
        // nor much fatter: a skin never hides the view or makes a rocket easier to see
        for k in 0..3 {
            let room = 1.5 * want.size(k).max(0.25 * want.most());
            if have.size(k) * scale > room {
                scale = room / have.size(k);
            }
        }
    }
    let shift: Vec3 = std::array::from_fn(|k| {
        let off = want.middle(k) - have.middle(k) * scale;
        let moves = !made && (scale != 1.0 || off.abs() > 0.15 * want.most());
        if moves { off } else { 0.0 }
    });
    for v in &mut m.vertices {
        v.at = std::array::from_fn(|k| v.at[k] * scale + shift[k]);
    }
    if m.frames.len() == frames {
        return Some(m);
    }
    if m.pose_size.checked_mul(frames)? > MAX_CORNERS {
        return None;
    }
    let middle = |frame: usize| -> Vec3 {
        let pose = pose(original, frame);
        let mut sum = [0.0_f64; 3];
        for &i in &original.indices {
            (0..3).for_each(|k| sum[k] += f64::from(pose[i as usize].at[k]));
        }
        sum.map(|s| (s / original.indices.len().max(1) as f64) as f32)
    };
    let first = middle(0);
    let still = pose(&m, 0).to_vec();
    m.vertices = (0..frames)
        .flat_map(|frame| {
            let now = middle(frame);
            still.iter().map(move |v| Vertex {
                at: std::array::from_fn(|k| v.at[k] + now[k] - first[k]),
                ..*v
            })
        })
        .collect();
    m.frames = one_each(frames);
    Some(m)
}

/// What the game does with a model by its name stays: it spins and leaves a trail as the original does.
pub fn take_flags(m: &mut Model, original: Option<&Model>) {
    if let Some(original) = original {
        m.flags = original.flags;
    }
}

/// Of a skin of a model: what of it shines in the dark (`gl_lumatextures 0` takes it away).
pub fn shines(skin: &[u8]) -> bool {
    skin.iter().any(|c| (224..255).contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One triangle for each frame, moved by the number of the frame.
    pub fn file(frames: i32) -> Vec<u8> {
        let ints = |all: &[i32]| all.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        let mut out = b"IDP3".to_vec();
        out.extend(ints(&[15]));
        out.extend([0; 64]);
        out.extend(ints(&[8, frames, 0, 1, 0, 0, 0, 108, 0]));
        let mut surface = b"IDP3".to_vec();
        surface.extend([0; 68]);
        let end = 108 + 12 + 68 + 24 + 24 * frames;
        surface.extend(ints(&[frames, 1, 3, 1, 108, 120, 188, 212, end]));
        surface.extend(ints(&[0, 1, 2]));
        let mut name = b"progs/gun_0.jpg".to_vec();
        name.resize(68, 0);
        surface.extend(name);
        for st in [[0.0_f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
            surface.extend(st.iter().flat_map(|n| n.to_le_bytes()));
        }
        for f in 0..frames as i16 {
            for [x, y] in [[0, 0], [64, 0], [0, 64]] {
                let place = [x + f * 64, y, 0, 0];
                surface.extend(place.iter().flat_map(|n: &i16| n.to_le_bytes()));
            }
        }
        out.extend(surface);
        out
    }

    #[test]
    fn a_model_and_damaged_ones() {
        let good = file(2);
        let (m, asked) = load(&good).unwrap();
        assert_eq!(asked, b"progs/gun_0.jpg");
        assert_eq!((m.flags, m.frame_count(), m.pose_size), (8, 2, 3));
        assert_eq!(m.vertices[4].at, [2.0, 0.0, 0.0]);
        for cut in 0..good.len() {
            assert!(load(&good[..cut]).is_err());
        }
        for at in 0..good.len() {
            for new in [0, 127, 255] {
                let mut bad = good.clone();
                bad[at] = new;
                _ = load(&bad);
            }
        }
    }

    #[test]
    fn one_takes_the_place_of_another() {
        let (original, _) = load(&file(3)).unwrap();
        let (mut still, _) = load(&file(1)).unwrap();
        assert!(fit(&original, load(&file(2)).unwrap().0).is_none());
        // made ten times too large: as large as the original, and it moves with it
        still
            .vertices
            .iter_mut()
            .for_each(|v| v.at = v.at.map(|n| n * 10.0));
        let made = fit(&original, still).unwrap();
        assert_eq!(made.frame_count(), 3);
        assert!((made.vertices[1].at[0] - 1.0).abs() < 1e-4);
        assert!((made.vertices[7].at[0] - 3.0).abs() < 1e-4);
    }
}
