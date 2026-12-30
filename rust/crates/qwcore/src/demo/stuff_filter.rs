//! Incremental cbuf_svc command filtering. Incomplete commands remain buffered.
#[derive(Default)]
pub struct StuffFilter {
    pending: Vec<u8>,
    overflow: bool,
}
pub fn command_name(raw: &[u8]) -> Vec<u8> {
    let command: Vec<_> = raw.iter().copied().filter(|c| *c != b'\r').collect();
    let start = command
        .iter()
        .position(|c| !matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(command.len());
    let command = &command[start..];
    if command.starts_with(b"//") {
        return Vec::new();
    }
    let name = if command.first() == Some(&b'"') {
        let rest = &command[1..];
        &rest[..rest.iter().position(|c| *c == b'"').unwrap_or(rest.len())]
    } else {
        &command[..command
            .iter()
            .position(|c| *c <= b' ')
            .unwrap_or(command.len())]
    };
    name.iter().map(u8::to_ascii_lowercase).collect()
}
impl StuffFilter {
    pub const MAX_PENDING: usize = 8192;
    pub fn overflow(&self) -> bool {
        self.overflow
    }
    pub fn feed(&mut self, text: &[u8]) -> Vec<u8> {
        if text.len() > Self::MAX_PENDING.saturating_sub(self.pending.len()) {
            self.overflow = true;
            return Vec::new();
        }
        self.pending.extend_from_slice(text);
        let mut out = Vec::new();
        let mut start = 0;
        loop {
            let mut quoted = false;
            let mut comment = false;
            let mut i = start;
            while i < self.pending.len() {
                let c = self.pending[i];
                if c == b'\n' {
                    break;
                }
                if c == b'"' {
                    quoted = !quoted;
                }
                if !comment && !quoted {
                    if c == b'/' && self.pending.get(i + 1) == Some(&b'/') {
                        comment = true;
                    } else if c == b';' {
                        break;
                    }
                }
                i += 1;
            }
            if i == self.pending.len() {
                break;
            }
            let name = command_name(&self.pending[start..i]);
            if name != b"packet" && !name.contains(&b'$') {
                out.extend_from_slice(&self.pending[start..=i]);
            }
            start = i + 1;
        }
        self.pending.drain(..start);
        out
    }
}
