//! Keeps `packet` commands out of recordings: who played one would send datagrams to whatever address the server wrote.

/// What ezQuake's `cbuf_svc` holds.
const MOST: usize = 8192;

/// Splits what the server stuffs into commands as ezQuake does with it (`Cbuf_ExecuteEx` with `cl_curlybraces 0`): the text
/// piles up across messages, and only whole commands come out.
#[derive(Debug, Default)]
pub struct StuffFilter {
    waiting: Vec<u8>,
    overflow: bool,
}

/// The name of a command as ezQuake reads it, in lower case.
fn command_name(command: &[u8]) -> Vec<u8> {
    let mut text: Vec<u8> = command.iter().copied().filter(|&c| c != b'\r').collect();
    let start = text.iter().position(|c| !matches!(c, b' ' | b'\t' | b'\n'));
    text.drain(..start.unwrap_or(text.len()));
    if text.starts_with(b"//") {
        return Vec::new();
    }
    let name = match &text[..] {
        [b'"', rest @ ..] => rest.split(|&c| c == b'"').next(),
        all => all.split(|&c| c <= b' ').next(),
    };
    name.unwrap_or_default().to_ascii_lowercase()
}

/// How long the first command is, with what ends it: a line break, or a `;` outside quotes and comments.
fn command_end(text: &[u8]) -> Option<usize> {
    let (mut quoted, mut comment) = (false, false);
    for (i, &c) in text.iter().enumerate() {
        match c {
            b'\n' => return Some(i + 1),
            b'"' => quoted = !quoted,
            _ if comment || quoted => {}
            b'/' if text.get(i + 1) == Some(&b'/') => comment = true,
            b';' => return Some(i + 1),
            _ => {}
        }
    }
    None
}

impl StuffFilter {
    /// The text to write in place of this one; it may be empty.
    pub fn feed(&mut self, text: &[u8]) -> Vec<u8> {
        if self.waiting.len() + text.len() > MOST {
            self.overflow = true;
            return Vec::new();
        }
        self.waiting.extend(text);
        let mut out = Vec::new();
        while let Some(end) = command_end(&self.waiting) {
            let command: Vec<u8> = self.waiting.drain(..end).collect();
            // a '$' in the name turns into something else only when it is run
            let name = command_name(&command[..end - 1]);
            if name != b"packet" && !name.contains(&b'$') {
                out.extend(command);
            }
        }
        out
    }

    /// More came without an end than a client keeps: the recording cannot follow any more.
    pub fn overflow(&self) -> bool {
        self.overflow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filtered(pieces: &[&str]) -> String {
        let mut f = StuffFilter::default();
        let out = pieces.iter().flat_map(|p| f.feed(p.as_bytes())).collect();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn packet_never_comes_out() {
        assert_eq!(filtered(&["a;packet x y;b\n"]), "a;b\n");
        assert_eq!(filtered(&["PAC", "KET 1.2.3.4 \"x;y\"\nbf\n"]), "bf\n");
        assert_eq!(filtered(&["pack\ret x\r\n", "ok\r\n"]), "ok\r\n");
        assert_eq!(filtered(&["  \"packet\" x\n"]), "");
        assert_eq!(filtered(&["$cmd x\n"]), "");
    }

    #[test]
    fn the_rest_stays_byte_for_byte() {
        for text in [
            "say \"a;packet b\"\n",
            "// packet; packet x\n",
            "echo packet\n",
            ";;\n",
        ] {
            assert_eq!(filtered(&[text]), text);
        }
        assert_eq!(filtered(&["alias a b"]), ""); // waits for the rest
    }

    #[test]
    fn it_holds_as_much_as_the_client() {
        let mut f = StuffFilter::default();
        f.feed(&[b'a'; MOST]);
        assert!(!f.overflow());
        f.feed(b"a");
        assert!(f.overflow());
    }
}
