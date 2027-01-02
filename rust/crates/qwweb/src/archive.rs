//! Release ZIP (stored/deflate) and GNU tar.gz, with one enclosing folder.
use super::*;

fn bad() -> io::Error {
    invalid("invalid release archive")
}
fn text(bytes: &[u8]) -> io::Result<&str> {
    std::str::from_utf8(bytes).map_err(|_| bad())
}
fn word(data: &[u8], at: usize) -> usize {
    u16::from_le_bytes([data[at], data[at + 1]]) as usize
}
fn long(data: &[u8], at: usize) -> usize {
    word(data, at) | word(data, at + 2) << 16
}

fn crc(data: &[u8]) -> usize {
    let mut table = [0u32; 256];
    for (i, n) in table.iter_mut().enumerate() {
        *n = i as u32;
        for _ in 0..8 {
            *n = (*n >> 1) ^ if *n & 1 != 0 { 0xedb88320 } else { 0 };
        }
    }
    let mut sum = u32::MAX;
    for &b in data {
        sum = table[((sum as u8) ^ b) as usize] ^ (sum >> 8);
    }
    (!sum) as usize
}

pub(super) fn unpack(
    data: Vec<u8>,
    mut stage: impl FnMut(&str, &[u8], bool) -> io::Result<()>,
) -> io::Result<()> {
    let mut folder = String::new();
    let mut entry = |name: &str, bytes: &[u8], exec: bool| {
        let full = name.strip_suffix('/').unwrap_or(name);
        if !safe_path(full) || full.len() > 1024 {
            return Err(bad());
        }
        let (top, rel) = name.split_once('/').ok_or_else(bad)?;
        if folder.is_empty() {
            folder = top.into();
        }
        if folder != top {
            return Err(bad());
        }
        if name.ends_with('/') {
            if !bytes.is_empty() {
                return Err(bad());
            }
            return Ok(());
        }
        stage(rel, bytes, exec)
    };
    if data.starts_with(b"PK") {
        return zip(&data, entry);
    }
    if data.len() < 18 || !data.starts_with(&[31, 139, 8]) || data[3] & 0xe2 != 0 {
        return Err(bad());
    }
    let check = long(&data, data.len() - 8);
    let tar = qwcore::demo::mvd::gunzip(data);
    if tar.starts_with(&[31, 139, 8]) || crc(&tar) != check {
        return Err(bad());
    }
    let mut rest = tar.as_slice();
    let mut pending = None;
    for _ in 0..65535 {
        let head = rest.get(..512).ok_or_else(bad)?;
        if head.iter().all(|&b| b == 0) {
            return if pending.is_none() && rest.len() >= 1024 && rest.iter().all(|&b| b == 0) {
                Ok(())
            } else {
                Err(bad())
            };
        }
        let octal = |s: &[u8]| {
            usize::from_str_radix(text(s)?.trim_matches([' ', '\0']), 8).map_err(|_| bad())
        };
        let sum: usize = head
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    b as usize
                }
            })
            .sum();
        if octal(&head[148..156])? != sum {
            return Err(bad());
        }
        let len = octal(&head[124..136])?;
        if len > 1 << 30 {
            return Err(bad());
        }
        let bytes = rest.get(512..512 + len).ok_or_else(bad)?;
        rest = rest
            .get(512 + len.next_multiple_of(512)..)
            .ok_or_else(bad)?;
        if head[156] == b'L' && pending.is_none() {
            pending = Some(text(bytes)?.trim_end_matches('\0'));
            continue;
        }
        let name = pending.take().unwrap_or(text(
            head[..100].split(|&b| b == 0).next().ok_or_else(bad)?,
        )?);
        match head[156] {
            0 | b'0' if !name.ends_with('/') => {
                entry(name, bytes, octal(&head[100..108])? & 0o111 != 0)?
            }
            b'5' if name.ends_with('/') => entry(name, bytes, false)?,
            _ => return Err(bad()),
        }
    }
    Err(bad())
}

fn zip(data: &[u8], mut entry: impl FnMut(&str, &[u8], bool) -> io::Result<()>) -> io::Result<()> {
    let end = data.len().checked_sub(22).ok_or_else(bad)?;
    let e = &data[end..];
    if !e.starts_with(b"PK\x05\x06")
        || long(e, 4) != 0
        || word(e, 8) != word(e, 10)
        || word(e, 20) != 0
    {
        return Err(bad());
    }
    let start = long(e, 16);
    let mut cd = data.get(start..end).ok_or_else(bad)?;
    if cd.len() != long(e, 12) {
        return Err(bad());
    }
    let mut left = 1usize << 30;
    for _ in 0..word(e, 10) {
        let h = cd.get(..46).ok_or_else(bad)?;
        if !h.starts_with(b"PK\x01\x02")
            || word(h, 8) & !0x806 != 0
            || word(h, 34) != 0
            || word(h, 38) & 0x400 != 0
            || !matches!(word(h, 40) >> 12, 0 | 4 | 8)
        {
            return Err(bad());
        }
        let len = long(h, 24);
        left = left.checked_sub(len).ok_or_else(bad)?;
        let name = cd.get(46..46 + word(h, 28)).ok_or_else(bad)?;
        cd = cd
            .get(46 + name.len() + word(h, 30) + word(h, 32)..)
            .ok_or_else(bad)?;
        let local = data.get(long(h, 42)..start).ok_or_else(bad)?;
        let l = local.get(..30).ok_or_else(bad)?;
        if !l.starts_with(b"PK\x03\x04")
            || l[6..26] != h[8..28]
            || local.get(30..30 + word(l, 26)) != Some(name)
        {
            return Err(bad());
        }
        let packed = local
            .get(30 + name.len() + word(l, 28)..)
            .and_then(|s| s.get(..long(h, 20)))
            .ok_or_else(bad)?;
        let decoded;
        let bytes = match word(h, 10) {
            0 => packed,
            8 => {
                decoded = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, len.max(1))
                    .map_err(|_| bad())?;
                &decoded
            }
            _ => return Err(bad()),
        };
        if bytes.len() != len || crc(bytes) != long(h, 16) {
            return Err(bad());
        }
        entry(text(name)?, bytes, false)?;
    }
    if !cd.is_empty() {
        return Err(bad());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec;

    fn zip_file(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut cd = Vec::new();
        for &(name, bytes) in entries {
            let packed = compress_to_vec(bytes, 1);
            let mut h = [0u8; 30];
            h[..4].copy_from_slice(b"PK\x03\x04");
            h[8] = 8;
            for (at, n) in [(14, crc(bytes)), (18, packed.len()), (22, bytes.len())] {
                h[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
            }
            h[26] = name.len() as u8;
            cd.extend(b"PK\x01\x02\0\0");
            cd.extend(&h[4..28]);
            cd.extend([0; 12]);
            cd.extend((data.len() as u32).to_le_bytes());
            cd.extend(name.as_bytes());
            data.extend(h);
            data.extend(name.as_bytes());
            data.extend(packed);
        }
        let mut end = [0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[8] = entries.len() as u8;
        end[10] = end[8];
        end[12..16].copy_from_slice(&(cd.len() as u32).to_le_bytes());
        end[16..20].copy_from_slice(&(data.len() as u32).to_le_bytes());
        data.extend(cd);
        data.extend(end);
        data
    }

    #[test]
    fn verified_zip_install() -> io::Result<()> {
        let root = crate::tests::folder("zip");
        crate::tests::original(&root);
        let prog = format!("dist/{PROGRAM}");
        let data = zip_file(&[
            (&prog, b"new"),
            ("dist/qwnext/ui/a", b"new"),
            ("dist/qwnext/ui/b", b"new"),
            ("dist/qwnext/configs/mine", b"other"),
        ]);
        let release = parse_release(&format!(
            "version 1\nfile file.zip\nsha256 {}\n",
            sha256(&data)
        ))?;
        let pkg = path(&root, "qwnext/update/package")?;
        fs::write(&pkg, b"changed")?;
        assert!(release.install(&root).is_err());
        crate::tests::verify(&root, false);
        fs::write(pkg, data)?;
        release.install(&root)?;
        crate::tests::verify(&root, true);
        rollback(&root)?;
        crate::tests::verify(&root, false);
        fs::remove_dir_all(root)
    }

    #[test]
    fn reject_bad_archives() {
        for name in [
            "a/../x", "a/c:/x", "/etc/x", "a/nul", "a/x.", "a/x ", "a/x:y", "a/\\x",
        ] {
            assert!(unpack(zip_file(&[(name, b"bad")]), |_, _, _| Ok(())).is_err());
        }
        let mut zip = zip_file(&[("a/disguised", b"abc")]);
        for n in 0..zip.len() {
            assert!(unpack(zip[..n].to_vec(), |_, _, _| Ok(())).is_err());
        }
        let cd = long(&zip, zip.len() - 6);
        zip[cd + 41] = 0xa0;
        assert!(unpack(zip.clone(), |_, _, _| Ok(())).is_err());
        zip[cd + 41] = 0;
        zip[14] ^= 1;
        zip[cd + 16] ^= 1;
        assert!(unpack(zip, |_, _, _| Ok(())).is_err());
    }

    #[test]
    fn linux_tar() {
        for kind in *b"021" {
            let mut tar = vec![0u8; 2048];
            tar[..5].copy_from_slice(b"dir/x");
            tar[100..107].copy_from_slice(b"0000755");
            tar[124..135].copy_from_slice(b"00000000003");
            tar[156] = kind;
            tar[148..156].fill(b' ');
            let sum: usize = tar[..512].iter().map(|&b| b as usize).sum();
            tar[148..154].copy_from_slice(format!("{sum:06o}").as_bytes());
            tar[512..515].copy_from_slice(b"abc");
            let mut gzip = vec![31, 139, 8, 0, 0, 0, 0, 0, 0, 3];
            gzip.extend(compress_to_vec(&tar, 1));
            gzip.extend((crc(&tar) as u32).to_le_bytes());
            gzip.extend((tar.len() as u32).to_le_bytes());
            let result = unpack(gzip, |name, data, exec| {
                assert_eq!(name, "x");
                assert_eq!(data, b"abc");
                assert!(exec);
                Ok(())
            });
            assert_eq!(result.is_ok(), kind == b'0');
        }
    }
}
