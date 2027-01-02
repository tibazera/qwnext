//! From the world to the picture. Quake: x forward, y left, z up, pitch down. The picture, as Vulkan has it: x right, y down,
//! depth from 0 to 1.

use crate::world::Vec3;

/// By columns, as GLSL has it.
pub type Mat4 = [f32; 16];

const NEAR: f32 = 4.0;
const FAR: f32 = 16384.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub origin: Vec3,
    /// Pitch, yaw and roll in degrees.
    pub angles: Vec3,
    /// From side to side, in degrees.
    pub fov: f32,
    /// Moves the water and the sky.
    pub time: f64,
}

/// `AngleVectors`: forward, right and up.
pub fn axes(angles: Vec3) -> [Vec3; 3] {
    let [(sp, cp), (sy, cy), (sr, cr)] = angles.map(|a| a.to_radians().sin_cos());
    [
        [cp * cy, cp * sy, -sp],
        [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp],
        [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp],
    ]
}

pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Camera {
    pub fn matrix(&self, aspect: f32) -> Mat4 {
        let [f, r, u] = axes(self.angles);
        let o = self.origin;
        let tx = (self.fov / 2.0).to_radians().tan();
        let ty = tx / aspect;
        let depth = FAR / (FAR - NEAR);
        #[rustfmt::skip]
        let view = [
            r[0], -u[0], f[0], 0.0,
            r[1], -u[1], f[1], 0.0,
            r[2], -u[2], f[2], 0.0,
            -dot(r, o), dot(u, o), -dot(f, o), 1.0,
        ];
        #[rustfmt::skip]
        let lens = [
            1.0 / tx, 0.0, 0.0, 0.0,
            0.0, 1.0 / ty, 0.0, 0.0,
            0.0, 0.0, depth, 1.0,
            0.0, 0.0, -NEAR * depth, 0.0,
        ];
        mul(&lens, &view)
    }
}

/// Split screen: the place of view `k` of `parts` in a picture, in pixels: x, y, width and height. Two are side by side, more
/// are in a square, with a thin line between them.
pub fn view_part(k: usize, parts: usize, [w, h]: [u32; 2]) -> [u32; 4] {
    if parts < 2 || w < 8 || h < 8 {
        return [0, 0, w, h];
    }
    let gap = 1 + h / 720;
    let wide = (w - gap) / 2;
    let high = if parts > 2 { (h - gap) / 2 } else { h };
    let x = if k % 2 == 1 { w - wide } else { 0 };
    let y = if parts > 2 && k / 2 % 2 == 1 {
        h - high
    } else {
        0
    };
    [x, y, wide, high]
}

/// The field of view of a part, so that what is seen from top to bottom stays as in the whole. Width over height of both.
pub fn part_fov(fov: f32, whole: f32, part: f32) -> f32 {
    let half = (fov / 2.0).to_radians().tan() * part / whole;
    2.0 * half.atan().to_degrees()
}

/// GLQuake's `R_RotateForEntity`: where a model stands. Its pitch goes the other way than the camera's.
pub fn placed(origin: Vec3, angles: Vec3) -> Mat4 {
    let [f, r, u] = axes([-angles[0], angles[1], angles[2]]);
    // a model's y is to the left
    #[rustfmt::skip]
    let m = [
        f[0], f[1], f[2], 0.0,
        -r[0], -r[1], -r[2], 0.0,
        u[0], u[1], u[2], 0.0,
        origin[0], origin[1], origin[2], 1.0,
    ];
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(m: &Mat4, p: Vec3) -> [f32; 4] {
        std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i])
    }

    #[test]
    fn what_is_ahead_left_and_up_goes_there() {
        let camera = Camera {
            origin: [10.0, 0.0, 0.0],
            angles: [0.0, 90.0, 0.0],
            fov: 90.0,
            time: 0.0,
        };
        // looking along y: x is to the right
        let m = camera.matrix(2.0);
        let p = apply(&m, [60.0, 100.0, 25.0]);
        let [x, y, depth] = [0, 1, 2].map(|k| p[k] / p[3]);
        assert!((x - 0.5).abs() < 1e-4 && (y + 0.5).abs() < 1e-4);
        assert!((0.9..1.0).contains(&depth));
    }

    #[test]
    fn views_share_the_picture() {
        let all = |n| (0..n).map(move |k| view_part(k, n, [1280, 720]));
        assert_eq!(all(1).collect::<Vec<_>>(), [[0, 0, 1280, 720]]);
        assert_eq!(
            all(2).collect::<Vec<_>>(),
            [[0, 0, 639, 720], [641, 0, 639, 720]]
        );
        assert_eq!(all(4).last(), Some([641, 361, 639, 359]));
        assert_eq!(view_part(3, 4, [5, 5]), [0, 0, 5, 5]);
        assert!((part_fov(90.0, 2.0, 1.0) - 53.130_1).abs() < 1e-3);
    }

    #[test]
    fn a_model_turns_to_its_left() {
        let at = apply(&placed([1.0, 2.0, 3.0], [0.0, 90.0, 0.0]), [5.0, 0.0, 0.0]);
        assert!((at[1] - 7.0).abs() < 1e-4 && (at[0] - 1.0).abs() < 1e-4);
        let up = apply(&placed([0.0; 3], [30.0, 0.0, 0.0]), [5.0, 0.0, 0.0]);
        assert!((up[2] - 2.5).abs() < 1e-4);
    }
}
