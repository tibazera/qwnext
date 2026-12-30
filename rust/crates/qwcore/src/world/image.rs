//! Pictures that players make for skins and items: PNG and TGA, as red, green, blue and opacity.

/// The most texels of one: a file says its size before it has to show anything.
const MOST: usize = 8192 * 8192;

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub size: [u32; 2],
    /// Rows from the top.
    pub rgba: Vec<u8>,
}

/// One that [`load`] does not know, or that is damaged, is `None`.
pub fn load(file: &[u8]) -> Option<Picture> {
    if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(file)
    } else {
        tga(file)
    }
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*data.get(at..)?.first_chunk()?))
}

/// `PaethPredictor` of the PNG specification.
fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, up, corner].map(i32::from);
    let guess = a + b - c;
    let [da, db, dc] = [a, b, c].map(|v| (guess - v).abs());
    if da <= db && da <= dc {
        left
    } else if db <= dc {
        up
    } else {
        corner
    }
}

/// Not the interlaced ones, which no skin is.
fn png(file: &[u8]) -> Option<Picture> {
    let (mut at, mut packed, mut palette, mut clear) = (8, Vec::new(), &[][..], &[][..]);
    let mut head = None;
    while let Some(len) = u32_at(file, at) {
        let kind = file.get(at + 4..at + 8)?;
        let body = file.get(at + 8..)?.get(..len as usize)?;
        match kind {
            b"IHDR" => head = body.first_chunk::<13>().copied(),
            b"PLTE" => palette = body,
            b"tRNS" => clear = body,
            b"IDAT" => packed.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += len as usize + 12;
    }
    let head = head?;
    let size = [u32_at(&head, 0)?, u32_at(&head, 4)?];
    let [width, height] = size.map(|n| n as usize);
    let (depth, color) = (usize::from(head[8]), head[9]);
    let channels = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let good = matches!(depth, 1 | 2 | 4 | 8 | 16) && (depth >= 8 || channels == 1);
    let texels = width.checked_mul(height).filter(|&n| n > 0 && n <= MOST)?;
    if !good || head[12] != 0 {
        return None;
    }
    let row = (width * channels * depth).div_ceil(8);
    let step = (channels * depth).div_ceil(8);
    let whole = (row + 1) * height;
    let mut data = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, whole).ok()?;
    if data.len() != whole {
        return None;
    }
    for y in 0..height {
        let (above, now) = data.split_at_mut(y * (row + 1));
        let above = y.checked_sub(1).map(|y| &above[y * (row + 1) + 1..]);
        let filter = now[0];
        let now = &mut now[1..=row];
        for x in 0..row {
            let left = x.checked_sub(step).map_or(0, |x| now[x]);
            let up = above.map_or(0, |a| a[x]);
            let corner = above.zip(x.checked_sub(step)).map_or(0, |(a, x)| a[x]);
            let add = match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => paeth(left, up, corner),
                _ => return None,
            };
            now[x] = now[x].wrapping_add(add);
        }
    }
    let mut rgba = Vec::with_capacity(texels * 4);
    for line in data.chunks_exact(row + 1).map(|l| &l[1..]) {
        for x in 0..width {
            // a sample of 16 bits by its upper half
            let sample = |k: usize| match depth {
                8 => line[x * channels + k],
                16 => line[(x * channels + k) * 2],
                _ => line[x * depth / 8] >> (8 - depth - x * depth % 8) & ((1 << depth) - 1),
            };
            let grey = |v: u8| match depth {
                1 => v * 255,
                2 => v * 85,
                4 => v * 17,
                _ => v,
            };
            rgba.extend(match color {
                0 => [grey(sample(0)), grey(sample(0)), grey(sample(0)), 255],
                2 => [sample(0), sample(1), sample(2), 255],
                3 => {
                    let i = usize::from(sample(0));
                    let &[r, g, b] = palette.get(i * 3..)?.first_chunk()?;
                    [r, g, b, clear.get(i).copied().unwrap_or(255)]
                }
                4 => [sample(0), sample(0), sample(0), sample(1)],
                _ => [sample(0), sample(1), sample(2), sample(3)],
            });
        }
    }
    Some(Picture { size, rgba })
}

/// Without a palette: in colours or grey, packed or not.
fn tga(file: &[u8]) -> Option<Picture> {
    let head: &[u8; 18] = file.first_chunk()?;
    let size = [12, 14].map(|at| u32::from(u16::from_le_bytes([head[at], head[at + 1]])));
    let [width, height] = size.map(|n| n as usize);
    let bytes = usize::from(head[16]) / 8;
    let (kind, packed) = (head[2] & 7, head[2] & 8 != 0);
    let good = matches!((kind, head[16]), (2, 24 | 32) | (3, 8)) && head[1] == 0;
    let texels = width.checked_mul(height).filter(|&n| n > 0 && n <= MOST)?;
    if !good || head[2] > 11 {
        return None;
    }
    let mut rest = file.get(18 + usize::from(head[0])..)?;
    let mut take = |count: usize| {
        let (now, after) = rest.split_at_checked(count)?;
        rest = after;
        Some(now)
    };
    let color = |t: &[u8]| match *t {
        [v] => [v, v, v, 255],
        [b, g, r] => [r, g, b, 255],
        [b, g, r, a] => [r, g, b, a],
        _ => [0; 4],
    };
    let mut all: Vec<[u8; 4]> = Vec::new();
    while all.len() < texels {
        if !packed {
            all.extend(take(texels * bytes)?.chunks_exact(bytes).map(color));
            break;
        }
        let start = take(1)?[0];
        let count = usize::from(start & 127) + 1;
        if start & 128 != 0 {
            let one = color(take(bytes)?);
            all.extend(std::iter::repeat_n(one, count));
        } else {
            all.extend(take(count * bytes)?.chunks_exact(bytes).map(color));
        }
    }
    all.truncate(texels);
    let (from_right, from_top) = (head[17] & 16 != 0, head[17] & 32 != 0);
    let mut rgba = Vec::with_capacity(texels * 4);
    for y in 0..height {
        let y = if from_top { y } else { height - 1 - y };
        for x in 0..width {
            let x = if from_right { width - 1 - x } else { x };
            rgba.extend(all[y * width + x]);
        }
    }
    Some(Picture { size, rgba })
}

/// A PNG file of a picture, without its opacity.
pub fn to_png([w, h]: [u32; 2], rgba: &[u8]) -> Vec<u8> {
    let mut rows = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for row in rgba.chunks_exact((w as usize * 4).max(1)) {
        rows.push(0); // no filter
        rows.extend(
            row.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[r, g, b, _]| [r, g, b]),
        );
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut part = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        let mut crc = !0_u32;
        for &byte in &out[from..] {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = crc >> 1 ^ if crc & 1 != 0 { 0xedb8_8320 } else { 0 };
            }
        }
        out.extend((!crc).to_be_bytes());
    };
    let size = [w.to_be_bytes(), h.to_be_bytes()].concat();
    part(b"IHDR", &[&size[..], &[8, 2, 0, 0, 0]].concat());
    part(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 3),
    );
    part(b"IEND", b"");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec_zlib;

    fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let len = (body.len() as u32).to_be_bytes();
        [&len, kind, body, &[0; 4]].concat()
    }

    fn file(width: u8, height: u8, depth: u8, color: u8, rows: &[u8]) -> Vec<u8> {
        let head = [0, 0, 0, width, 0, 0, 0, height, depth, color, 0, 0, 0];
        [
            b"\x89PNG\r\n\x1a\n".to_vec(),
            chunk(b"IHDR", &head),
            chunk(b"PLTE", &[1, 2, 3, 4, 5, 6]),
            chunk(b"tRNS", &[9]),
            chunk(b"IDAT", &compress_to_vec_zlib(rows, 6)),
            chunk(b"IEND", &[]),
        ]
        .concat()
    }

    #[test]
    fn a_png_comes_back() {
        let rgba = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let back = load(&to_png([2, 2], &rgba)).unwrap();
        assert_eq!((back.size, back.rgba.as_slice()), ([2, 2], &rgba[..]));
    }

    #[test]
    fn a_png_with_each_filter() {
        let rows = [
            [0, 10, 20, 30, 40, 50, 60],
            [1, 10, 20, 30, 1, 1, 1],
            [2, 1, 1, 1, 1, 1, 1],
            [3, 0, 0, 0, 0, 0, 0],
            [4, 0, 0, 0, 0, 0, 0],
        ];
        let p = load(&file(2, 5, 8, 2, &rows.concat())).unwrap();
        assert_eq!(p.size, [2, 5]);
        let rows: Vec<_> = p.rgba.chunks(8).collect();
        assert_eq!(rows[0], [10, 20, 30, 255, 40, 50, 60, 255]);
        assert_eq!(rows[1], [10, 20, 30, 255, 11, 21, 31, 255]);
        assert_eq!(rows[2], [11, 21, 31, 255, 12, 22, 32, 255]);
        assert_eq!(rows[3], [5, 10, 15, 255, 8, 16, 23, 255]);
        assert_eq!(rows[4], [5, 10, 15, 255, 8, 16, 23, 255]);
    }

    #[test]
    fn a_png_with_a_palette_and_damaged_ones() {
        let good = file(3, 1, 1, 3, &[0, 0b0100_0000]);
        let p = load(&good).unwrap();
        assert_eq!(p.rgba, [1, 2, 3, 9, 4, 5, 6, 255, 1, 2, 3, 9]);
        for cut in 0..good.len() {
            load(&good[..cut]);
        }
        assert_eq!(load(&file(3, 2, 1, 3, &[0, 0])), None);
        assert_eq!(load(&file(1, 1, 8, 3, &[0, 2])), None);
        assert_eq!(load(&file(1, 1, 8, 2, &[7, 0, 0, 0])), None);
    }

    #[test]
    fn a_tga_plain_and_packed() {
        let head = |kind: u8, from: u8| {
            let mut head = [0; 18];
            (head[2], head[12], head[14], head[16], head[17]) = (kind, 2, 2, 24, from);
            head
        };
        let texels = [1, 2, 3, 4, 5, 6, 7, 8, 9, 7, 8, 9];
        let from_top = [&head(2, 32)[..], &texels].concat();
        let p = load(&from_top).unwrap();
        assert_eq!(p.rgba[..8], [3, 2, 1, 255, 6, 5, 4, 255]);
        let packed = [&head(10, 0)[..], &[1, 1, 2, 3, 4, 5, 6, 129, 7, 8, 9]].concat();
        let p = load(&packed).unwrap();
        assert_eq!(p.rgba[8..], [3, 2, 1, 255, 6, 5, 4, 255]);
        assert_eq!(p.rgba[..4], [9, 8, 7, 255]);
        assert_eq!(load(&packed[..25]), None);
        assert_eq!(load(b"nothing"), None);
    }
}
