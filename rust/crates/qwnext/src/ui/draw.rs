//! Lines, circles and triangles, and pictures made by the program: for what is drawn and not laid out.

use std::f32::consts::TAU;

use qwrender::{Corner, Renderer};

use super::{ATLAS, Ui, multiplied};
use crate::Failure;

/// Sides of a circle.
const SIDES: usize = 24;

impl Ui {
    /// Its corners in points, each with its colour.
    pub fn triangle(&mut self, at: [[f32; 2]; 3], colors: [u32; 3]) {
        let white = 1.5 / ATLAS as f32;
        let corner = |i: usize| Corner {
            at: at[i].map(|n| n * self.scale),
            texel: [white; 2],
            depth: 0.0,
            color: multiplied(colors[i]),
        };
        let all = [corner(0), corner(1), corner(2)];
        if all.iter().all(|c| c.at.iter().all(|n| n.is_finite())) {
            self.out.triangles(self.atlas, &all);
        }
    }

    /// Its edges fade over a pixel, or a slanted line would look like stairs.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: u32) {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let long = x.hypot(y);
        if !long.is_finite() || long < 0.01 {
            return;
        }
        let half = width * self.scale / 2.0;
        let (inner, outer) = ((half - 0.5).max(0.0), half + 0.5);
        let (inner, outer) = (inner / self.scale, outer / self.scale);
        let (nx, ny) = (-y / long, x / long);
        let side = |p: [f32; 2], by: f32| [p[0] + nx * by, p[1] + ny * by];
        let clear = color & !0xff;
        let edges = [
            (-outer, clear),
            (-inner, color),
            (inner, color),
            (outer, clear),
        ];
        for pair in edges.windows(2) {
            let [(p, pc), (q, qc)] = [pair[0], pair[1]];
            self.triangle([side(a, p), side(b, p), side(b, q)], [pc, pc, qc]);
            self.triangle([side(a, p), side(b, q), side(a, q)], [pc, qc, qc]);
        }
    }

    pub fn ring(&mut self, [x, y]: [f32; 2], radius: f32, width: f32, color: u32) {
        let at = |i: usize| {
            let (s, c) = (TAU * i as f32 / SIDES as f32).sin_cos();
            [x + c * radius, y + s * radius]
        };
        for i in 0..SIDES {
            self.line(at(i), at(i + 1), width, color);
        }
    }

    pub fn dot(&mut self, [x, y]: [f32; 2], radius: f32, color: u32) {
        self.round(
            [x - radius, y - radius, 2.0 * radius, 2.0 * radius],
            radius,
            color,
        );
    }

    /// `way`: of length 1.
    pub fn arrow(&mut self, at: [f32; 2], way: [f32; 2], long: f32, width: f32, color: u32) {
        let ([x, y], [dx, dy], head) = (at, way, width * 4.0);
        let end = [x + dx * long, y + dy * long];
        let neck = [end[0] - dx * head * 0.8, end[1] - dy * head * 0.8];
        self.line(at, neck, width, color);
        let wing = |side: f32| {
            [
                end[0] - dx * head - dy * head * side,
                end[1] - dy * head + dx * head * side,
            ]
        };
        self.triangle([end, wing(0.55), wing(-0.55)], [color; 3]);
    }

    /// A picture that the program made, RGBA, under a name for [`Ui::image`]. Given again, it takes the place of the last.
    pub fn give(&mut self, name: &str, size: [u32; 2], rgba: Vec<u8>) {
        let whole = size[0] as usize * size[1] as usize * 4;
        if whole > 0 && rgba.len() == whole {
            self.given.push((name.to_owned(), size, rgba));
        }
    }

    pub(super) fn take_given(&mut self, r: &mut Renderer) -> Result<(), Failure> {
        for (name, size, mut rgba) in self.given.drain(..) {
            for texel in rgba.as_chunks_mut::<4>().0 {
                *texel = multiplied(u32::from_be_bytes(*texel));
            }
            let wide = size.map(|n| n as f32);
            match self.pictures.get(&name) {
                Some(Some((id, old))) if *old == wide => {
                    r.update_picture(*id, [0, 0, size[0], size[1]], &rgba);
                }
                _ => {
                    let id = r.add_picture(size, rgba)?;
                    self.pictures.insert(name, Some((id, wide)));
                }
            }
        }
        Ok(())
    }
}
