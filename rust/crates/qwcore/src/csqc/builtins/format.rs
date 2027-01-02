use super::*;

pub(super) fn stof(s: &[u8]) -> f32 {
    let s = s.trim_ascii_start();
    let sign = if s.starts_with(b"-") { -1. } else { 1. };
    let body = if matches!(s.first(), Some(b'+' | b'-')) {
        &s[1..]
    } else {
        s
    };
    if let Some(prefix) = body.get(..3) {
        if prefix.eq_ignore_ascii_case(b"inf") {
            return sign * f32::INFINITY;
        }
        if prefix.eq_ignore_ascii_case(b"nan") {
            return sign * f32::NAN;
        }
    }
    let hex = body.starts_with(b"0x") || body.starts_with(b"0X");
    let mut rest = if hex { &body[2..] } else { body };
    let mut dot = false;
    let mut value = 0_f64;
    let mut shift = 0i32;
    while let Some((&c, tail)) = rest.split_first() {
        if c == b'.' && !dot {
            dot = true
        } else if let Some(d) = char::from(c).to_digit(if hex { 16 } else { 10 }) {
            if hex {
                if value < 1e290 {
                    value = value * 16. + f64::from(d)
                } else {
                    shift = shift.saturating_add(4)
                }
                if dot {
                    shift = shift.saturating_sub(4)
                }
            }
        } else {
            break;
        }
        rest = tail;
    }
    if rest
        .first()
        .is_some_and(|c| c.eq_ignore_ascii_case(&if hex { b'p' } else { b'e' }))
    {
        let mut digits = &rest[1..];
        let neg = digits.starts_with(b"-");
        if neg || digits.starts_with(b"+") {
            digits = &digits[1..]
        }
        let mut exp = 0;
        if digits.first().is_some_and(u8::is_ascii_digit) {
            while let Some((&d, tail)) = digits.split_first() {
                if !d.is_ascii_digit() {
                    break;
                }
                exp = (exp * 10 + i32::from(d - b'0')).min(100000);
                digits = tail
            }
            rest = digits;
            shift = shift.saturating_add(if neg { -exp } else { exp });
        }
    }
    if hex {
        return if value == 0. {
            0.
        } else {
            sign * (value * 2f64.powi(shift.clamp(-4096, 4096))) as f32
        };
    }
    std::str::from_utf8(&s[..s.len() - rest.len()])
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.) as f32
}

fn number(s: &mut &[u8]) -> usize {
    let mut n = 0;
    while let Some((&c, tail)) = s.split_first() {
        if !c.is_ascii_digit() {
            break;
        }
        n = (10 * n + usize::from(c - b'0')).min(200);
        *s = tail
    }
    n
}

fn real(x: f64, conv: u8, p: usize, alt: bool) -> String {
    if !x.is_finite() {
        return x.to_string().to_ascii_lowercase();
    }
    let general = conv == b'g';
    let p = if general { p.max(1) } else { p };
    let digits = p - usize::from(general);
    let scientific = format!("{x:.digits$e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or(("", "0"));
    let e = exponent.parse::<i32>().unwrap_or(0);
    let exp = conv == b'e' || (general && (e < -4 || e >= p as i32));
    let mut s = if exp {
        mantissa.to_owned()
    } else {
        let d = if general {
            (p as i32 - 1 - e) as usize
        } else {
            p
        };
        format!("{x:.d$}")
    };
    if alt && !s.contains('.') {
        s.push('.')
    }
    if general && !alt && s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len())
    }
    if exp {
        s.push_str(&format!("e{e:+03}"))
    }
    s
}

pub(super) fn sprintf<H>(vm: &Vm<H>) -> Result<Vec<u8>> {
    let mut s = vm.s(arg(0))?;
    let mut out = vec![];
    let mut n = 1usize;
    while let Some((&c, tail)) = s.split_first() {
        if out.len() >= 65536 {
            break;
        }
        s = tail;
        if c != b'%' {
            out.push(c);
            continue;
        }
        if let Some(t) = s.strip_prefix(b"%") {
            out.push(b'%');
            s = t;
            continue;
        }
        let flags = &s[..s.iter().take_while(|c| b"#0- +".contains(c)).count()];
        s = &s[flags.len()..];
        let width = number(&mut s);
        let precision = if let Some(t) = s.strip_prefix(b".") {
            s = t;
            Some(number(&mut s))
        } else {
            None
        };
        let mut float = None;
        while let Some((&c, t)) = s.split_first() {
            match c {
                b'h' => float = Some(true),
                b'l' | b'L' => float = Some(false),
                b'q' | b'j' | b'z' | b't' => {}
                _ => break,
            }
            s = t
        }
        let Some((&conv, t)) = s.split_first() else {
            break;
        };
        s = t;
        if !b"svfgecdiuxX".contains(&conv) {
            break;
        }
        let have = n < usize::from(vm.argc);
        let at = arg(n.min(7) as u8);
        n += 1;
        let alt = flags.contains(&b'#');
        let left = flags.contains(&b'-');
        for k in 0..if conv == b'v' { 3 } else { 1 } {
            if k > 0 {
                out.push(b' ')
            }
            let x = if !have {
                0.
            } else if float.unwrap_or(conv != b'i') {
                f64::from(vm.f(at + k)?)
            } else {
                f64::from(vm.i(at + k)?)
            };
            let mut prefix = "";
            let mut zero = flags.contains(&b'0') && !left;
            let bytes = match conv {
                b'c' => {
                    out.push(x.clamp(-1e9, 1e9) as i64 as u8);
                    continue;
                }
                b's' => {
                    zero = false;
                    let t = if have { vm.s(at)? } else { &[] };
                    if flags.is_empty() && width == 0 && precision.is_none() {
                        out.extend_from_slice(t);
                        continue;
                    }
                    let len = t
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(t.len())
                        .min(precision.unwrap_or(1023));
                    t[..len].to_vec()
                }
                b'v' | b'f' | b'g' | b'e' => {
                    if !x.is_finite() {
                        zero = false
                    }
                    if x.is_sign_negative() {
                        prefix = "-"
                    }
                    real(
                        x.abs(),
                        if conv == b'v' { b'g' } else { conv },
                        precision.unwrap_or(6),
                        alt,
                    )
                    .into_bytes()
                }
                _ => {
                    let i = if x.is_finite() {
                        x.clamp(-9e18, 9e18) as i64
                    } else {
                        0
                    };
                    if precision.is_some() {
                        zero = false
                    }
                    let digits = precision.unwrap_or(1);
                    if digits == 0 && i == 0 {
                        vec![]
                    } else {
                        match conv {
                            b'x' | b'X' => {
                                if alt && i != 0 {
                                    prefix = if conv == b'x' { "0x" } else { "0X" }
                                }
                                if conv == b'x' {
                                    format!("{:0digits$x}", i as u64)
                                } else {
                                    format!("{:0digits$X}", i as u64)
                                }
                            }
                            b'u' => format!("{:0digits$}", i as u64),
                            _ => {
                                if i < 0 {
                                    prefix = "-"
                                }
                                format!("{:0digits$}", i.unsigned_abs())
                            }
                        }
                        .into_bytes()
                    }
                }
            };
            if prefix.is_empty() && b"vfgedi".contains(&conv) {
                if flags.contains(&b'+') {
                    prefix = "+"
                } else if flags.contains(&b' ') {
                    prefix = " "
                }
            }
            let pad = width.saturating_sub(prefix.len() + bytes.len());
            if !left && !zero {
                out.extend(std::iter::repeat_n(b' ', pad))
            }
            out.extend_from_slice(prefix.as_bytes());
            if zero {
                out.extend(std::iter::repeat_n(b'0', pad))
            }
            out.extend(bytes);
            if left {
                out.extend(std::iter::repeat_n(b' ', pad))
            }
        }
    }
    Ok(out)
}
