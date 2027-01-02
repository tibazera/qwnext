//! The words of the pages in the language of the player.

use std::borrow::Cow;
use std::collections::HashMap;

/// Before a name that somebody chose: never a word of ours.
const NAME: char = '\u{2060}';
/// Before words that are shown in capitals once translated.
const CAPITALS: char = '\u{2061}';

/// What is written in a page, to what is shown. Empty = as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words(pub HashMap<String, String>);

impl Words {
    pub fn parse(table: &str) -> Self {
        Self(
            table
                .lines()
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_once(" = "))
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        )
    }

    /// `None`: as it is. While a value is still missing (`{{`), the mark stays for when it is in.
    pub fn shown<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
        if let Some(name) = text.strip_prefix(NAME) {
            return (!text.contains("{{")).then_some(Cow::Borrowed(name));
        }
        if let Some(words) = text.strip_prefix(CAPITALS) {
            if text.contains("{{") {
                return None;
            }
            let words = self.shown(words).unwrap_or(Cow::Borrowed(words));
            return Some(words.chars().map(capital).collect::<String>().into());
        }
        self.0.get(text).map(|t| Cow::Borrowed(t.as_str()))
    }
}

/// Of the letters up to U+00FF; those that would become two letters, or leave them, stay.
fn capital(c: char) -> char {
    match c {
        'a'..='z' => c.to_ascii_uppercase(),
        'à'..='þ' if c != '÷' => char::from_u32(c as u32 - 32).unwrap_or(c),
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_and_words() {
        let words = Words([("Play".to_owned(), "Começar já ÷ß".to_owned())].into());
        assert_eq!(words.shown("Play").as_deref(), Some("Começar já ÷ß"));
        assert_eq!(words.shown("Quit"), None);
        assert_eq!(words.shown("\u{2060}Play").as_deref(), Some("Play"));
        assert_eq!(words.shown("\u{2060}{{name}}"), None);
        assert_eq!(
            words.shown("\u{2061}Play").as_deref(),
            Some("COMEÇAR JÁ ÷ß")
        );
        assert_eq!(words.shown("\u{2061}{{a}}"), None);
    }
}
