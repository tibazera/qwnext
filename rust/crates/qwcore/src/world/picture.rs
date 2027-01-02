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
