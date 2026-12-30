//! Models that are ours: made here, or made of those of Quake.

use super::bsp::Vertex;
use super::mdl::Model;
use super::texture::shines;

/// Lightning, in place of `progs/bolt.mdl` (`r_shaftlook`).
pub const BOLT: &[u8] = b"progs/bolt.ours";
/// The torch, whose fire the effects draw.
pub const TORCH: &[u8] = b"progs/flame.mdl without fire";

/// 30 units of lightning along x, and its skin of 2x1 texels: a thin core that starts and ends on the axis, so that any turn
/// of the next piece joins it, and two finer threads around it.
pub fn bolt() -> (Model, [u32; 2], Vec<u8>) {
    const SIDES: usize = 5;
    const CORE: &[[f32; 3]] = &[
        [0.0, 0.0, 0.0],
        [3.0, 0.9, -0.5],
        [7.0, -0.8, 0.6],
        [11.0, 0.5, 1.2],
        [15.0, 1.1, -0.7],
        [19.0, -0.9, -0.9],
        [23.0, -0.4, 1.0],
        [27.0, 0.8, 0.3],
        [30.0, 0.0, 0.0],
    ];
    const LEFT: &[[f32; 3]] = &[
        [0.0, 0.0, 0.0],
        [4.0, -1.6, 1.8],
        [9.0, -2.7, 0.4],
        [13.0, -1.2, 2.3],
        [18.0, -2.4, 1.0],
        [24.0, -0.9, 2.0],
        [30.0, 0.0, 0.0],
    ];
    const RIGHT: &[[f32; 3]] = &[
        [0.0, 0.0, 0.0],
        [5.0, 2.0, -1.2],
        [10.0, 1.1, -2.6],
        [16.0, 2.7, -1.4],
        [21.0, 1.3, -2.2],
        [26.0, 1.8, -0.6],
        [30.0, 0.0, 0.0],
    ];
    let mut vertices = Vec::new();
    for (path, thick, s) in [(CORE, 0.5, 0.5), (LEFT, 0.18, 1.5), (RIGHT, 0.18, 1.5)] {
        let ring = |at: [f32; 3], side: usize| {
            let (sin, cos) =
                ((side % SIDES) as f32 * std::f32::consts::TAU / SIDES as f32).sin_cos();
            let end = at[0] <= 0.0 || at[0] >= 30.0;
            let r = if end || thick > 0.3 {
                thick
            } else {
                thick * 0.8
            };
            Vertex {
                at: [at[0], at[1] + r * cos, at[2] + r * sin],
                // the colour is one along it, but a texture that is read at one point has no size to filter by
                texel: [s, at[0] / 30.0],
                luxel: [0.0; 2],
            }
        };
        for part in path.windows(2) {
            for k in 0..SIDES {
                let (a, b) = (part[0], part[1]);
                vertices.extend(
                    [(a, k), (a, k + 1), (b, k), (b, k), (a, k + 1), (b, k + 1)]
                        .map(|(at, k)| ring(at, k)),
                );
            }
        }
    }
    let model = Model {
        width: 2,
        height: 1,
        indices: (0..vertices.len() as u32).collect(),
        pose_size: vertices.len(),
        vertices,
        ..Default::default()
    };
    (model, [2, 1], vec![176, 218, 255, 255, 88, 168, 255, 255])
}

/// Leaves out every triangle with a corner that shines.
pub fn without_fire(model: &mut Model) {
    let (Some(skin), true) = (model.skins.first(), model.width > 0 && model.height > 0) else {
        return;
    };
    let lit = |i: &u32| {
        let Some(v) = model.vertices.get(*i as usize) else {
            return true;
        };
        let within = |at: f32, size: u32| at.clamp(0.0, size as f32 - 1.0) as usize;
        let at = within(v.texel[1], model.height) * model.width as usize
            + within(v.texel[0], model.width);
        skin.get(at).is_some_and(|&c| shines(c))
    };
    let whole = model.indices.as_chunks::<3>().0.iter();
    model.indices = whole
        .filter(|t| !t.iter().any(lit))
        .flatten()
        .copied()
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bolt_goes_from_end_to_end() {
        let (m, size, skin) = bolt();
        assert_eq!(m.indices.len(), (8 + 6 + 6) * 5 * 6);
        assert_eq!((size, skin.len(), m.poses()), ([2, 1], 8, 1));
        let ends = m.vertices.iter().map(|v| v.at[0]);
        assert_eq!(
            (ends.clone().fold(9.0, f32::min), ends.fold(9.0, f32::max)),
            (0.0, 30.0)
        );
    }

    #[test]
    fn a_torch_loses_its_fire() {
        let corner = |s: f32| Vertex {
            texel: [s, 0.0],
            ..Default::default()
        };
        let mut m = Model {
            width: 2,
            height: 1,
            skins: vec![vec![5, 230]],
            indices: vec![0, 1, 2, 0, 1, 3],
            pose_size: 4,
            vertices: vec![corner(0.0), corner(0.5), corner(-3.0), corner(1.0)],
            ..Default::default()
        };
        without_fire(&mut m);
        assert_eq!(m.indices, [0, 1, 2]);
    }
}
