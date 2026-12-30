//! `gfx.wad`: the small pictures of the game and its letters.

use crate::world::texture::Palette;

/// The letters are 16 by 16 in a picture of this size.
pub const LETTERS: u32 = 128;

/// The bytes from the start of a lump to the end of the file.
fn lump<'a>(wad: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let int = |at: usize| {
        let b = wad.get(at..)?.first_chunk()?;
        usize::try_from(i32::from_le_bytes(*b)).ok()
    };
    if !wad.starts_with(b"WAD2") {
        return None;
    }
    let entries = wad.get(int(8)?..)?.as_chunks::<32>().0;
    let found = entries.iter().take(int(4)?).find(|e| {
        let own = e[16..].split(|&c| c == 0).next().unwrap_or(&[]);
        own.eq_ignore_ascii_case(name)
    })?;
    wad.get(u32::from_le_bytes(*found.first_chunk()?) as usize..)
}

/// The letters (`conchars`) in RGBA, see-through around them, [`LETTERS`] texels on each side.
pub fn letters(wad: &[u8], palette: &Palette) -> Option<Vec<u8>> {
    let pixels = lump(wad, b"conchars")?.get(..(LETTERS * LETTERS) as usize)?;
    let texel = |&c: &u8| {
        let [r, g, b] = palette[usize::from(c)];
        if c == 0 { [0; 4] } else { [r, g, b, 255] }
    };
    Some(pixels.iter().flat_map(texel).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_letters() {
        let mut wad = b"WAD2".to_vec();
        wad.extend(1i32.to_le_bytes());
        wad.extend((12 + 128 * 128i32).to_le_bytes());
        wad.extend((0..128 * 128).map(|i| (i % 2) as u8));
        let mut entry = [0u8; 32];
        entry[0] = 12;
        entry[16..24].copy_from_slice(b"CONCHARS");
        wad.extend(entry);
        let palette = [[7; 3]; 256];
        let all = letters(&wad, &palette).unwrap();
        assert_eq!(all.len(), 128 * 128 * 4);
        assert_eq!(all[..8], [0, 0, 0, 0, 7, 7, 7, 255]);
        for cut in [0, 3, 11, 5000, wad.len() - 1] {
            assert!(letters(&wad[..cut], &palette).is_none(), "{cut}");
        }
    }
}
