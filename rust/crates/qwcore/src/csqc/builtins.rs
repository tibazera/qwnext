//! The builtins that need nothing of the game: maths, strings, entities. Numbers and behaviour as in ezQuake and FTE.

use std::f64::consts::PI;

use super::vm::{Fault, RETURN, Vector, Vm, arg, whole};
use crate::client::script::from_bytes;
use crate::scan::Scan;

/// Characters in the result of a `sprintf`, and words that `tokenize` takes.
const LONGEST: usize = 65536;
const MOST_WORDS: usize = 128;

/// What stays from one call to the next.
pub struct Pure {
    words: Vec<Vec<u8>>,
    dice: u32,
}

impl Default for Pure {
    fn default() -> Self {
        Pure {
            words: Vec::new(),
            dice: 0x2545_f491,
        }
    }
}

fn length(v: Vector) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// `floor(log2(x))` of a number that is not 0.
fn exponent(x: f32) -> i32 {
    let bits = x.to_bits() & 0x7fff_ffff;
    match bits >> 23 {
        0 => -118 - bits.leading_zeros() as i32,
        e => e as i32 - 127,
    }
}

/// As short as it can be, with the digits that a float has.
fn ftos(x: f32) -> String {
    if x == whole(x) as f32 {
        return whole(x).to_string();
    }
    if !x.is_finite() {
        let name = if x < 0.0 { "-inf" } else { "inf" };
        return if x.is_nan() { "nan" } else { name }.to_owned();
    }
    let digits = 8 - (exponent(x) as f32 * 0.301_03) as i32;
    if digits <= 0 {
        return format!("{x:.0}");
    }
    let text = format!("{:.*}", digits.min(60) as usize, f64::from(x));
    let text = text.trim_end_matches('0');
    text.strip_suffix('.').unwrap_or(text).to_owned()
}

/// With pitch as the models have it: up is positive.
fn angles(d: Vector) -> Vector {
    if d[0] == 0.0 && d[1] == 0.0 {
        return [if d[2] > 0.0 { 90.0 } else { 270.0 }, 0.0, 0.0];
    }
    let of = |y: f32, x: f32| {
        let a = f64::from(y.atan2(x) * 180.0) / PI;
        (if a < 0.0 { a + 360.0 } else { a }) as f32
    };
    [of(d[2], d[0].hypot(d[1])), of(d[1], d[0]), 0.0]
}

fn joined(vm: &mut Vm) -> Result<Vec<u8>, Fault> {
    let mut all = Vec::new();
    for n in 0..vm.argc().min(8) {
        all.extend(vm.s(arg(n))?);
    }
    Ok(all)
}

/// The flags, the width and the precision of a `%` in a format.
#[derive(Default)]
struct Spec {
    flags: Vec<u8>,
    width: usize,
    precision: Option<usize>,
}

impl Spec {
    fn has(&self, flag: u8) -> bool {
        self.flags.contains(&flag)
    }

    /// `text` without its sign; zeros go between the two.
    fn number(&self, out: &mut Vec<u8>, negative: bool, text: &str, zeros: bool) {
        let sign = match negative {
            true => "-",
            false if self.has(b'+') => "+",
            false if self.has(b' ') => " ",
            false => "",
        };
        let gap = self.width.saturating_sub(sign.len() + text.len());
        let zeros = zeros && self.has(b'0') && !self.has(b'-');
        if !zeros && !self.has(b'-') {
            out.resize(out.len() + gap, b' ');
        }
        out.extend(sign.bytes());
        if zeros {
            out.resize(out.len() + gap, b'0');
        }
        out.extend(text.bytes());
        if self.has(b'-') {
            out.resize(out.len() + gap, b' ');
        }
    }

    fn text(&self, out: &mut Vec<u8>, text: &[u8]) {
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        let text = &text[..end.min(self.precision.unwrap_or(end))];
        let gap = self.width.saturating_sub(text.len());
        if !self.has(b'-') {
            out.resize(out.len() + gap, b' ');
        }
        out.extend(text);
        if self.has(b'-') {
            out.resize(out.len() + gap, b' ');
        }
    }

    /// `%f`, `%e` and `%g`.
    fn real(&self, out: &mut Vec<u8>, conversion: u8, x: f64) {
        let size = x.abs();
        if !x.is_finite() {
            let name = if x.is_nan() { "nan" } else { "inf" };
            return self.number(out, x.is_sign_negative(), name, false);
        }
        let precision = self.precision.unwrap_or(6);
        let fixed = |digits: usize| {
            let point = if digits == 0 && self.has(b'#') {
                "."
            } else {
                ""
            };
            format!("{size:.digits$}{point}")
        };
        /// The digits and the power of ten.
        fn powered(size: f64, digits: usize) -> (String, i32) {
            let text = format!("{size:.digits$e}");
            let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
            (digits.to_owned(), power.parse().unwrap_or(0))
        }
        let with_power = |(mut text, power): (String, i32)| {
            if self.has(b'#') && !text.contains('.') {
                text.push('.');
            }
            let sign = if power < 0 { '-' } else { '+' };
            text + &format!("e{sign}{:02}", power.abs())
        };
        let text = match conversion {
            b'f' => fixed(precision),
            b'e' => with_power(powered(size, precision)),
            _ => {
                let digits = precision.max(1) as i32;
                let (text, power) = powered(size, digits as usize - 1);
                let short = |text: String| {
                    if self.has(b'#') || !text.contains('.') {
                        return text;
                    }
                    text.trim_end_matches('0').trim_end_matches('.').to_owned()
                };
                if (-4..digits).contains(&power) {
                    short(fixed((digits - 1 - power) as usize))
                } else {
                    with_power((short(text), power))
                }
            }
        };
        self.number(out, x.is_sign_negative(), &text, true);
    }

    fn integer(&self, out: &mut Vec<u8>, conversion: u8, x: i64) {
        let (negative, text) = match conversion {
            b'd' | b'i' => (x < 0, x.unsigned_abs().to_string()),
            b'u' => (false, (x as u64).to_string()),
            b'x' => (false, format!("{x:x}")),
            _ => (false, format!("{x:X}")),
        };
        let mut text = if self.precision == Some(0) && x == 0 {
            String::new()
        } else {
            format!("{text:0>width$}", width = self.precision.unwrap_or(0))
        };
        if self.has(b'#') && x != 0 && conversion.eq_ignore_ascii_case(&b'x') {
            text = format!("0{}{text}", char::from(conversion));
        }
        let plain = Spec {
            flags: self.flags.clone(),
            ..Default::default()
        };
        let spec = Spec {
            width: self.width,
            ..plain
        };
        if matches!(conversion, b'd' | b'i') {
            spec.number(out, negative, &text, self.precision.is_none());
        } else {
            // no sign for these
            let flags = self.flags.iter().filter(|f| !b"+ ".contains(f));
            let flags = flags.copied().collect();
            Spec { flags, ..spec }.number(out, false, &text, self.precision.is_none());
        }
    }
}

fn sprintf(vm: &mut Vm) -> Result<Vec<u8>, Fault> {
    let format = vm.s(arg(0))?;
    let argc = vm.argc().min(8);
    let (mut out, mut n) = (Vec::new(), 1);
    let mut rest = format.iter().copied().peekable();
    while let Some(c) = rest.next() {
        if out.len() >= LONGEST {
            break;
        }
        if c != b'%' {
            out.push(c);
            continue;
        }
        if rest.next_if_eq(&b'%').is_some() {
            out.push(b'%');
            continue;
        }
        let mut spec = Spec::default();
        while let Some(flag) = rest.next_if(|c| b"#0- +".contains(c)) {
            spec.flags.push(flag);
        }
        let mut number = || {
            let mut x = 0;
            while let Some(digit) = rest.next_if(u8::is_ascii_digit) {
                x = (x * 10 + usize::from(digit - b'0')).min(200);
            }
            x
        };
        spec.width = number();
        if rest.next_if_eq(&b'.').is_some() {
            let mut x = 0;
            while let Some(digit) = rest.next_if(u8::is_ascii_digit) {
                x = (x * 10 + usize::from(digit - b'0')).min(200);
            }
            spec.precision = Some(x);
        }
        // h: the argument is a float; l: a whole number
        let mut float = None;
        while let Some(size) = rest.next_if(|c| b"hlLqjzt".contains(c)) {
            match size {
                b'h' => float = Some(true),
                b'l' | b'L' => float = Some(false),
                _ => {}
            }
        }
        let Some(conversion) = rest.next() else { break };
        let float = float.unwrap_or(conversion != b'i');
        let at = (n < argc).then_some(arg(n));
        n += 1;
        let real = |vm: &Vm, k: usize| match at {
            Some(at) if float => f64::from(vm.f(at + k)),
            Some(at) => f64::from(vm.i(at + k)),
            None => 0.0,
        };
        match conversion {
            b's' => {
                let text = at.map_or(Ok(Vec::new()), |at| vm.s(at))?;
                spec.text(&mut out, &text);
            }
            b'v' => {
                for k in 0..3 {
                    if k > 0 {
                        out.push(b' ');
                    }
                    spec.real(&mut out, b'g', real(vm, k));
                }
            }
            b'f' | b'g' | b'e' => spec.real(&mut out, conversion, real(vm, 0)),
            b'c' => out.push(real(vm, 0).clamp(-1e9, 1e9) as i64 as u8),
            b'd' | b'i' | b'u' | b'x' | b'X' => {
                let x = real(vm, 0);
                let x = if x.is_finite() { x as i64 } else { 0 };
                spec.integer(&mut out, conversion, x);
            }
            _ => break,
        }
    }
    Ok(out)
}

fn tokenize(s: &[u8]) -> Vec<Vec<u8>> {
    let single = |c: u8| b"{}()[]':,;".contains(&c);
    let (mut out, mut p) = (Vec::new(), 0);
    while p < s.len() && out.len() < MOST_WORDS {
        if s[p] <= b' ' {
            p += 1;
        } else if s[p..].starts_with(b"//") {
            let end = s[p..].iter().position(|&c| c == b'\n');
            p = end.map_or(s.len(), |end| p + end);
        } else if s[p] == b'"' || s[p] == b'\'' {
            let (quote, mut word) = (s[p], Vec::new());
            p += 1;
            while p < s.len() {
                if s[p] == quote {
                    p += 1;
                    // two of them are one of the text
                    if s.get(p) != Some(&quote) {
                        break;
                    }
                }
                word.push(s[p]);
                p += 1;
            }
            out.push(word);
        } else if single(s[p]) {
            out.push(vec![s[p]]);
            p += 1;
        } else {
            let rest = s[p..].iter();
            let end = rest.take_while(|&&c| c > b' ' && !single(c)).count();
            out.push(s[p..p + end].to_vec());
            p += end;
        }
    }
    out
}

impl Pure {
    /// False: not one of these.
    pub fn builtin(&mut self, vm: &mut Vm, number: i32) -> Result<bool, Fault> {
        let f = |n: usize| vm.f(arg(n));
        let x = f(0);
        let answer = match number {
            36 if x > 0.0 => (x + 0.5).floor(),
            36 => (x - 0.5).ceil(),
            37 => x.floor(),
            38 => x.ceil(),
            43 => x.abs(),
            60 => x.sin(),
            61 => x.cos(),
            62 if x > 0.0 => x.sqrt(),
            62 => 0.0,
            471 => x.asin(),
            472 => x.acos(),
            473 => x.atan(),
            475 => x.tan(),
            102 => x - 360.0 * (x / 360.0).floor(),
            97 => x.powf(f(1)),
            474 => x.atan2(f(1)),
            94 => (1..vm.argc().min(8)).fold(x, |x, n| if f(n) < x { f(n) } else { x }),
            95 => (1..vm.argc().min(8)).fold(x, |x, n| if x < f(n) { f(n) } else { x }),
            96 => {
                let (low, x, high) = (x, f(1), f(2));
                if x < low {
                    low
                } else if x > high {
                    high
                } else {
                    x
                }
            }
            7 => {
                self.dice = self.dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let part = ((self.dice >> 16 & 0x7fff) as f32 + 0.5) / 32768.0;
                match vm.argc() {
                    0 => part,
                    1 => part * x,
                    _ => x + part * (f(1) - x),
                }
            }
            12 => length(vm.v(arg(0))),
            13 => {
                let v = vm.v(arg(0));
                let yaw = ((f64::from(v[1].atan2(v[0]) * 180.0) / PI) as f32).trunc();
                if yaw < 0.0 { yaw + 360.0 } else { yaw }
            }
            81 => {
                let text = vm.s(arg(0))?;
                Scan(&text).leading_float().unwrap_or(0.0)
            }
            114 => vm.s(arg(0))?.len() as f32,
            221 => {
                let (text, part) = (vm.s(arg(0))?, vm.s(arg(1))?);
                let from = if vm.argc() > 2 {
                    whole(vm.f(arg(2)))
                } else {
                    0
                };
                vm.charge(text.len() / 8 * (1 + part.len() / 16))?;
                let rest = usize::try_from(from).ok().and_then(|from| text.get(from..));
                let at = rest.and_then(|rest| {
                    if part.is_empty() {
                        return Some(0);
                    }
                    rest.windows(part.len()).position(|w| w == part)
                });
                at.map_or(-1.0, |at| at as f32 + from as f32)
            }
            441 => {
                self.words = tokenize(&vm.s(arg(0))?);
                self.words.len() as f32
            }
            _ => return self.other(vm, number),
        };
        vm.set_f(RETURN, answer);
        Ok(true)
    }

    /// Those whose answer is no number.
    fn other(&mut self, vm: &mut Vm, number: i32) -> Result<bool, Fault> {
        match number {
            1 => {
                let [p, y, r] = vm.v(arg(0)).map(|a| f64::from(a) * PI / 180.0);
                let ((sp, cp), (sy, cy), (sr, cr)) = (p.sin_cos(), y.sin_cos(), r.sin_cos());
                let axes = [
                    ("v_forward", [cp * cy, cp * sy, -sp]),
                    (
                        "v_right",
                        [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp],
                    ),
                    (
                        "v_up",
                        [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp],
                    ),
                ];
                for (name, v) in axes {
                    if let Some(at) = vm.global(name) {
                        vm.set_v(at, v.map(|x| x as f32));
                    }
                }
            }
            9 => {
                let v = vm.v(arg(0));
                let l = length(v);
                let v = if l > 0.0 { v.map(|x| x / l) } else { [0.0; 3] };
                vm.set_v(RETURN, v);
            }
            51 => vm.set_v(RETURN, angles(vm.v(arg(0)))),
            10 => return Err(Fault::Raised(from_bytes(&joined(vm)?))),
            26 => vm.set_s(RETURN, ftos(vm.f(arg(0))))?,
            27 => {
                let [x, y, z] = vm.v(arg(0)).map(f64::from);
                let mut out = b"'".to_vec();
                for (k, x) in [x, y, z].into_iter().enumerate() {
                    if k > 0 {
                        out.push(b' ');
                    }
                    Spec::default().real(&mut out, b'f', x);
                }
                out.push(b'\'');
                vm.set_s(RETURN, out)?;
            }
            115 | 118 => {
                let all = joined(vm)?;
                vm.set_s(RETURN, all)?;
            }
            119 => {} // strings go away when nothing holds them
            116 => {
                let text = vm.s(arg(0))?;
                let size = text.len() as i64;
                let mut start = i64::from(whole(vm.f(arg(1))));
                let mut count = i64::from(whole(vm.f(arg(2))));
                if start < 0 {
                    start += size;
                }
                if count < 0 {
                    count += size - start + 1;
                }
                let start = start.clamp(0, size);
                let end = start.saturating_add(count.max(0)).min(size);
                vm.set_s(RETURN, &text[start as usize..end as usize])?;
            }
            627 => {
                let text = sprintf(vm)?;
                vm.set_s(RETURN, text)?;
            }
            442 => {
                let n = i64::from(whole(vm.f(arg(0))));
                let n = if n < 0 {
                    n + self.words.len() as i64
                } else {
                    n
                };
                let word = usize::try_from(n).ok().and_then(|n| self.words.get(n));
                vm.set_s(RETURN, word.cloned().unwrap_or_default())?;
            }
            14 => {
                let e = vm.spawn()?;
                vm.set_i(RETURN, e);
            }
            15 => vm.remove(vm.i(arg(0)))?,
            98 => {
                let (field, wanted) = (usize::try_from(vm.i(arg(1))).ok(), vm.i(arg(2)));
                let from = vm.i(arg(0)).saturating_add(1);
                let mut found = 0;
                if from > 0 {
                    for e in from..vm.edicts().end {
                        vm.charge(1)?;
                        if vm.is_alive(e) && vm.ei(e, field)? == wanted {
                            found = e;
                            break;
                        }
                    }
                }
                vm.set_i(RETURN, found);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_c_writes_them() {
        assert_eq!(ftos(1.5), "1.5");
        assert_eq!(ftos(-3.0), "-3");
        assert_eq!(ftos(0.1), "0.100000001");
        assert_eq!(ftos(1e20), "100000002004087734272");
        assert_eq!(ftos(f32::NEG_INFINITY), "-inf");
        let of = |flags: &[u8], width, precision, conversion, x| {
            let spec = Spec {
                flags: flags.to_vec(),
                width,
                precision,
            };
            let mut out = Vec::new();
            spec.real(&mut out, conversion, x);
            from_bytes(&out)
        };
        assert_eq!(of(b"", 0, None, b'g', 100_000.0), "100000");
        assert_eq!(of(b"", 0, None, b'g', 1_000_000.0), "1e+06");
        assert_eq!(of(b"", 0, None, b'g', 0.0001), "0.0001");
        assert_eq!(of(b"", 0, None, b'g', 0.00001234), "1.234e-05");
        assert_eq!(of(b"", 0, None, b'g', 0.0), "0");
        assert_eq!(of(b"0", 8, Some(2), b'f', -1.5), "-0001.50");
        assert_eq!(of(b"-", 8, Some(2), b'f', 1.5), "1.50    ");
        assert_eq!(of(b"+", 0, Some(2), b'e', 12345.0), "+1.23e+04");
    }

    #[test]
    fn words_of_a_line() {
        let words = tokenize(b" one \"two \"\"three\" f(x) // rest\nlast");
        let words: Vec<_> = words.iter().map(|w| from_bytes(w)).collect();
        assert_eq!(words, ["one", "two \"three", "f", "(", "x", ")", "last"]);
    }
}
