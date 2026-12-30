//! Checksums used by the QuakeWorld protocol.

use super::chktbl::CHKTBL;

/// CRC-16/CCITT starting at 0xffff, as `CRC_Block` in QuakeWorld.
pub fn crc_block(data: &[u8]) -> u16 {
    data.iter().fold(0xffff, |crc, &byte| {
        (0..8).fold(crc ^ u16::from(byte) << 8, |crc, _| {
            if crc & 0x8000 != 0 {
                crc << 1 ^ 0x1021
            } else {
                crc << 1
            }
        })
    })
}

/// Checksum byte of `clc_move` (`COM_BlockSequenceCRCByte`): the first 60 bytes and the packet's sequence number.
pub fn block_sequence_crc_byte(data: &[u8], sequence: i32) -> u8 {
    let at = sequence.cast_unsigned() as usize % 1020;
    let salt = |k: usize| CHKTBL.get(at + k).copied().unwrap_or(0);
    let [low, high, ..] = sequence.to_le_bytes();
    let mut block = data[..data.len().min(60)].to_vec();
    block.extend([low ^ salt(0), salt(1), high ^ salt(2), salt(3)]);
    crc_block(&block).to_le_bytes()[0]
}

/// The message with the 0x80, the zeros and the 8 bytes of its length in bits that MD4 and SHA-1 want.
fn padded(data: &[u8], length: [u8; 8]) -> Vec<u8> {
    let mut m = data.to_vec();
    m.push(0x80);
    m.resize(m.len().next_multiple_of(64), 0);
    if data.len() % 64 >= 56 {
        m.resize(m.len() + 64, 0);
    }
    let end = m.len() - 8;
    m[end..].copy_from_slice(&length);
    m
}

/// MD4 (RFC 1320), as four little-endian words.
pub fn md4(data: &[u8]) -> [u32; 4] {
    type Round = (fn(u32, u32, u32) -> u32, u32, [u32; 4], [usize; 16]);
    const ROUNDS: [Round; 3] = [
        (
            |x, y, z| (x & y) | (!x & z),
            0,
            [3, 7, 11, 19],
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        ),
        (
            |x, y, z| (x & y) | (x & z) | (y & z),
            0x5a82_7999,
            [3, 5, 9, 13],
            [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15],
        ),
        (
            |x, y, z| x ^ y ^ z,
            0x6ed9_eba1,
            [3, 9, 11, 15],
            [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15],
        ),
    ];
    let mut state = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476_u32];
    for block in padded(data, (data.len() as u64).wrapping_mul(8).to_le_bytes())
        .as_chunks::<64>()
        .0
    {
        let mut x = [0; 16];
        for (word, bytes) in x.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_le_bytes(*bytes);
        }
        let [mut a, mut b, mut c, mut d] = state;
        for (mix, add, turns, order) in ROUNDS {
            for (i, k) in order.into_iter().enumerate() {
                let sum = a
                    .wrapping_add(mix(b, c, d))
                    .wrapping_add(x[k])
                    .wrapping_add(add);
                (a, b, c, d) = (d, sum.rotate_left(turns[i % 4]), b, c);
            }
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    state
}

/// MD4 digest folded to 32 bits (`Com_BlockChecksum`).
pub fn block_checksum(data: &[u8]) -> u32 {
    md4(data).into_iter().fold(0, |sum, word| sum ^ word)
}

/// SHA3-512 (FIPS 202) in lower-case hex.
pub fn sha3_hex(text: &[u8]) -> String {
    const RATE: usize = 72; // bytes taken in between two permutations
    fn permute(a: &mut [u64; 25]) {
        let mut lfsr = 1_u8;
        for _ in 0..24 {
            let mut c = [0; 5];
            for (x, sum) in c.iter_mut().enumerate() {
                *sum = (0..5).fold(0, |s, y| s ^ a[x + 5 * y]);
            }
            for (i, v) in a.iter_mut().enumerate() {
                *v ^= c[(i + 4) % 5] ^ c[(i + 1) % 5].rotate_left(1);
            }
            let mut last = a[1];
            let (mut x, mut y) = (1, 0);
            for t in 0..24_u32 {
                // rho and pi in one walk
                (x, y) = (y, (2 * x + 3 * y) % 5);
                let turned = last.rotate_left((t + 1) * (t + 2) / 2 % 64);
                last = std::mem::replace(&mut a[x + 5 * y], turned);
            }
            for row in a.as_chunks_mut::<5>().0 {
                let old = *row;
                for (x, v) in row.iter_mut().enumerate() {
                    *v = old[x] ^ (!old[(x + 1) % 5] & old[(x + 2) % 5]);
                }
            }
            for j in 0..7 {
                // the round's constant, made bit by bit
                if lfsr & 1 != 0 {
                    a[0] ^= 1 << ((1 << j) - 1);
                }
                lfsr = lfsr << 1 ^ if lfsr & 0x80 != 0 { 0x71 } else { 0 };
            }
        }
    }
    let mut a = [0; 25];
    let put = |a: &mut [u64; 25], at: usize, v: u8| a[at / 8] ^= u64::from(v) << (8 * (at % 8));
    let mut at = 0;
    for &byte in text {
        put(&mut a, at, byte);
        at += 1;
        if at == RATE {
            permute(&mut a);
            at = 0;
        }
    }
    put(&mut a, at, 0x06);
    put(&mut a, RATE - 1, 0x80);
    permute(&mut a);
    a[..8]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// SHA-1 (FIPS 180) in upper-case hex, as the servers write it.
pub fn sha1_hex(text: &[u8]) -> String {
    let mut h = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0_u32,
    ];
    for block in padded(text, (text.len() as u64).wrapping_mul(8).to_be_bytes())
        .as_chunks::<64>()
        .0
    {
        let mut w = [0; 80];
        for (word, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*b);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.into_iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a82_7999),
                20..40 => (b ^ c ^ d, 0x6ed9_eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let t = [f, k, e, word]
                .into_iter()
                .fold(a.rotate_left(5), u32::wrapping_add);
            (a, b, c, d, e) = (t, a, b.rotate_left(30), c, d);
        }
        for (s, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *s = s.wrapping_add(v);
        }
    }
    h.iter().map(|v| format!("{v:08X}")).collect()
}

/// The packet of a remote command. With `now`, the password goes only inside a hash with the time (`sv_crypt_rcon`, on
/// in MVDSV); without it, as plain text, for an old server.
pub fn rcon_line(password: &[u8], command: &[u8], now: Option<u64>) -> Vec<u8> {
    let mut words = Vec::new(); // the server hashes the words it reads, each with a space after it: no quotes, no double spaces
    for &c in command {
        let gap = c <= b' ';
        if c != b'"' && !(gap && words.last().is_none_or(|&last| last == b' ')) {
            words.push(if gap { b' ' } else { c });
        }
    }
    if words.last().is_some_and(|&last| last != b' ') {
        words.push(b' ');
    }
    let Some(now) = now else {
        return [b"rcon ", password, b" ", &words].concat();
    };
    // the bytes of a time_t, the lowest first
    let time: String = now
        .to_le_bytes()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    let hash = sha1_hex(&[b"rcon ", password, time.as_bytes(), b" ", &words].concat());
    [
        b"rcon ",
        hash.as_bytes(),
        time.as_bytes(),
        b" ",
        words.as_slice(),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_check_value() {
        assert_eq!(crc_block(b"123456789"), 0x29b1); // CRC-16/CCITT-FALSE
    }

    #[test]
    fn md4_of_rfc_1320() {
        let hex = |s: &[u8]| -> String {
            md4(s)
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .map(|b| format!("{b:02x}"))
                .collect()
        };
        assert_eq!(hex(b""), "31d6cfe0d16ae931b73c59d7e0c089c0");
        assert_eq!(hex(b"abc"), "a448017aaf21d8525fc10ae87aa6729d");
        assert_eq!(
            hex(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "e33b4ddc9c38f2199c3e7b164fcc0536"
        );
    }

    #[test]
    fn sha1_and_sha3_of_the_standards() {
        assert_eq!(sha1_hex(b"abc"), "A9993E364706816ABA3E25717850C26C9CD0D89D");
        assert_eq!(sha1_hex(b""), "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709");
        assert!(sha3_hex(b"").starts_with("a69f73cca23a9ac5c8b567dc185a756e"));
        assert!(sha3_hex(b"abc").starts_with("b751850b1a57168a5693cd924b6b096e"));
    }

    #[test]
    fn rcon_hides_the_password_when_it_knows_the_time() {
        assert_eq!(
            rcon_line(b"pw", b"  say \"hi\"   you", None),
            b"rcon pw say hi you "
        );
        let line = rcon_line(b"pw", b"status", Some(1));
        assert!(line.ends_with(b"0100000000000000 status "));
        assert!(!line.windows(2).any(|w| w == b"pw"));
    }
}
