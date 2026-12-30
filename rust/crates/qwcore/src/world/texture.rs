//! The textures of a map as pictures, and what kind of surface each one is.

use std::collections::BTreeMap;

use super::bsp::Texture;

/// `gfx/palette.lmp`: red, green and blue of each of the 256 colours.
pub type Palette = [[u8; 3]; 256];

pub fn read_palette(file: &[u8]) -> Option<Palette> {
    let colors = file.as_chunks::<3>().0;
    colors.get(..256)?.try_into().ok()
}

/// Colours 224 to 254 shine by themselves.
pub fn shines(color: u8) -> bool {
    (224..255).contains(&color)
}

/// RGBA, where the last is how much of the texel shines by itself.
pub fn rgba(pixels: &[u8], palette: &Palette) -> Vec<u8> {
    let texel = |&c: &u8| {
        let [r, g, b] = palette[usize::from(c)];
        [r, g, b, if shines(c) { 255 } else { 0 }]
    };
    pixels.iter().flat_map(texel).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Wall,
    /// `{NAME`: a grate or leaves, with holes.
    Holed,
    /// `*NAME`: water, slime, lava or a teleporter.
    Liquid,
    Sky,
}

pub fn surface(name: &[u8]) -> Surface {
    match name {
        [b'*', ..] => Surface::Liquid,
        [b'{', ..] => Surface::Holed,
        _ if name.len() >= 3 && name[..3].eq_ignore_ascii_case(b"sky") => Surface::Sky,
        _ => Surface::Wall,
    }
}

/// The picture of a texture for its kind of surface. `None` when the map does not have it.
pub fn picture(t: &Texture, palette: &Palette) -> Option<Vec<u8>> {
    let whole = t.width as usize * t.height as usize;
    let pixels = t.pixels.get(..whole).filter(|p| !p.is_empty())?;
    let mut out = rgba(pixels, palette);
    let half = t.width as usize / 2;
    match surface(&t.name) {
        // the left half is the clouds in front: 0 is see-through
        Surface::Sky => {
            let front = |i: usize| i % (t.width as usize) < half;
            cut(&mut out, |i| front(i).then(|| pixels[i] != 0));
        }
        Surface::Holed => cut(&mut out, |i| Some(pixels[i] != 255)),
        _ => {}
    }
    Some(out)
}

/// Makes the texels that are not `there` see-through, in the mean colour of those that are, so that filtering does not
/// bring another colour in at the edges. `None` = solid and of no weight.
fn cut(picture: &mut [u8], there: impl Fn(usize) -> Option<bool>) {
    let texels = picture.as_chunks_mut::<4>().0;
    let mut sum = [0u64; 3];
    let mut count = 0;
    for (i, t) in texels.iter().enumerate() {
        if there(i) == Some(true) {
            (0..3).for_each(|k| sum[k] += u64::from(t[k]));
            count += 1;
        }
    }
    let mean = sum.map(|s| (s / u64::max(count, 1)) as u8);
    for (i, t) in texels.iter_mut().enumerate() {
        t[3] = 255;
        if there(i) == Some(false) {
            t[3] = 0;
            if count > 0 {
                t[..3].copy_from_slice(&mean);
            }
        }
    }
}

/// GLQuake's `R_TextureAnimation`: `+0NAME` to `+9NAME` take turns, five a second; `+aNAME` to `+jNAME` are what a pressed
/// button shows. Both are empty for a texture that does not take part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Animation {
    own: Vec<usize>,
    other: Vec<usize>,
}

pub fn animations(textures: &[Texture]) -> Vec<Animation> {
    /// Its place in the turn, whether it is the pressed set, and the rest of the name with the model it came from.
    fn part(t: &Texture) -> Option<(u8, bool, (u32, Vec<u8>))> {
        let [b'+', turn, rest @ ..] = &t.name[..] else {
            return None;
        };
        let turn = turn.to_ascii_lowercase();
        let known = matches!(turn, b'0'..=b'9' | b'a'..=b'j') && !rest.is_empty();
        known.then(|| (turn, turn > b'9', (t.item, rest.to_ascii_lowercase())))
    }
    let mut sets: BTreeMap<_, [BTreeMap<u8, usize>; 2]> = BTreeMap::new();
    for (i, t) in textures.iter().enumerate() {
        if let Some((turn, pressed, set)) = part(t) {
            let both = sets.entry(set).or_default();
            both[usize::from(pressed)].entry(turn).or_insert(i);
        }
    }
    let animation = |t: &Texture| {
        let (_, pressed, set) = part(t)?;
        let both = sets.get(&set)?;
        let frames = |side: bool| both[usize::from(side)].values().copied().collect();
        Some(Animation {
            own: frames(pressed),
            other: frames(!pressed),
        })
    };
    let all = textures.iter().map(|t| animation(t).unwrap_or_default());
    all.collect()
}

impl Animation {
    /// The texture shown now in place of `texture`.
    pub fn at(&self, texture: usize, pressed: bool, time: f64) -> usize {
        let frames = if pressed && !self.other.is_empty() {
            &self.other
        } else {
            &self.own
        };
        if frames.is_empty() {
            return texture;
        }
        frames[(time.max(0.0) * 5.0) as usize % frames.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(name: &[u8], pixels: &[u8]) -> Texture {
        Texture {
            name: name.to_vec(),
            width: pixels.len() as u32,
            height: 1,
            pixels: pixels.to_vec(),
            item: 0,
        }
    }

    #[test]
    fn surfaces_by_name() {
        let kinds = [&b"*lava"[..], b"{grate", b"SKY1", b"sk", b""].map(surface);
        use Surface::*;
        assert_eq!(kinds, [Liquid, Holed, Sky, Wall, Wall]);
    }

    #[test]
    fn a_sky_is_see_through_in_front_and_a_grate_at_its_holes() {
        let mut palette = [[0; 3]; 256];
        palette[1] = [10; 3];
        palette[3] = [30; 3];
        let sky = picture(&texture(b"sky", &[0, 1, 3, 0]), &palette).unwrap();
        assert_eq!(sky[..8], [10, 10, 10, 0, 10, 10, 10, 255]);
        assert_eq!(sky[12..], [0, 0, 0, 255]);
        let grate = picture(&texture(b"{a", &[255, 3]), &palette).unwrap();
        assert_eq!(grate, [30, 30, 30, 0, 30, 30, 30, 255]);
        let wall = picture(&texture(b"a", &[3, 230, 255]), &palette).unwrap();
        assert_eq!([wall[3], wall[7], wall[11]], [0, 255, 0]);
        assert_eq!(picture(&texture(b"a", &[]), &palette), None);
    }

    #[test]
    fn animated_textures_take_turns() {
        let names = [&b"+1x"[..], b"+0X", b"+ax", b"wall", b"+"];
        let all: Vec<_> = names.iter().map(|n| texture(n, &[])).collect();
        let a = animations(&all);
        assert_eq!([0.0, 0.25, 0.45].map(|t| a[0].at(0, false, t)), [1, 0, 1]);
        assert_eq!(a[0].at(0, true, 0.0), 2);
        assert_eq!(a[2].at(2, true, 0.0), 1);
        assert_eq!(a[3].at(3, true, 0.0), 3);
        assert_eq!(a[4].at(4, false, 9.0), 4);
    }
}
