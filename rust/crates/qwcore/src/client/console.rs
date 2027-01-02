//! The lines of the console and the one being written. What a line does is not its business.

use std::collections::VecDeque;

const MOST_LINES: usize = 1000;
const MOST_HISTORY: usize = 100;
const LONGEST: usize = 1024;

#[derive(Clone, Debug, Default)]
pub struct Console {
    lines: VecDeque<String>,
    pub input: String,
    /// Letters of the input after the cursor.
    after: usize,
    history: Vec<String>,
    /// Which line of the history is shown, from the newest.
    back: usize,
    /// Lines scrolled up.
    pub scroll: usize,
    /// Everything that is printed, while somebody keeps it.
    pub log: Option<String>,
}

/// Letters of [`Console::log`].
const LONGEST_LOG: usize = 16 << 20;

impl Console {
    pub fn print(&mut self, text: &str) {
        if let Some(log) = self.log.as_mut().filter(|l| l.len() < LONGEST_LOG) {
            log.push_str(text);
            log.push('\n');
        }
        for line in text.split('\n') {
            self.lines.push_back(line.to_owned());
            if self.scroll > 0 {
                self.scroll += 1; // what is being read stays where it is
            }
        }
        while self.lines.len() > MOST_LINES {
            self.lines.pop_front();
        }
        self.scroll = self.scroll.min(self.lines.len());
    }

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.scroll = 0;
    }

    pub fn scroll_by(&mut self, up: i32) {
        let to = self.scroll as i64 + i64::from(up);
        self.scroll = to.clamp(0, self.lines.len() as i64) as usize;
    }

    /// Puts a text in the place of the input.
    pub fn write(&mut self, line: &str) {
        self.input = line.to_owned();
        self.after = 0;
    }

    /// In bytes from the start of the input.
    pub fn cursor(&self) -> usize {
        let letters = self.input.chars().count() - self.after;
        let at = self.input.char_indices().nth(letters);
        at.map_or(self.input.len(), |(at, _)| at)
    }

    /// At the cursor, one line: what follows a line break of a pasted text is left out, so that it never runs by itself.
    pub fn insert(&mut self, text: &str) {
        let line = text.split(['\r', '\n']).next().unwrap_or_default();
        let line: String = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .collect();
        if self.input.len() + line.len() <= LONGEST {
            self.input.insert_str(self.cursor(), &line);
        }
    }

    pub fn erase(&mut self, forward: bool) {
        let at = self.cursor();
        if forward && self.after > 0 {
            self.input.remove(at);
            self.after -= 1;
        } else if !forward && let Some((before, _)) = self.input[..at].char_indices().next_back() {
            self.input.remove(before);
        }
    }

    /// Letters to the right; past an end it stops there.
    pub fn step(&mut self, right: i32) {
        let most = self.input.chars().count() as i64;
        let after = self.after as i64 - i64::from(right);
        self.after = after.clamp(0, most) as usize;
    }

    pub fn recall(&mut self, older: bool) {
        self.back = if older {
            (self.back + 1).min(self.history.len())
        } else {
            self.back.saturating_sub(1)
        };
        let line = self.history.len().checked_sub(self.back);
        let line = line.and_then(|at| self.history.get(at));
        let line = line.cloned().unwrap_or_default();
        self.write(&line);
    }

    /// What was written before, the oldest first.
    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn remember(&mut self, lines: impl IntoIterator<Item = String>) {
        self.history.extend(lines);
        let more = self.history.len().saturating_sub(MOST_HISTORY);
        self.history.drain(..more);
    }

    /// The input, which is empty then.
    pub fn submit(&mut self) -> String {
        let line = std::mem::take(&mut self.input);
        self.after = 0;
        self.back = 0;
        self.scroll = 0;
        self.print(&format!("] {line}"));
        if !line.trim().is_empty() && self.history.last() != Some(&line) {
            self.history.push(line.clone());
            if self.history.len() > MOST_HISTORY {
                self.history.remove(0);
            }
        }
        line
    }

    /// Tab: the last word becomes the longest beginning of the names that start like it.
    pub fn complete<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        if self.after > 0 {
            return;
        }
        let at = self.input.rfind(' ').map_or(0, |at| at + 1);
        let word = self.input[at..].to_owned();
        let mut hits: Vec<&str> = names.filter(|n| n.starts_with(&word)).collect();
        hits.sort_unstable();
        hits.dedup();
        let (Some(first), Some(last)) = (hits.first(), hits.last()) else {
            return;
        };
        let pairs = first.chars().zip(last.chars());
        let common: String = pairs.take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
        if common.len() > word.len() || hits.len() == 1 {
            self.input.truncate(at);
            self.input.push_str(&common);
            if hits.len() == 1 {
                self.input.push(' ');
            }
            return;
        }
        let mut all = hits.iter().take(60).copied().collect::<Vec<_>>().join("  ");
        if hits.len() > 60 {
            all.push_str(&format!("  ... {} more", hits.len() - 60));
        }
        self.print(&all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_the_line() {
        let mut c = Console::default();
        c.insert("ab\u{e1}\u{e7}\nquit");
        c.step(-1);
        c.erase(false);
        assert_eq!(c.input, "ab\u{e7}");
        c.erase(true);
        c.insert("d");
        assert_eq!(c.input, "abd");
        c.step(-9);
        c.erase(false);
        c.insert("x");
        assert_eq!(c.submit(), "xabd");
        c.write("two");
        c.submit();
        c.recall(true);
        c.recall(true);
        assert_eq!(c.input, "xabd");
        c.recall(false);
        assert_eq!(c.input, "two");
        c.recall(false);
        assert_eq!(c.input, "");
        assert_eq!(c.lines().last(), Some("] two"));
    }

    #[test]
    fn completes_names() {
        let names = || ["fov", "forward", "echo", "fov"].into_iter();
        let mut c = Console::default();
        c.write("bind x f");
        c.complete(names());
        assert_eq!(c.input, "bind x fo");
        c.complete(names());
        assert_eq!(c.lines().last(), Some("forward  fov"));
        c.write("e");
        c.complete(names());
        assert_eq!(c.input, "echo ");
    }
}
