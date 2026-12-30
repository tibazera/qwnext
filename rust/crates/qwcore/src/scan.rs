//! Reads the numbers and words of a line, as the `sscanf` calls of the C++ client do.
//! Numbers are decimal; one that does not fit stays at the limit of its type.

pub(crate) struct Scan<'a>(pub &'a [u8]);

/// C's `isspace`; Rust's own test leaves the vertical tab out.
pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t'..=b'\r')
}

impl<'a> Scan<'a> {
    pub fn spaces(&mut self) {
        let end = self.0.iter().position(|&c| !is_space(c));
        self.0 = &self.0[end.unwrap_or(self.0.len())..];
    }

    pub fn literal(&mut self, text: &[u8]) -> Option<()> {
        self.0 = self.0.strip_prefix(text)?;
        Some(())
    }

    pub fn word(&mut self, longest: usize) -> Option<&'a [u8]> {
        self.spaces();
        let end = self.0.iter().take(longest).take_while(|&&c| !is_space(c));
        let (word, rest) = self.0.split_at(end.count());
        self.0 = rest;
        (!word.is_empty()).then_some(word)
    }

    fn digits(&self, from: usize) -> usize {
        let rest = self.0.get(from..).unwrap_or_default();
        rest.iter().take_while(|c| c.is_ascii_digit()).count()
    }

    fn sign(&self, at: usize) -> usize {
        usize::from(matches!(self.0.get(at), Some(b'+' | b'-')))
    }

    pub fn int(&mut self) -> Option<i32> {
        self.spaces();
        let start = self.sign(0);
        let count = self.digits(start);
        if count == 0 {
            return None;
        }
        let (number, rest) = self.0.split_at(start + count);
        let size = number[start..].iter().fold(0_i64, |v, c| {
            v.saturating_mul(10).saturating_add(i64::from(c - b'0'))
        });
        let value = if number[0] == b'-' { -size } else { size };
        self.0 = rest;
        i32::try_from(value.clamp(i32::MIN.into(), i32::MAX.into())).ok()
    }

    /// As `%f`: an exponent without a number, as in `1e`, is no match.
    pub fn float(&mut self) -> Option<f32> {
        let value = self.leading_float()?;
        (!matches!(self.0, [b'e' | b'E', ..])).then_some(value)
    }

    /// As `strtof`: reads as much as makes a number.
    pub fn leading_float(&mut self) -> Option<f32> {
        self.spaces();
        let start = self.sign(0);
        let whole = self.digits(start);
        let mut end = start + whole;
        if self.0.get(end) == Some(&b'.') {
            let part = self.digits(end + 1);
            if whole + part == 0 {
                return None;
            }
            end += 1 + part;
        } else if whole == 0 {
            return None;
        }
        if matches!(self.0.get(end), Some(b'e' | b'E')) {
            let sign = self.sign(end + 1);
            let power = self.digits(end + 1 + sign);
            if power > 0 {
                end += 1 + sign + power;
            }
        }
        let (number, rest) = self.0.split_at(end);
        self.0 = rest;
        std::str::from_utf8(number).ok()?.parse().ok()
    }
}

/// `atoi`: 0 when there is no number.
pub(crate) fn atoi(text: &[u8]) -> i32 {
    Scan(text).int().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_words() {
        let mut s = Scan(b"  -12 +3.5e1x .5 rocket 99999999999 -");
        assert_eq!(s.int(), Some(-12));
        assert_eq!(s.float(), Some(35.0));
        assert_eq!(s.literal(b"x"), Some(()));
        assert_eq!(Scan(b"1e+").float(), None);
        assert_eq!(Scan(b"1e+").leading_float(), Some(1.0));
        assert_eq!(s.float(), Some(0.5));
        assert_eq!(s.word(4), Some(&b"rock"[..]));
        assert_eq!(s.word(9), Some(&b"et"[..]));
        assert_eq!(s.int(), Some(i32::MAX));
        assert_eq!(s.int(), None);
        assert_eq!(atoi(b"511 x"), 511);
        assert_eq!(atoi(b"x"), 0);
    }
}
