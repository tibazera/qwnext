//! Unpacks the `.gz` that demo sites serve, also under the plain name.

/// The content of a gzip file; what is not one comes back as it was. `None` = it is one, and is damaged or larger than `most`.
pub fn unpack(file: Vec<u8>, most: u64) -> Option<Vec<u8>> {
    if !file.starts_with(&[0x1f, 0x8b]) {
        return Some(file);
    }
    let flags = *file.get(3).filter(|_| file[2] == 8)?;
    let mut at = 10;
    if flags & 4 != 0 {
        // an extra field
        let size = file.get(at..)?.first_chunk()?;
        at += 2 + usize::from(u16::from_le_bytes(*size));
    }
    for text in [8, 16] {
        // the name and a comment
        if flags & text != 0 {
            at += file.get(at..)?.iter().position(|&c| c == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2; // the sum of the header
    }
    let (body, end) = file.get(at..)?.split_last_chunk::<8>()?;
    let size = u32::from_le_bytes([end[4], end[5], end[6], end[7]]);
    // the format shrinks 1032 times at most
    if u64::from(size) > most || size as usize / 1100 > file.len() {
        return None;
    }
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(body, size as usize).ok()?;
    (out.len() == size as usize).then_some(out)
}
