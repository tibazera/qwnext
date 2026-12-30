//! The `\key\value` strings of userinfo and serverinfo.

/// The longest string [`set`] makes.
pub const MAX_INFO_STRING: usize = 196;

/// Splits off the first pair: key, value, and what follows. `None` when `info` does not begin with a whole one.
fn pair(info: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let body = info.strip_prefix(b"\\")?;
    let key = body.iter().position(|&c| c == b'\\')?;
    let after = &body[key + 1..];
    let value = after
        .iter()
        .position(|&c| c == b'\\')
        .unwrap_or(after.len());
    Some((&body[..key], &after[..value], &after[value..]))
}

/// The pairs in order, up to the first thing that is not one.
pub fn pairs(mut info: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (key, value, rest) = pair(info)?;
        info = rest;
        Some((key, value))
    })
}

/// A field, or the empty string. Text before the first pair is passed over.
pub fn get<'a>(info: &'a [u8], key: &[u8]) -> &'a [u8] {
    let start = info.iter().position(|&c| c == b'\\').unwrap_or(info.len());
    pairs(&info[start..])
        .find(|(k, _)| *k == key)
        .map_or(&[], |(_, value)| value)
}

/// Sets `key` to `value` (`Info_SetValueForKey`); an empty value removes it. A key or value with a backslash or quote, or
/// longer than 63 bytes, is refused, and so is a result past [`MAX_INFO_STRING`]: `info` then stays as it was.
pub fn set(info: &mut Vec<u8>, key: &[u8], value: &[u8]) -> bool {
    let bad = |s: &[u8]| s.len() > 63 || s.iter().any(|c| matches!(c, b'\\' | b'"'));
    if key.is_empty() || bad(key) || bad(value) {
        return false;
    }
    let push = |out: &mut Vec<u8>, k: &[u8], v: &[u8]| {
        for part in [k, v] {
            out.push(b'\\');
            out.extend_from_slice(part);
        }
    };
    let mut out = Vec::with_capacity(info.len() + key.len() + value.len() + 2);
    let mut rest = info.as_slice();
    while let Some((k, v, next)) = pair(rest) {
        if k != key {
            push(&mut out, k, v);
        }
        rest = next;
    }
    out.extend_from_slice(rest); // anything malformed past the pairs stays as it was
    if !value.is_empty() {
        push(&mut out, key, value);
    }
    if out.len() > MAX_INFO_STRING {
        return false;
    }
    *info = out;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gets_and_sets() {
        let mut info = b"\\name\\me\\team\\red\\name\\old".to_vec();
        assert_eq!(get(&info, b"name"), b"me");
        assert_eq!(get(&info, b"red"), b"");
        assert!(set(&mut info, b"name", b"you"));
        assert_eq!(info, b"\\team\\red\\name\\you");
        assert!(set(&mut info, b"team", b""));
        assert_eq!(info, b"\\name\\you");
        for (key, value) in [
            (&b""[..], &b"x"[..]),
            (b"a\\b", b"x"),
            (b"a", b"\""),
            (b"a", &[b'x'; 64]),
        ] {
            assert!(!set(&mut info, key, value));
        }
        assert_eq!(info, b"\\name\\you");
    }

    #[test]
    fn refuses_to_grow_past_the_limit() {
        let mut info = Vec::new();
        for key in [b"a", b"b", b"c"] {
            set(&mut info, key, &[b'x'; 63]);
        }
        assert_eq!(info.len(), 132);
        assert_eq!(get(&info, b"c"), b"");
    }
}
