//! QuakeWorld text for the screen. The character set has "red" copies of every glyph at 0x80-0xff and specials (brackets,
//! gold digits, bar pieces) below 0x20. Names and hostnames use them freely, so they pass through here before the UI.

/// Plain ASCII: red text loses its colour and the specials become the usual characters.
pub fn readable(s: &[u8]) -> String {
    const LOW: &[u8; 32] = b".____._______>..[]0123456789.<=>"; // 0x00-0x1f
    s.iter()
        .filter(|&&c| c != b'\n' && c != b'\r') // raw line breaks only: 0x8a and 0x8d are glyphs
        .map(|&c| c & 0x7f)
        .filter(|&c| c != 0x7f)
        .map(|c| char::from(LOW.get(usize::from(c)).copied().unwrap_or(c)))
        .collect()
}

/// For a charset font, which has every glyph: those that are not ASCII become U+E000 + byte.
pub fn glyphs(s: &[u8]) -> String {
    s.iter()
        .filter(|&&c| c != b'\n' && c != b'\r')
        .filter_map(|&c| match c {
            32..127 => Some(char::from(c)),
            _ => char::from_u32(0xe000 + u32::from(c)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_text_and_specials() {
        assert_eq!(
            readable(b"\x10\xe1\xe2c\x11 \x12\x1b\x8d\x7f\n"),
            "[abc] 09>"
        );
        assert_eq!(glyphs(b"a\xe1\n\x12"), "a\u{e0e1}\u{e012}");
    }
}
