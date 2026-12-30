//! Writes made-up maps for parity/world.sh: random trees of planes with random faces, in the three formats.
//! Usage: world_corpus SEED COUNT FOLDER

#[path = "common/random.rs"]
mod random;

use std::path::Path;

use random::Random;

const LUMPS: usize = 15;

struct Maker {
    random: Random,
    wide: bool,
    /// Bytes of a node after its children.
    extra: usize,
    planes: Vec<u8>,
}

fn put_floats(out: &mut Vec<u8>, values: &[f32]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

fn put_ints(out: &mut Vec<u8>, values: &[i32]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

impl Maker {
    /// 32 bits in the wide formats, else 16.
    fn put(&self, out: &mut Vec<u8>, value: i32) {
        out.extend(&value.to_le_bytes()[..if self.wide { 4 } else { 2 }]);
    }

    fn plane(&mut self, normal: [f32; 3], dist: f32, kind: i32) -> i32 {
        put_floats(&mut self.planes, &normal);
        put_floats(&mut self.planes, &[dist]);
        put_ints(&mut self.planes, &[kind]);
        (self.planes.len() / 20) as i32 - 1
    }

    fn any_plane(&mut self) -> i32 {
        let r = &mut self.random;
        let dist = r.between(-500.0, 500.0);
        if r.below(5) < 3 {
            let axis = r.below(3) as usize;
            let mut normal = [0.0; 3];
            normal[axis] = 1.0;
            return self.plane(normal, dist, axis as i32);
        }
        let v = [0; 3].map(|_| r.between(-1.0, 1.0));
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(0.01);
        self.plane(v.map(|k| k / length), dist, 3)
    }

    /// A tree with solid below its first plane.
    fn tree(&mut self, count: i32, first: i32, extra: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for i in 0..count {
            let plane = if i == 0 {
                self.plane([0.0, 0.0, 1.0], if extra == 0 { 24.0 } else { 0.0 }, 2)
            } else {
                self.any_plane()
            };
            put_ints(&mut out, &[plane]);
            for side in 0..2 {
                let next = i * 2 + 1 + side;
                let child = if i == 0 && side == 1 {
                    -2
                } else if next < count && self.random.below(12) > 0 {
                    first + next
                } else {
                    // the number of a leaf turned over, or contents: leaf 0 has contents -1, and so on
                    [-1, -1, -1, -2, -2, -3, -4, -5][self.random.below(8) as usize]
                };
                self.put(&mut out, child);
            }
            out.resize(out.len() + extra, 0);
        }
        out
    }

    /// A pool with a ledge all around that a player can jump out to. `boxes`: grown by the size of a player.
    fn pool(&mut self, boxes: bool, extra: usize) -> Vec<u8> {
        let (side, water, ledge, bottom) = if boxes {
            (84.0, -176.0, 32.0, -176.0)
        } else {
            (100.0, 0.0, 8.0, -200.0)
        };
        let wet = if boxes { -1 } else { -3 };
        let nodes = [
            (0, side, [5, 1]),
            (0, -side, [2, 5]),
            (1, side, [5, 3]),
            (1, -side, [4, 5]),
            (2, water, [-1, 6]),
            (2, ledge, [-1, -2]),
            (2, bottom, [wet, -2]),
        ];
        let mut out = Vec::new();
        for (axis, dist, children) in nodes {
            let mut normal = [0.0; 3];
            normal[axis] = 1.0;
            let plane = self.plane(normal, dist, axis as i32);
            put_ints(&mut out, &[plane]);
            children.iter().for_each(|&c| self.put(&mut out, c));
            out.resize(out.len() + extra, 0);
        }
        out
    }

    fn faces(&mut self, count: i32, lumps: &mut [Vec<u8>; LUMPS]) {
        put_floats(&mut lumps[3], &[0.0; 3]);
        lumps[12].resize(if self.wide { 8 } else { 4 }, 0);
        for i in 0..count {
            let r = &mut self.random;
            let at = [0; 3].map(|_| r.between(-900.0, 900.0));
            let size = [0; 2].map(|_| r.between(8.0, 250.0));
            for [x, y] in [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]] {
                put_floats(
                    &mut lumps[3],
                    &[at[0] + x * size[0], at[1] + y * size[1], at[2]],
                );
            }
            for k in 0..4 {
                self.put(&mut lumps[12], 1 + i * 4 + k);
                self.put(&mut lumps[12], 1 + i * 4 + (k + 1) % 4);
                put_ints(&mut lumps[13], &[1 + i * 4 + k]);
            }
            let r = &mut self.random;
            let scale = r.between(0.2, 1.5);
            put_floats(&mut lumps[6], &[scale, 0.1, 0.0, r.between(-99.0, 99.0)]);
            put_floats(&mut lumps[6], &[0.0, scale, 0.3, r.between(-99.0, 99.0)]);
            put_ints(
                &mut lumps[6],
                &[r.below(5) as i32 - 1, i32::from(r.below(9) == 0)],
            );
            let light = r.below(4000) as i32 - 200;
            let side = r.below(2) as i32;
            let styles = [0, [1, 255][r.below(2) as usize], 255, 255];
            let plane = self.plane([0.0, 0.0, 1.0], at[2], 2);
            self.put(&mut lumps[7], plane);
            self.put(&mut lumps[7], side);
            put_ints(&mut lumps[7], &[i * 4]);
            self.put(&mut lumps[7], 4);
            self.put(&mut lumps[7], i);
            lumps[7].extend(styles);
            put_ints(&mut lumps[7], &[light.max(-1)]);
        }
        lumps[8] = (0..90_000).map(|_| self.random.below(256) as u8).collect();
    }

    fn textures(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        put_ints(&mut out, &[3, 16, 16 + 40 + 256, -1]);
        for name in [b"+0lamp\0\0\0\0\0\0\0\0\0\0", b"*sixteen_letters"] {
            out.extend(name);
            put_ints(&mut out, &[16, 16, 40, 0, 0, 0]);
            out.extend((0..256).map(|_| self.random.below(256) as u8));
        }
        out
    }

    fn map(&mut self, magic: [u8; 4], pool: bool) -> Vec<u8> {
        let mut lumps = [const { Vec::new() }; LUMPS];
        lumps[0] = b"{\"classname\" \"worldspawn\" \"_sky\" \"night\"}\n\
            {\"classname\" \"info_player_deathmatch\" \"origin\" \"8 -8.5 1e2\" \"angle\" \"-45\"}\0"
            .to_vec();
        let leaf_size = if magic == *b"BSP2" {
            44
        } else {
            32 - 4 * usize::from(!self.wide)
        };
        for contents in 1..=5_u8 {
            let mut leaf = vec![0; leaf_size];
            leaf[..4].copy_from_slice(&(-i32::from(contents)).to_le_bytes());
            leaf[leaf_size - 4..].fill(contents * 40);
            lumps[10].extend(leaf);
        }
        let worlds = [if pool { 7 } else { 70 }, 9, 9];
        let mut first = 0;
        let mut heads = Vec::new();
        for count in worlds {
            let extra = self.extra;
            let (points, boxes) = if pool && first == 0 {
                (self.pool(false, extra), self.pool(true, 0))
            } else {
                let points = self.tree(count, first, extra);
                (points, self.tree(count, first, 0))
            };
            lumps[5].extend(points);
            lumps[9].extend(boxes);
            // a tree is solid as far as it goes: the other models of a pool are empty, or they would fill it
            heads.push(if pool && first > 0 { -1 } else { first });
            first += count;
        }
        let faces = 40;
        self.faces(faces, &mut lumps);
        lumps[2] = self.textures();
        for (i, head) in heads.into_iter().enumerate() {
            let size = if i == 0 {
                if pool { 150.0 } else { 1000.0 }
            } else {
                self.random.between(20.0, 400.0)
            };
            put_floats(
                &mut lumps[14],
                &[-size, -size, -size, size, size, size, 0.0, 0.0, 0.0],
            );
            let mine = [faces - 20, 15, 5][i];
            let from = [0, faces - 20, faces - 5][i];
            put_ints(&mut lumps[14], &[head, head, -1, -1, 0, from, mine]);
        }
        lumps[1] = std::mem::take(&mut self.planes);
        let mut file = magic.to_vec();
        let mut at = 4 + LUMPS * 8;
        for lump in &lumps {
            put_ints(&mut file, &[at as i32, lump.len() as i32]);
            at += lump.len();
        }
        file.extend(lumps.concat());
        file
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut next = || args.next().ok_or("SEED COUNT FOLDER");
    let (seed, count): (u64, usize) = (next()?.parse()?, next()?.parse()?);
    let folder = next()?;
    for i in 0..count {
        let (magic, extra) = [([29, 0, 0, 0], 16), (*b"BSP2", 32), (*b"2PSB", 20)][i % 3];
        let mut maker = Maker {
            random: Random(seed.wrapping_mul(1000) + i as u64),
            wide: magic[0] != 29,
            extra,
            planes: Vec::new(),
        };
        std::fs::write(
            Path::new(&folder).join(format!("made{i}.bsp")),
            maker.map(magic, i % 5 == 4),
        )?;
    }
    Ok(())
}
