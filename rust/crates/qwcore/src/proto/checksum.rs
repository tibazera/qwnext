//! Legacy wire checksums and RCON formatting for interoperability, not new security schemes.
use md4::{Digest, Md4};
use sha1::Sha1;
use sha3::Sha3_512;
#[path = "chktbl.rs"]
mod chktbl;

pub fn crc_block(data: &[u8]) -> u16 {
    let mut crc = 0xffff_u16;
    for byte in data {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc
}
pub fn sequence_crc(data: &[u8], sequence: i32) -> u8 {
    let seq = u32::from_le_bytes(sequence.to_le_bytes());
    let offset = (seq % 1020) as usize;
    let mut bytes = data[..data.len().min(60)].to_vec();
    bytes.extend_from_slice(&[
        (seq as u8) ^ chktbl::TABLE[offset],
        chktbl::TABLE[offset + 1],
        ((seq >> 8) as u8) ^ chktbl::TABLE[offset + 2],
        chktbl::TABLE[offset + 3],
    ]);
    crc_block(&bytes) as u8
}
pub fn md4_words(data: &[u8]) -> [u32; 4] {
    let hash = Md4::digest(data);
    let mut words = [0; 4];
    for (word, bytes) in words.iter_mut().zip(hash.as_chunks::<4>().0) {
        *word = u32::from_le_bytes(*bytes);
    }
    words
}
pub fn block_checksum(data: &[u8]) -> u32 {
    md4_words(data).into_iter().fold(0, |a, b| a ^ b)
}
pub fn sha1_hex(data: &[u8]) -> String {
    Sha1::digest(data)
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}
pub fn sha3_hex(data: &[u8]) -> String {
    Sha3_512::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
pub fn rcon_line(password: &[u8], command: &[u8], now: u64) -> Vec<u8> {
    let mut words = Vec::new();
    for &byte in command {
        let gap = byte <= b' ';
        if byte != b'"' && !(gap && words.last().is_none_or(|v| *v == b' ')) {
            words.push(if gap { b' ' } else { byte });
        }
    }
    if words.last().is_some_and(|v| *v != b' ') {
        words.push(b' ');
    }
    let mut out = b"rcon ".to_vec();
    if now == 0 {
        out.extend_from_slice(password);
        out.push(b' ');
        out.extend(words);
        return out;
    }
    let time: String = now
        .to_le_bytes()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect();
    let mut material = b"rcon ".to_vec();
    material.extend_from_slice(password);
    material.extend_from_slice(time.as_bytes());
    material.push(b' ');
    material.extend_from_slice(&words);
    out.extend_from_slice(sha1_hex(&material).as_bytes());
    out.extend_from_slice(time.as_bytes());
    out.push(b' ');
    out.extend(words);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_vectors_and_legacy_words() {
        assert_eq!(crc_block(b"123456789"), 0x29b1);
        assert_eq!(
            md4_words(b"abc"),
            [0x7a0148a4, 0x52d821af, 0xe80ac15f, 0x9d72a67a]
        );
        assert_eq!(sha1_hex(b"abc"), "A9993E364706816ABA3E25717850C26C9CD0D89D");
        assert_eq!(
            sha3_hex(b"abc"),
            "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0"
        );
        assert_eq!(
            rcon_line(b"pw", b"  status  \"now\"\n", 0),
            b"rcon pw status now "
        );
        assert_eq!(sequence_crc(&[42; 100], 7), sequence_crc(&[42; 60], 7));
    }
}
