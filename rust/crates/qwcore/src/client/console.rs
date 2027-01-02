//! Client console scrollback, line editing, history, tab-completion, and Cbuf splitting
//! matching `src/client/console.cpp`.

use std::collections::VecDeque;

/// Drops the last UTF-8 code point from `s` (never splits a multi-byte character).
pub fn pop_utf8(s: &mut String) {
    s.pop();
}

/// Client console state (` key): scrollback buffer and single editing line.
#[derive(Clone, Debug, Default)]
pub struct Console {
    pub open: bool,
    pub input: String,
    /// Number of bytes in `input` positioned after the cursor.
    pub after: usize,
    lines: VecDeque<String>,
    history: Vec<String>,
    history_pos: usize,
    pub log: Option<String>,
}

impl Console {
    pub fn is_chat(line: &str, mode: i32, known: impl FnOnce(&str) -> bool) -> bool {
        let line = line.trim_start_matches([' ', '\t']);
        if mode == 0 || line.starts_with(['/', '\\']) {
            return false;
        }
        Self::split(line).first().is_some_and(|word| {
            !word.is_empty() && (mode == 1 || !known(&word.to_ascii_lowercase()))
        })
    }

    pub const MAX_LINES: usize = 200;
    pub const MAX_INPUT: usize = 1024;
    const MAX_HISTORY: usize = 64;

    pub fn new() -> Self {
        Self::default()
    }

    /// Splits `text` on `\n`, appends to scrollback, and drops oldest past [`Self::MAX_LINES`].
    pub fn print(&mut self, text: &str) {
        if let Some(log) = &mut self.log {
            log.push_str(text);
            log.push('\n');
        }
        let mut i = 0usize;
        while i <= text.len() {
            let e = text[i..].find('\n').map_or(text.len(), |off| i + off);
            if e > i || e < text.len() {
                self.lines.push_back(text[i..e].to_string());
            }
            if e == text.len() {
                break;
            }
            i = e + 1;
        }
        while self.lines.len() > Self::MAX_LINES {
            self.lines.pop_front();
        }
    }

    pub fn lines(&self) -> &VecDeque<String> {
        &self.lines
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// Quake Cbuf splitter: `;` outside quotes separates commands, `//` outside quotes ends the line.
    pub fn statements(line: &str) -> Vec<String> {
        let mut out = vec![String::new()];
        let mut quoted = false;
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let c = bytes[i];
            if c == b'"' {
                quoted = !quoted;
            }
            if !quoted && c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            if !quoted && c == b';' {
                out.push(String::new());
                i += 1;
                continue;
            }
            if let Some(ch) = line[i..].chars().next() {
                if let Some(last) = out.last_mut() {
                    last.push(ch);
                }
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        out
    }

    /// Splits a single command statement into whitespace-delimited words, honoring double quotes.
    pub fn split(line: &str) -> Vec<String> {
        let mut words = Vec::new();
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b' ' || bytes[i] == b'\t' {
                i += 1;
                continue;
            }
            if bytes[i] == b'"' {
                let start = i + 1;
                match line[start..].find('"') {
                    Some(rel) => {
                        words.push(line[start..start + rel].to_string());
                        i = start + rel + 1;
                    }
                    None => {
                        words.push(line[start..].to_string());
                        break;
                    }
                }
            } else {
                let end = line[i..]
                    .find([' ', '\t'])
                    .map_or(bytes.len(), |rel| i + rel);
                words.push(line[i..end].to_string());
                i = end;
            }
        }
        words
    }

    /// Takes the current input line, echoes it, records it in history, and returns it.
    pub fn submit(&mut self) -> String {
        let line = std::mem::take(&mut self.input);
        self.after = 0;
        if line.is_empty() {
            return String::new();
        }
        self.print(&format!("] {line}"));
        if self.history.last().is_none_or(|last| last != &line) {
            self.history.push(line.clone());
        }
        if self.history.len() > Self::MAX_HISTORY {
            self.history.remove(0);
        }
        self.history_pos = self.history.len();
        line
    }

    pub fn write(&mut self, line: &str) {
        self.input = line.to_string();
        self.after = 0;
    }

    pub fn cursor(&self) -> usize {
        self.input
            .len()
            .saturating_sub(self.after.min(self.input.len()))
    }

    /// Inserts a single line of text at the cursor (truncates at `\r` or `\n`, replaces `\t` with space).
    pub fn insert(&mut self, text: &str) {
        let end = text.find(['\r', '\n']).unwrap_or(text.len());
        let line = text[..end].replace('\t', " ");
        if self.input.len() + line.len() <= Self::MAX_INPUT {
            let at = self.cursor();
            self.input.insert_str(at, &line);
        }
    }

    /// Erases one UTF-8 character before (`forward = false`) or after (`forward = true`) the cursor.
    pub fn erase(&mut self, forward: bool) {
        if forward {
            if self.after == 0 {
                return;
            }
            self.move_cursor(1);
        }
        let end = self.cursor();
        let mut head = self.input[..end].to_string();
        pop_utf8(&mut head);
        self.input.drain(head.len()..end);
    }

    /// Moves the cursor: `-2` start, `2` end, `-1`/`1` one UTF-8 character left/right.
    pub fn move_cursor(&mut self, to: i32) {
        let mut at = self.cursor();
        if to == -2 {
            at = 0;
        } else if to == 2 {
            at = self.input.len();
        } else if to < 0 && at > 0 {
            at -= 1;
            while at > 0 && !self.input.is_char_boundary(at) {
                at -= 1;
            }
        } else if to > 0 && at < self.input.len() {
            at += 1;
            while at < self.input.len() && !self.input.is_char_boundary(at) {
                at += 1;
            }
        }
        self.after = self.input.len() - at;
    }

    /// Tab-completes the last word when the cursor is at the end of `input`.
    pub fn complete(&mut self, names: &[String]) {
        self.complete_with(names, None);
    }
    pub fn complete_with(&mut self, names: &[String], tell: Option<&dyn Fn(&str) -> String>) {
        if self.after != 0 {
            return;
        }
        let (before, word) = match self.input.rfind(' ') {
            Some(pos) => (&self.input[..=pos], &self.input[pos + 1..]),
            None => ("", self.input.as_str()),
        };
        let hits: Vec<&str> = names
            .iter()
            .filter(|n| n.starts_with(word))
            .map(String::as_str)
            .collect();
        let Some(&first) = hits.first() else {
            return;
        };
        let mut common = first;
        for &h in &hits[1..] {
            while !h.starts_with(common) {
                let mut new_len = common.len();
                if new_len == 0 {
                    break;
                }
                new_len -= 1;
                while new_len > 0 && !common.is_char_boundary(new_len) {
                    new_len -= 1;
                }
                common = &common[..new_len];
            }
        }
        if hits.len() == 1 {
            self.input = format!("{before}{common} ");
        } else if common.len() > word.len() {
            self.input = format!("{before}{common}");
        } else if hits.len() <= 20
            && let Some(tell) = tell
        {
            for h in hits {
                self.print(&format!("  {}", tell(h)));
            }
        } else {
            let mut all = String::new();
            for (idx, h) in hits.iter().take(60).enumerate() {
                if idx > 0 {
                    all.push_str("  ");
                }
                all.push_str(h);
            }
            if hits.len() > 60 {
                all.push_str(&format!("  ... {} more", hits.len() - 60));
            }
            self.print(&all);
        }
    }

    /// Exports command history excluding lines containing `pass`, `auth` or `_token` (case-insensitive).
    pub fn history(&self) -> String {
        let mut text = String::new();
        for h in &self.history {
            let low = h.to_ascii_lowercase();
            if !low.contains("pass") && !low.contains("auth") && !low.contains("_token") {
                text.push_str(h);
                text.push('\n');
            }
        }
        text
    }

    /// Restores command history from newline-separated text (keeps the most recent 64 entries).
    pub fn remember(&mut self, text: &str) {
        self.history.clear();
        for line in text.lines() {
            let trimmed = line.strip_suffix('\r').unwrap_or(line);
            if !trimmed.is_empty() {
                self.history.push(trimmed.to_string());
            }
        }
        if self.history.len() > Self::MAX_HISTORY {
            let drop_count = self.history.len() - Self::MAX_HISTORY;
            self.history.drain(0..drop_count);
        }
        self.history_pos = self.history.len();
    }

    pub fn history_up(&mut self) {
        self.after = 0;
        if self.history.is_empty() {
            return;
        }
        if self.history_pos > 0 {
            self.history_pos -= 1;
        }
        self.input = self.history[self.history_pos].clone();
    }

    pub fn history_down(&mut self) {
        self.after = 0;
        if self.history_pos + 1 >= self.history.len() {
            self.history_pos = self.history.len();
            self.input.clear();
            return;
        }
        self.history_pos += 1;
        self.input = self.history[self.history_pos].clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_and_split_respect_quotes_and_comments() {
        let stmts = Console::statements(r#"name "a;b"; fov 110 // comment; ignored"#);
        assert_eq!(stmts.len(), 2);
        assert_eq!(Console::split(&stmts[0]), vec!["name", "a;b"]);
        assert_eq!(Console::split(&stmts[1]), vec!["fov", "110"]);
    }

    #[test]
    fn editing_history_and_completion() {
        let mut c = Console::new();
        c.insert("con");
        let cmds = vec!["connect".to_string(), "con_clear".to_string()];
        c.complete(&cmds);
        assert_eq!(c.input, "con");
        c.insert("n");
        c.complete(&cmds);
        assert_eq!(c.input, "connect ");

        let submitted = c.submit();
        assert_eq!(submitted, "connect ");
        c.write("rcon_password secret");
        c.submit();
        assert_eq!(c.history(), "connect \n");

        c.history_up();
        assert_eq!(c.input, "rcon_password secret");
        c.history_up();
        assert_eq!(c.input, "connect ");
        c.history_down();
        assert_eq!(c.input, "rcon_password secret");
        c.history_down();
        assert_eq!(c.input, "");
    }

    #[test]
    fn paste_truncates_at_newline_and_handles_utf8() {
        let mut c = Console::new();
        c.insert("olá\nquit");
        assert_eq!(c.input, "olá");
        c.erase(false);
        assert_eq!(c.input, "ol");
        c.move_cursor(-1);
        c.insert("x");
        assert_eq!(c.input, "oxl");
    }
}
