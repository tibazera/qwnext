pub const ART_DEFAULT: i32 = 0;
pub const ART_QUAKE: i32 = 1;
pub const ART_REMASTER: i32 = 2;
pub const ART_NEW: i32 = 3;
pub const ART_NQUAKE: i32 = 4;
pub const ART_CAMQUAKE: i32 = 5;
pub const ART_FAITHFUL: i32 = 6;
pub const ART_SKIN: i32 = 7;

pub const OWN_BOLT: &str = "progs/bolt of ours.mdl";
pub fn is_body(name: &str) -> bool {
    matches!(name, "progs/player.mdl" | "progs/vwplayer.mdl")
}
pub const LAST_COLOR: i32 = 34;
pub const PLAYER_COLORS: [(&str, u32); 35] = [
    ("White", 0xababab),
    ("Brown", 0x6b531f),
    ("Lavender", 0x6b6b97),
    ("Khaki", 0x4b4b0b),
    ("Red", 0x5f0000),
    ("Light Brown", 0x835713),
    ("Peach", 0xbf772f),
    ("Light Peach", 0xa77b5f),
    ("Purple", 0x7f5b6f),
    ("Dark Purple", 0x8b4f6b),
    ("Tan", 0xa3877b),
    ("Green", 0x4f6357),
    ("Yellow", 0xbba70f),
    ("Blue", 0x2323bf),
    ("Orange", 0xe35b13),
    ("Bright Red", 0xff0000),
    ("Black", 0x141414),
    ("Lime", 0xbfff00),
    ("Neon Green", 0x39ff14),
    ("Spring Green", 0x00ff7f),
    ("Cyan", 0x00ffff),
    ("Sky Blue", 0x00bfff),
    ("Azure", 0x007fff),
    ("Violet", 0x9400d3),
    ("Magenta", 0xff00ff),
    ("Hot Pink", 0xff1493),
    ("Coral", 0xff6450),
    ("Crimson", 0xdc143c),
    ("Gold", 0xffd700),
    ("Teal", 0x008080),
    ("Mint", 0x98ff98),
    ("Light Violet", 0xc8a2ff),
    ("Navy", 0x000080),
    ("Pure White", 0xffffff),
    ("Silver", 0xc0c0c0),
];
pub fn color_pair(top: i32, bottom: i32) -> i32 {
    (top << 8) | bottom
}

pub fn top_of(c: i32) -> i32 {
    (c >> 8) & 0xff
}

pub fn bottom_of(c: i32) -> i32 {
    c & 0xff
}

pub fn color_shade(color: i32, i: usize, palette: &[u8; 768]) -> [u8; 3] {
    let color = color.clamp(0, LAST_COLOR) as usize;
    let i = i.min(15);
    if color < 14 {
        let at = (color * 16 + if color < 8 { i } else { 15 - i }) * 3;
        std::array::from_fn(|k| palette[at + k])
    } else {
        std::array::from_fn(|k| {
            (((PLAYER_COLORS[color].1 >> (16 - 8 * k) & 255) * (i as u32 + 1)) / 16) as u8
        })
    }
}
pub fn player_palette(own: &[u8; 768], colors: i32) -> [u8; 768] {
    let mut pal = *own;
    if colors >= 0 {
        for (row, color) in [(1, top_of(colors)), (6, bottom_of(colors))] {
            for i in 0..16 {
                let at = (row * 16 + i) * 3;
                pal[at..at + 3].copy_from_slice(&color_shade(color, i, own));
            }
        }
    }
    pal
}
