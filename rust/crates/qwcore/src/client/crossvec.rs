//! The crosshair drawn from numbers (`crosshairvec_*`, as in unezQuake): lines, a dot and rings, smooth at any size.

use super::config::Config;

/// Shares of half the picture, but for the angles (degrees) and the number of segments; and the most of each.
const PARTS: [(&str, f32); 14] = [
    ("up", 1.0),
    ("down", 1.0),
    ("left", 1.0),
    ("right", 1.0),
    ("gap", 0.95),
    ("thickness", 1.0),
    ("dot", 1.0),
    ("ring", 1.0),
    ("innerring", 1.0),
    ("rotate", 360.0),
    ("segments", 64.0),
    ("segmentgap", 0.95),
    ("segmentrotate", 360.0),
    ("outline", 0.5),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape([f32; PARTS.len()]);

/// One pixel of ramp; below 0 is inside.
fn edge(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

impl Shape {
    pub fn of(c: &Config) -> Shape {
        Shape(PARTS.map(|(name, most)| {
            let least = if most > 64.0 { -most } else { 0.0 };
            let value = c.number(&format!("crosshairvec_{name}"));
            if value.is_finite() {
                value.clamp(least, most)
            } else {
                0.0
            }
        }))
    }

    /// How much of the pixel at `x`, `y` from the middle it covers, once it grew by `grow` pixels.
    fn covers(&self, half: f32, x: f32, y: f32, grow: f32) -> f32 {
        let [
            up,
            down,
            left,
            right,
            gap,
            thick,
            dot,
            ring,
            inner_ring,
            rotate,
            segments,
            segment_gap,
            segment_turn,
            _,
        ] = self.0;
        let stroke = thick.max(0.01) * half / 2.0;
        let inner = gap * half;
        let (sin, cos) = rotate.to_radians().sin_cos();
        let far = x.hypot(y);
        let (lx, ly) = (x * cos + y * sin, y * cos - x * sin);
        let mut c = if dot > 0.0 {
            edge(far - dot * half / 2.0 - grow)
        } else {
            0.0
        };
        for (length, along, across) in [
            (up, -ly, lx),
            (down, ly, lx),
            (left, -lx, ly),
            (right, lx, ly),
        ] {
            let tip = (inner + length * half).min(half - 1.0);
            if length <= 0.0 || tip <= inner {
                continue;
            }
            let qx = (along - (inner + tip) / 2.0).abs() - (tip - inner) / 2.0 - grow;
            let qy = across.abs() - stroke - grow;
            c = c.max(edge(qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)));
        }
        let period = if segments >= 1.0 {
            std::f32::consts::TAU / segments.floor()
        } else {
            0.0
        };
        let lit = period / 2.0 * (1.0 - segment_gap);
        for ring in [ring, inner_ring] {
            let r = (ring * half).min(half - stroke - 1.0);
            if ring <= 0.0 || r <= 0.0 {
                continue;
            }
            let mut part = edge((far - r).abs() - stroke - grow);
            // shorter than two pixels: whole
            if period > 0.0 && lit * r >= 1.0 {
                let a = y.atan2(x) - segment_turn.to_radians();
                let off = (a - period * (a / period + 0.5).floor()).abs();
                part *= edge((off - lit) * r - grow);
            }
            c = c.max(part);
        }
        c
    }

    /// `size` by `size` opacities. `rim`: only the outline, nothing under the shape itself.
    pub fn draw(&self, size: u32, rim: bool) -> Vec<u8> {
        let size = size.clamp(8, 512);
        let half = size as f32 / 2.0;
        let grow = self.0[PARTS.len() - 1] * half;
        let at = |i: u32| {
            let [x, y] = [i % size, i / size].map(|n| n as f32 + 0.5 - half);
            let shape = self.covers(half, x, y, 0.0);
            let seen = if rim {
                self.covers(half, x, y, grow) * (1.0 - shape)
            } else {
                shape
            };
            (seen * 255.0 + 0.5) as u8
        };
        (0..size * size).map(at).collect()
    }

    pub fn has_rim(&self) -> bool {
        self.0[PARTS.len() - 1] > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_and_its_turn() {
        let mut c = Config::default();
        for name in ["up", "down", "ring"] {
            c.set(&format!("crosshairvec_{name}"), "0");
        }
        c.set("crosshairvec_gap", "0.2");
        c.set("crosshairvec_left", "0.6");
        c.set("crosshairvec_right", "0.6");
        let size = 64;
        let seen = |c: &Config, x: usize, y: usize| Shape::of(c).draw(size, false)[y * 64 + x];
        assert_eq!(
            (seen(&c, 50, 32), seen(&c, 32, 32), seen(&c, 32, 50)),
            (255, 0, 0)
        );
        c.set("crosshairvec_rotate", "90");
        assert_eq!((seen(&c, 50, 32), seen(&c, 32, 50)), (0, 255));
        let rim = Shape::of(&c).draw(size, true);
        assert!(rim[50 * 64 + 32] == 0 && rim.iter().any(|a| *a == 255));
        c.set("crosshairvec_ring", "0.9");
        c.set("crosshairvec_segments", "4");
        let all = Shape::of(&c).draw(size, false);
        assert!(all.iter().filter(|a| **a > 0).count() > 100);
    }
}
