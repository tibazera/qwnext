//! Whole-record boundaries for MVD files and incremental QTV buffers.
use std::ops::Range;
#[derive(Debug, Clone)]
pub struct Record {
    pub delta_ms: u8,
    pub kind: u8,
    pub who: usize,
    pub recipients: u32,
    pub payload: Range<usize>,
    pub end: usize,
}
pub fn probe(data: &[u8], offset: usize) -> Result<Option<Record>, super::DemoError> {
    let Some(head) = data.get(offset..).and_then(|s| s.get(..2)) else {
        return Ok(None);
    };
    let delta_ms = head[0];
    let kind = head[1] & 7;
    let who = usize::from(head[1] >> 3);
    let mut at = offset + 2;
    if kind == 2 {
        let end = at
            .checked_add(8)
            .ok_or_else(|| super::DemoError::new("MVD record offset overflow"))?;
        return Ok((end <= data.len()).then_some(Record {
            delta_ms,
            kind,
            who,
            recipients: u32::MAX,
            payload: at..end,
            end,
        }));
    }
    if !matches!(kind, 1 | 3 | 4 | 5 | 6) {
        return Err(super::DemoError::new("corrupt MVD record type"));
    }
    let recipients = if kind == 3 {
        let Some(bytes) = data.get(at..).and_then(|s| s.get(..4)) else {
            return Ok(None);
        };
        at += 4;
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    } else if kind == 4 {
        1_u32 << who
    } else {
        u32::MAX
    };
    let Some(bytes) = data.get(at..).and_then(|s| s.get(..4)) else {
        return Ok(None);
    };
    let length = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    at += 4;
    if length > 65536 {
        return Err(super::DemoError::new("corrupt MVD message length"));
    }
    let end = at
        .checked_add(length as usize)
        .ok_or_else(|| super::DemoError::new("MVD record offset overflow"))?;
    if end > data.len() {
        return Ok(None);
    }
    Ok(Some(Record {
        delta_ms,
        kind,
        who,
        recipients,
        payload: at..end,
        end,
    }))
}
pub fn gunzip(file: Vec<u8>) -> Vec<u8> {
    if file.len() < 18 || file[..3] != [0x1f, 0x8b, 8] {
        return file;
    }
    let flags = file[3];
    let mut at = 10_usize;
    if flags & 4 != 0 {
        at += 2 + usize::from(u16::from_le_bytes([file[10], file[11]]));
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            let Some(rest) = file.get(at..) else {
                return file;
            };
            let Some(end) = rest.iter().position(|c| *c == 0) else {
                return file;
            };
            at += end + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let n = file.len();
    let size = u32::from_le_bytes([file[n - 4], file[n - 3], file[n - 2], file[n - 1]]) as usize;
    if at + 8 > n || size == 0 || size > 1 << 30 || size / 1100 > n {
        return file;
    }
    match miniz_oxide::inflate::decompress_to_vec_with_limit(&file[at..n - 8], size) {
        Ok(out) if out.len() == size => out,
        _ => file,
    }
}
