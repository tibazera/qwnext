//! A picture that takes the place of a palette texture or skin (texture packs, custom art).

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// RGBA bytes; alpha = how much of the texel shines by itself (luma), 0 = only lit.
    pub rgba: Vec<u8>,
    /// On a cache hit, rgba holds the thumbnail.
    pub packed: Option<Packed>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    pub w: u32,
    pub h: u32,
    pub bc7: Vec<u8>,
}

/// RGBA of palette indices. The last rows shine by themselves (alpha 255), but for 255.
pub fn palette_to_rgba(indices: &[u8], palette: &[u8; 768]) -> Vec<u8> {
    let (colors, _) = palette.as_chunks::<3>();
    let rgba = |&c: &u8| {
        let [r, g, b] = colors[usize::from(c)];
        [r, g, b, if (224..255).contains(&c) { 255 } else { 0 }]
    };
    indices.iter().flat_map(rgba).collect()
}
