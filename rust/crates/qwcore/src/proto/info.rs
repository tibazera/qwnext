//! Quake info strings remain raw bytes, including non-UTF-8 player names.
use std::collections::BTreeMap;

pub fn set_key(info: &mut Vec<u8>, key: &[u8], value: &[u8]) -> bool {
    set_key_within(info, key, value, 196)
}
/// The same for an info string of another length: a server's own may be longer.
pub fn set_key_within(info: &mut Vec<u8>, key: &[u8], value: &[u8], most: usize) -> bool {
    let invalid = |s: &[u8]| s.len() > 63 || s.iter().any(|c| *c == b'\\' || *c == b'"');
    if key.is_empty() || invalid(key) || invalid(value) {
        return false;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while info.get(i) == Some(&b'\\') {
        let ks = i + 1;
        let Some(relative) = info
            .get(ks..)
            .and_then(|s| s.iter().position(|c| *c == b'\\'))
        else {
            break;
        };
        let ke = ks + relative;
        let ve = info
            .get(ke + 1..)
            .and_then(|s| s.iter().position(|c| *c == b'\\'))
            .map_or(info.len(), |n| ke + 1 + n);
        if info.get(ks..ke) != Some(key) {
            out.extend_from_slice(&info[i..ve]);
        }
        i = ve;
    }
    out.extend_from_slice(&info[i..]);
    if !value.is_empty() {
        out.push(b'\\');
        out.extend_from_slice(key);
        out.push(b'\\');
        out.extend_from_slice(value);
    }
    if out.len() > most {
        return false;
    }
    *info = out;
    true
}
pub fn pairs(info: &[u8]) -> BTreeMap<Vec<u8>, Vec<u8>> {
    let fields: Vec<_> = info.split(|c| *c == b'\\').collect();
    let start = usize::from(info.first() == Some(&b'\\'));
    let mut out = BTreeMap::new();
    for pair in fields.get(start..).unwrap_or_default().as_chunks::<2>().0 {
        out.entry(pair[0].to_vec())
            .or_insert_with(|| pair[1].to_vec());
    }
    out
}
#[derive(Debug, Default, Clone)]
pub struct PlayerInfo {
    pub id: i32,
    pub info: Vec<u8>,
    pub entered: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_delete_and_malformed_tail() {
        let mut info = b"\\name\\old\\name\\duplicate\\team\\red".to_vec();
        assert!(set_key(&mut info, b"name", b"new"));
        assert_eq!(info, b"\\team\\red\\name\\new");
        assert!(set_key(&mut info, b"name", b""));
        assert_eq!(info, b"\\team\\red");
        let previous = info.clone();
        assert!(!set_key(&mut info, b"bad\\key", b"x"));
        assert_eq!(info, previous);
        let mut info = b"\\broken".to_vec();
        assert!(set_key(&mut info, b"a", b"b"));
        assert_eq!(info, b"\\broken\\a\\b");
        assert_eq!(
            pairs(b"\\name\\first\\name\\second")[b"name".as_slice()],
            b"first"
        );
    }
}
