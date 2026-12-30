//! QTV address parsing and handshake answer/auth reply matching `src/net/qtv.cpp`.

use crate::proto::checksum::{md4_words, sha3_hex};

const LOCKED: &str = "this QTV asks for a password";
const MOST_HEADER: usize = 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QtvAddress {
    pub stream: String,
    pub host: String,
}

impl QtvAddress {
    /// Parses `[STREAM@]HOST[:PORT]` (defaulting port to `:28000`).
    pub fn parse(text: &str) -> Option<Self> {
        let (stream, host_raw) = match text.rfind('@') {
            Some(0) => return None,
            Some(at) => (&text[..at], &text[at + 1..]),
            None => ("", text),
        };
        let is_plain = |b: u8| (33..127).contains(&b) && !matches!(b, b'"' | b';' | b'\\');
        let is_host = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':');
        if host_raw.is_empty()
            || host_raw.len() > 128
            || stream.len() > 128
            || !host_raw.bytes().all(is_host)
            || !stream.bytes().all(is_plain)
        {
            return None;
        }
        let host = if host_raw.contains(':') {
            host_raw.to_string()
        } else {
            format!("{host_raw}:28000")
        };
        Some(Self {
            stream: stream.to_string(),
            host,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QtvAnswer {
    pub error: String,
    pub rest: usize,
    pub auth: String,
    pub challenge: String,
}

impl QtvAnswer {
    /// Parses a QTV proxy header up to `\n\n`.
    /// Returns `None` while incomplete; `error` is empty when the MVD stream begins at `rest`.
    pub fn read(got: &[u8]) -> Option<Self> {
        let all = &got[..got.len().min(MOST_HEADER)];
        const HELLO: &[u8] = b"QTVSV ";
        let prefix_len = all.len().min(HELLO.len());
        if all[..prefix_len] != HELLO[..prefix_len] {
            return Some(Self {
                error: "this is not a QTV".into(),
                ..Self::default()
            });
        }
        let Some(end) = all.windows(2).position(|part| part == b"\n\n") else {
            return if got.len() >= MOST_HEADER {
                Some(Self {
                    error: "this is not a QTV".into(),
                    ..Self::default()
                })
            } else {
                None
            };
        };
        let mut version_bytes = all
            .get(HELLO.len()..all.len().min(HELLO.len() + 8))
            .unwrap_or_default()
            .iter()
            .copied()
            .skip_while(u8::is_ascii_whitespace)
            .peekable();
        let negative = version_bytes.peek() == Some(&b'-');
        if negative || version_bytes.peek() == Some(&b'+') {
            version_bytes.next();
        }
        let version = version_bytes
            .take_while(u8::is_ascii_digit)
            .fold(0_u32, |value, digit| {
                value
                    .saturating_mul(10)
                    .saturating_add(u32::from(digit - b'0'))
            });
        if negative || version != 1 {
            return Some(Self {
                error: "this QTV speaks another version".into(),
                ..Self::default()
            });
        }
        let mut a = Self {
            error: "the QTV has no such game now".to_string(),
            rest: end + 2,
            ..Self::default()
        };
        for line in all[..end].split(|byte| *byte == b'\n') {
            let (key, value_raw) = match line.iter().position(|byte| *byte == b':') {
                Some(colon) => (&line[..colon], &line[colon + 1..]),
                None => (line, b"".as_slice()),
            };
            let mut value = String::new();
            for b in value_raw.iter().copied().take(200) {
                if (32..127).contains(&b) && (b != b' ' || !value.is_empty()) {
                    value.push(b as char);
                }
            }
            if key == b"PERROR" && value.contains("common auth method") {
                return Some(Self {
                    error: LOCKED.to_string(),
                    ..Self::default()
                });
            }
            if key == b"PERROR" || key == b"TERROR" {
                return Some(Self {
                    error: format!("QTV: {value}"),
                    ..Self::default()
                });
            }
            if key == b"AUTH" && value != "NONE" {
                a.error = LOCKED.to_string();
                a.auth = value;
            } else if key == b"CHALLENGE" {
                a.challenge = value;
            }
            if key == b"BEGIN" {
                a.error.clear();
                break;
            }
        }
        Some(a)
    }

    /// Computes the challenge-response digest for `SHA3_512` or legacy `MD4`.
    pub fn reply(&self, password: &str) -> String {
        if self.challenge.len() < 8 {
            return String::new();
        }
        let both = format!("{}{password}", self.challenge);
        if self.auth == "SHA3_512" {
            return sha3_hex(both.as_bytes());
        }
        if self.auth != "MD4" {
            return String::new();
        }
        let w = md4_words(both.as_bytes());
        format!("{:X}{:X}{:X}{:X}", w[0], w[1], w[2], w[3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_address_and_handshake() {
        let a = QtvAddress::parse("4@qtv.example.net");
        assert_eq!(
            a,
            Some(QtvAddress {
                stream: "4".into(),
                host: "qtv.example.net:28000".into()
            })
        );
        assert_eq!(QtvAddress::parse("@bad"), None);

        let ok = QtvAnswer::read(b"QTVSV 1\nBEGIN: match\n\nMVD");
        assert_eq!(
            ok.as_ref().map(|x| (x.error.as_str(), x.rest)),
            Some(("", 22))
        );
        assert_eq!(QtvAnswer::read(b"QTVSV 1\n"), None);

        let auth = QtvAnswer::read(b"QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: 12345678\n\n");
        assert!(auth.is_some());
        if let Some(ans) = auth {
            assert_eq!(ans.reply("secret").len(), 128);
        }
    }
}
