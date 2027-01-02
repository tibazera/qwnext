pub(super) fn integer_prefix(s: &str) -> &str {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    let n = digits.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        ""
    } else {
        &s[..s.len() - digits.len() + n]
    }
}

pub(super) fn prefix(s: &str) -> &str {
    let s = s.trim_ascii_start();
    let mut end = integer_prefix(s).len();
    if end == 0 && s.starts_with(['-', '+']) {
        end = 1;
    }
    if s.as_bytes().get(end) == Some(&b'.') {
        end += 1;
        end += s[end..].bytes().take_while(u8::is_ascii_digit).count();
    }
    if matches!(s.as_bytes().get(end), Some(b'e' | b'E')) {
        let power = integer_prefix(&s[end + 1..]);
        if !power.is_empty() {
            end += 1 + power.len();
        }
    }
    &s[..end]
}

// strtod and strtof also accept hexadecimal significands with a binary exponent.
fn hex(s: &str, precision: i32, min_exp: i32) -> Option<f64> {
    let s = s.trim_ascii_start();
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    let mut mantissa = 0u64;
    let mut exponent = 0i32;
    let mut fraction = false;
    for (i, c) in s.char_indices() {
        if c == '.' && !fraction {
            fraction = true;
            continue;
        }
        if matches!(c, 'p' | 'P') {
            let e = integer_prefix(&s[i + 1..]);
            if !e.is_empty() {
                let power = e.parse::<i32>().unwrap_or(if e.starts_with('-') {
                    i32::MIN
                } else {
                    i32::MAX
                });
                exponent = exponent.saturating_add(power);
            }
            break;
        }
        let Some(digit) = c.to_digit(16) else {
            break;
        };
        if fraction {
            exponent = exponent.saturating_sub(4);
        }
        if mantissa < 1 << 60 {
            mantissa = mantissa * 16 + u64::from(digit);
        } else {
            exponent = exponent.saturating_add(4);
            mantissa |= u64::from(digit != 0);
        }
    }
    let bits = 64 - mantissa.leading_zeros() as i32;
    if mantissa == 0 || exponent.saturating_add(bits) < min_exp {
        return Some(sign * 0.);
    }
    if exponent.saturating_add(bits) > 1024 {
        return Some(0.);
    }
    // Round once at the destination precision, including subnormal values.
    let shift = (bits - precision).max(min_exp - exponent).max(0);
    if shift > 0 {
        let half = 1u64 << (shift - 1);
        let rest = mantissa & half.wrapping_mul(2).wrapping_sub(1);
        mantissa = mantissa.checked_shr(shift as u32).unwrap_or(0);
        if rest > half || (rest == half && mantissa & 1 != 0) {
            mantissa += 1;
        }
        exponent += shift;
    }
    let scale = if exponent < -1022 {
        f64::from_bits(1 << (exponent + 1074))
    } else {
        f64::from_bits(((exponent + 1023) as u64) << 52)
    };
    let value = sign * mantissa as f64 * scale;
    Some(if value.is_finite() { value } else { 0. })
}

pub fn number_of(s: &str) -> f64 {
    if let Some(v) = hex(s, 53, -1074) {
        return v;
    }
    prefix(s)
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.)
}

pub fn real_of(s: &str) -> f32 {
    if let Some(v) = hex(s, 24, -149) {
        let v = v as f32;
        return if v.is_finite() { v } else { 0. };
    }
    prefix(s)
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.)
}
