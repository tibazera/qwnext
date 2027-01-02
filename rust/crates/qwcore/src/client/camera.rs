//! Quake axes to column-major Vulkan clip coordinates.
use crate::world::collision::{Vec3, dot};
use std::f32::consts::PI;

pub type Mat4 = [f32; 16];
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub origin: Vec3,
    pub angles: Vec3,
    pub fov_x: f32,
    pub time: f32,
    pub reach: f32,
    pub wet: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: [0.; 3],
            angles: [0.; 3],
            fov_x: 90.,
            time: 0.,
            reach: 16384.,
            wet: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Beside,
    Small,
    Above,
}

#[derive(Clone, Copy, Debug)]
pub struct SplitLook {
    pub kind: Kind,
    pub left: bool,
    pub top: bool,
    pub size: f32,
}

impl Default for SplitLook {
    fn default() -> Self {
        Self {
            kind: Kind::Beside,
            left: false,
            top: false,
            size: 0.25,
        }
    }
}

pub fn view_part(k: u32, n: u32, w: u32, h: u32, look: &SplitLook) -> [u32; 4] {
    if n < 2 || w < 8 || h < 8 {
        return [0, 0, w, h];
    }
    if look.kind == Kind::Small {
        if k == 0 {
            return [0, 0, w, h];
        }
        let edge = h / 50;
        let room = h.wrapping_sub(edge.wrapping_mul(n)) / (n - 1);
        let ch = ((h as f32 * look.size.clamp(0.1, 0.5)) as u32)
            .min(room)
            .max(1);
        let cw = ((u64::from(ch) * u64::from(w) / u64::from(h)) as u32).max(1);
        let down = edge.wrapping_add((k - 1).wrapping_mul(ch + edge));
        return [
            if look.left {
                edge
            } else {
                w.wrapping_sub(edge).wrapping_sub(cw)
            },
            if look.top {
                down
            } else {
                h.wrapping_sub(down).wrapping_sub(ch)
            },
            cw,
            ch,
        ];
    }
    let gap = 1 + h / 720;
    let ch = (h - gap) / 2;
    if look.kind == Kind::Above && n == 2 {
        return [0, if k == 0 { 0 } else { h - ch }, w, ch];
    }
    let cw = w.wrapping_sub(gap) / 2;
    let ch = if n > 2 { ch } else { h };
    [
        if k % 2 == 1 { w.wrapping_sub(cw) } else { 0 },
        if k / 2 != 0 { h - ch } else { 0 },
        cw,
        ch,
    ]
}

fn tangent(fov: f32) -> f32 {
    (fov * PI / 360.).tan()
}

pub fn part_fov(fov_x: f32, whole: f32, part: f32) -> f32 {
    (tangent(fov_x) * part / whole).atan() * 360. / PI
}

pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [0.; 16];
    for c in 0..4 {
        for row in 0..4 {
            for k in 0..4 {
                r[c * 4 + row] += a[k * 4 + row] * b[c * 4 + k];
            }
        }
    }
    r
}

pub fn angle_vectors(a: Vec3) -> [Vec3; 3] {
    let [(sp, cp), (sy, cy), (sr, cr)] = a.map(|v| (v * (PI / 180.)).sin_cos());
    [
        [cp * cy, cp * sy, -sp],
        [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp],
        [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp],
    ]
}

fn projection(c: &Camera, aspect: f32) -> [f32; 4] {
    let tx = tangent(c.fov_x);
    [
        tx,
        tx / aspect,
        c.reach / (c.reach - 4.),
        -4. * c.reach / (c.reach - 4.),
    ]
}

pub fn view_projection(c: &Camera, aspect: f32) -> Mat4 {
    let [f, r, u] = angle_vectors(c.angles);
    let view = [
        r[0],
        -u[0],
        f[0],
        0.,
        r[1],
        -u[1],
        f[1],
        0.,
        r[2],
        -u[2],
        f[2],
        0.,
        -dot(&r, &c.origin),
        dot(&u, &c.origin),
        -dot(&f, &c.origin),
        1.,
    ];
    let [tx, ty, a, b] = projection(c, aspect);
    mul(
        &[
            1. / tx,
            0.,
            0.,
            0.,
            0.,
            1. / ty,
            0.,
            0.,
            0.,
            0.,
            a,
            1.,
            0.,
            0.,
            b,
            0.,
        ],
        &view,
    )
}

pub fn from_picture(c: &Camera, aspect: f32) -> Mat4 {
    let [f, r, u] = angle_vectors(c.angles);
    let [tx, ty, a, b] = projection(c, aspect);
    [
        r[0] * tx,
        r[1] * tx,
        r[2] * tx,
        0.,
        -u[0] * ty,
        -u[1] * ty,
        -u[2] * ty,
        0.,
        0.,
        0.,
        0.,
        1. / b,
        f[0],
        f[1],
        f[2],
        -a / b,
    ]
}

#[derive(Clone, Copy, Debug)]
pub struct Wide {
    pub d: f32,
    pub tx: f32,
    pub edge: f32,
}

impl Wide {
    pub fn new(d: f32, fov_x: f32) -> Self {
        let tx = tangent(fov_x);
        let c = 1. / (1. + tx * tx).sqrt();
        Self {
            d,
            tx,
            edge: (d + 1.) * tx * c / (d + c),
        }
    }

    pub fn zoom(&self) -> f32 {
        self.tx / self.edge
    }

    pub fn place(&self, u: f32, v: f32) -> [f32; 2] {
        let c = 1. / (1. + u * u).sqrt();
        let s = (self.d + 1.) / (self.d + c);
        [s * u * c / self.edge, s * v * c / self.edge]
    }
}
