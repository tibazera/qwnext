use super::*;
use std::f64::consts::PI;
mod format;

// Local equivalents of srand(1) and rand(), independent of other clients.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub struct Random(u32);
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
#[allow(clippy::new_without_default)]
impl Random {
    pub fn new() -> Self {
        Self(1)
    }
    pub fn draw(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(214013).wrapping_add(2531011);
        self.0 >> 16
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub struct Random([u32; 31], usize);
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(clippy::new_without_default)]
impl Random {
    pub fn new() -> Self {
        let mut state = Self([1; 31], 0);
        for k in 1..31 {
            state.0[k] = (16807 * u64::from(state.0[k - 1]) % 2147483647) as u32;
        }
        for _ in 0..310 {
            state.draw();
        }
        state
    }
    pub fn draw(&mut self) -> u32 {
        let k = (self.1 + 3) % 31;
        self.0[k] = self.0[k].wrapping_add(self.0[self.1]);
        self.1 = (self.1 + 1) % 31;
        self.0[k] >> 1
    }
}

fn ftos(x: f32) -> String {
    if x == int(x) as f32 {
        return int(x).to_string();
    }
    if x.is_nan() {
        return "nan".into();
    }
    if !x.is_finite() {
        return x.to_string();
    }
    let bits = x.abs().to_bits();
    let exp = if bits >> 23 == 0 {
        -118 - bits.leading_zeros() as i32
    } else {
        (bits >> 23) as i32 - 127
    };
    let digits = 8 - (exp as f32 * std::f32::consts::LOG10_2) as i32;
    if digits <= 0 {
        return format!("{x:.0}");
    }
    format!("{x:.prec$}", prec = digits.min(60) as usize)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn tokenize(mut s: &[u8]) -> Vec<Vec<u8>> {
    let single = |c| b"{}()[]':,;".contains(&c);
    let mut tokens = vec![];
    while let Some((&c, rest)) = s.split_first() {
        if tokens.len() == 128 {
            break;
        }
        s = rest;
        if c <= b' ' {
            continue;
        }
        if c == b'/' && s.starts_with(b"/") {
            s = &s[s.iter().position(|&v| v == b'\n').unwrap_or(s.len())..];
            continue;
        }
        let mut t = vec![];
        if c == b'"' || c == b'\'' {
            while let Some((&v, r)) = s.split_first() {
                s = r;
                if v == c {
                    if !s.starts_with(&[c]) {
                        break;
                    }
                    s = &s[1..]
                }
                t.push(v)
            }
        } else {
            t.push(c);
            if !single(c) {
                while let Some((&v, r)) = s.split_first() {
                    if v <= b' ' || single(v) {
                        break;
                    }
                    t.push(v);
                    s = r
                }
            }
        }
        tokens.push(t)
    }
    tokens
}

impl<H> Vm<H> {
    pub fn add_pure_builtins(&mut self) {
        for n in [
            1, 7, 9, 10, 12, 13, 14, 15, 26, 27, 36, 37, 38, 43, 51, 60, 61, 62, 81, 94, 95, 96,
            97, 98, 102, 114, 115, 116, 118, 119, 221, 441, 442, 471, 472, 473, 474, 475, 627,
        ] {
            self.builtins.insert(n, Self::pure);
        }
    }
    fn pure(&mut self, _ctx: &mut Context<'_, '_, H>, n: i32) -> Result<()> {
        let [x, y, z] = self.v(arg(0))?;
        let b = self.f(arg(1))?;
        let c = self.f(arg(2))?;
        let value = match n {
            1 => {
                let (sp, cp) = (f64::from(x) * PI / 180.).sin_cos();
                let (sy, cy) = (f64::from(y) * PI / 180.).sin_cos();
                let (sr, cr) = (f64::from(z) * PI / 180.).sin_cos();
                for (name, v) in [
                    (b"v_forward".as_slice(), [cp * cy, cp * sy, -sp]),
                    (
                        b"v_right",
                        [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp],
                    ),
                    (
                        b"v_up",
                        [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp],
                    ),
                ] {
                    let g = self.global(name);
                    if g >= 0 {
                        self.set_v(g, v.map(|v| v as f32))?
                    }
                }
                return Ok(());
            }
            7 => {
                let r = ((self.random.draw() & 0x7fff) as f32 + 0.5) / 32768.;
                match self.argc {
                    0 => r,
                    1 => r * x,
                    _ => x + r * (b - x),
                }
            }
            9 | 12 => {
                let len = (x * x + y * y + z * z).sqrt();
                if n == 9 {
                    return self.set_v(
                        RETURN,
                        if len > 0. {
                            [x / len, y / len, z / len]
                        } else {
                            [0.; 3]
                        },
                    );
                }
                len
            }
            10 | 115 | 118 => {
                let mut out = vec![];
                for p in 0..self.argc {
                    let s = self.s(arg(p))?;
                    if s.len() > MAX_BYTES - out.len() {
                        return Err(self.bad("out of string memory"));
                    }
                    out.extend_from_slice(s)
                }
                if n == 10 {
                    return Err(error(format!("error(): {}", display(&out))));
                }
                return self.set_s(RETURN, out);
            }
            13 => {
                let a = (f64::from(y.atan2(x) * 180.) / PI) as f32;
                let a = a.trunc();
                if a < 0. { a + 360. } else { a }
            }
            14 => {
                let e = self.spawn()?;
                return self.set_i(RETURN, e);
            }
            15 => return self.remove(self.i(arg(0))?),
            26 => return self.set_s(RETURN, ftos(x).into_bytes()),
            27 => {
                return self.set_s(
                    RETURN,
                    format!("'{x:.6} {y:.6} {z:.6}'")
                        .replace("NaN", "nan")
                        .into_bytes(),
                );
            }
            36 => {
                if x > 0. {
                    (x + 0.5).floor()
                } else {
                    (x - 0.5).ceil()
                }
            }
            37 => x.floor(),
            38 => x.ceil(),
            43 => x.abs(),
            51 => {
                if x == 0. && y == 0. {
                    return self.set_v(RETURN, [if z > 0. { 90. } else { 270. }, 0., 0.]);
                }
                let degrees = |a: f32| {
                    let v = f64::from(a * 180.) / PI;
                    if v < 0. { (v + 360.) as f32 } else { v as f32 }
                };
                return self.set_v(
                    RETURN,
                    [degrees(z.atan2(x.hypot(y))), degrees(y.atan2(x)), 0.],
                );
            }
            60 => x.sin(),
            61 => x.cos(),
            62 => {
                if x > 0. {
                    x.sqrt()
                } else {
                    0.
                }
            }
            81 => format::stof(self.s(arg(0))?),
            94 | 95 => {
                let mut v = x;
                for p in 1..self.argc {
                    let t = self.f(arg(p))?;
                    if (n == 94 && t < v) || (n == 95 && t > v) {
                        v = t
                    }
                }
                v
            }
            96 => {
                if b < x {
                    x
                } else if b > c {
                    c
                } else {
                    b
                }
            }
            97 => x.powf(b),
            98 => {
                let field = self.i(arg(1))?;
                let want = self.i(arg(2))?;
                let mut e = self.i(arg(0))?.wrapping_add(1);
                while e > 0 && e < self.edict_count() {
                    if self.alive(e) && self.ei(e, field)? == want {
                        return self.set_i(RETURN, e);
                    }
                    e += 1
                }
                return self.set_i(RETURN, 0);
            }
            102 => x - 360. * (x / 360.).floor(),
            114 => self.s(arg(0))?.len() as f32,
            116 => {
                let s = self.s(arg(0))?;
                let size = s.len() as i64;
                let mut start = i64::from(int(b));
                let mut len = i64::from(int(c));
                if start < 0 {
                    start += size
                }
                if len < 0 {
                    len = size - start + len + 1
                }
                start = start.clamp(0, size);
                return self.set_s(
                    RETURN,
                    s[start as usize..(start + len.max(0)).min(size) as usize].to_vec(),
                );
            }
            119 => return Ok(()),
            221 => {
                let s = self.s(arg(0))?;
                let start = if self.argc > 2 { int(c) as usize } else { 0 };
                if let Some(rest) = s.get(start..) {
                    let t = self.s(arg(1))?;
                    if t.is_empty() {
                        start as f32
                    } else {
                        rest.windows(t.len())
                            .position(|w| w == t)
                            .map_or(-1., |k| (start + k) as f32)
                    }
                } else {
                    -1.
                }
            }
            441 => {
                self.tokens = tokenize(self.s(arg(0))?);
                self.tokens.len() as f32
            }
            442 => {
                let mut p = int(x);
                if p < 0 {
                    p += self.tokens.len() as i32
                }
                return self.set_s(
                    RETURN,
                    self.tokens.get(p as usize).cloned().unwrap_or_default(),
                );
            }
            471 => x.asin(),
            472 => x.acos(),
            473 => x.atan(),
            474 => x.atan2(b),
            475 => x.tan(),
            627 => return self.set_s(RETURN, format::sprintf(self)?),
            _ => return Err(self.bad("unknown builtin")),
        };
        self.set_f(RETURN, value)
    }
}
