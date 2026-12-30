//! The scripting of Quake configs: `$names`, `if`, sums, and which weapon a list of them picks. No I/O: the client runs the
//! commands. Rules after ezQuake's `cmd.c`, `cl_input.c` and `teamplay.c`, as in `src/client/script.cpp`.
//!
//! A text of the game has one byte for a letter, and most of them are not ASCII. Here each byte is the `char` of the same
//! number: [`from_bytes`] and [`to_bytes`] go between the two.

use regex_lite::Regex;

/// What `$name` stands for longer than this is cut.
const LONGEST: usize = 4096;

pub fn from_bytes(text: &[u8]) -> String {
    text.iter().map(|&b| char::from(b)).collect()
}

/// What has no byte becomes `?`.
pub fn to_bytes(text: &str) -> Vec<u8> {
    let byte = |c| u8::try_from(u32::from(c)).unwrap_or(b'?');
    text.chars().map(byte).collect()
}

/// The commands of a line: `;` between them outside quotes, and `//` ends it.
pub fn statements(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut all = line.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '"' => quoted = !quoted,
            '/' if !quoted && all.peek() == Some(&'/') => break,
            ';' if !quoted => {
                out.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out
}

/// The words of a command; quotes hold one together.
pub fn split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = line.trim_start_matches([' ', '\t']);
    while !rest.is_empty() {
        let (word, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_at(rest.find([' ', '\t']).unwrap_or(rest.len())),
        };
        words.push(word.to_owned());
        rest = after.trim_start_matches([' ', '\t']);
    }
    words
}

/// `$NAME` outside quotes becomes its value. NAME runs to a space or the next `$`, and its longest beginning that has a value
/// counts: `$qtdm2$qt` is `"dm2"`. Names that nobody knows stay as they are.
pub fn expand(line: &str, mut value: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        quoted ^= c == '"';
        if c != '$' || quoted {
            out.push(c);
            continue;
        }
        let end = rest.find(|c: char| c <= ' ' || c == '$');
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        let name = word.to_ascii_lowercase();
        let ends = name.char_indices().map(|(at, c)| at + c.len_utf8());
        let ends: Vec<usize> = ends.take(64).collect();
        let found = ends.iter().rev();
        let found = found
            .copied()
            .find_map(|end| Some((value(&name[..end])?, end)));
        match found {
            Some((text, end)) => {
                out.push_str(&text);
                out.push_str(&word[end..]);
            }
            None => {
                out.push('$');
                out.push_str(word);
            }
        }
        rest = after;
        if out.len() > LONGEST {
            return out.chars().take(LONGEST).collect();
        }
    }
    out
}

fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|v: &f64| v.is_finite())
}

/// The number that a text begins with, as `atof`: 0 if none.
pub fn leading(text: &str) -> f64 {
    let text = text.trim_start();
    let mut end = 0;
    let mut dot = false;
    for (at, c) in text.char_indices() {
        match c {
            '+' | '-' if at == 0 => {}
            '.' if !dot => dot = true,
            '0'..='9' => {}
            _ => break,
        }
        end = at + 1;
    }
    text[..end].parse().unwrap_or(0.0)
}

fn compare(a: &str, op: &str, b: &str) -> Option<bool> {
    let numbers = number(a).zip(number(b));
    let (x, y) = numbers.unwrap_or_else(|| (leading(a), leading(b)));
    let same = numbers.map_or(a == b, |(x, y)| x == y);
    Some(match op {
        "=" | "==" => same,
        "!=" | "<>" => !same,
        ">" => x > y,
        "<" => x < y,
        ">=" => x >= y,
        "<=" => x <= y,
        "isin" => b.contains(a),
        "!isin" => !b.contains(a),
        "=~" | "!~" if a.len() <= 512 && b.len() <= 128 => {
            Regex::new(b).ok()?.is_match(a) == (op == "=~")
        }
        _ => return None,
    })
}

/// The words of a condition in brackets, without them; and how many of `words` it took.
fn condition(words: &[String]) -> Option<(Vec<String>, usize)> {
    let mut out: Vec<String> = Vec::new();
    let (mut depth, mut quoted) = (0, false);
    for (i, word) in words.iter().enumerate() {
        let mut fresh = !quoted;
        if quoted && let Some(last) = out.last_mut() {
            last.push(' ');
        }
        for c in word.chars() {
            match c {
                '\'' => {
                    if !quoted {
                        out.push(String::new());
                    }
                    fresh = quoted;
                    quoted = !quoted;
                }
                '(' | ')' if !quoted => {
                    depth += if c == '(' { 1 } else { -1 };
                    fresh = true;
                }
                _ => {
                    if std::mem::take(&mut fresh) {
                        out.push(String::new());
                    }
                    if let Some(last) = out.last_mut() {
                        last.push(c);
                    }
                }
            }
        }
        if depth <= 0 {
            return Some((out, i + 1));
        }
    }
    None
}

/// `if A OP B [then] COMMAND [else COMMAND]`, already split and expanded: the command to run (empty: none), or `None` if the
/// line is wrong. Also `if (A OP B and A OP B...) then ...`, from left to right, with 'text' in quotes.
pub fn if_command(words: &[String]) -> Option<String> {
    let first = words.get(1)?;
    let (yes, rest) = if first.starts_with('(') {
        let (terms, taken) = condition(&words[1..])?;
        let mut result = None;
        let mut join = "and";
        for part in terms.chunks(4) {
            let [a, op, b, more @ ..] = part else {
                return None;
            };
            let one = compare(a, op, b)?;
            result = Some(match (result, join) {
                (None, _) => one,
                (Some(old), "and") => old && one,
                (Some(old), _) => old || one,
            });
            join = match more.first().map(|j| j.to_ascii_lowercase()).as_deref() {
                None | Some("and" | "&&") => "and",
                Some("or" | "||") => "or",
                _ => return None,
            };
        }
        (result?, &words[1 + taken..])
    } else {
        let [_, a, op, b, rest @ ..] = words else {
            return None;
        };
        (compare(a, op, b)?, rest)
    };
    if rest.is_empty() {
        return None;
    }
    let is = |word: &String, name: &str| word.eq_ignore_ascii_case(name);
    let or = rest.iter().position(|w| is(w, "else"));
    let part = if yes {
        let from = usize::from(is(&rest[0], "then"));
        rest.get(from..or.unwrap_or(rest.len()))
    } else {
        or.and_then(|at| rest.get(at + 1..))
    };
    Some(part.unwrap_or_default().join(" "))
}

/// As Quake prints a number: no zeros at the end.
pub fn number_text(v: f64) -> String {
    let text = format!("{v:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

/// `set_calc NAME A OP B`, or A alone, from A on: `+ - * / % div mod and or`, and `strlen`, `int`, `substr`.
pub fn calculate(words: &[String], value: impl Fn(&str) -> Option<String>) -> Option<String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let whole = |v: f64| (v.is_finite() && v.abs() <= 1e15).then(|| number_text(v));
    let sum = match *words.as_slice() {
        [name, text] if name.eq_ignore_ascii_case("strlen") => {
            return Some(text.chars().count().to_string());
        }
        [name, n] if name.eq_ignore_ascii_case("int") => number(n)?.trunc(),
        [name, text, at, ref many @ ..] if name.eq_ignore_ascii_case("substr") => {
            let text = value(&text.to_ascii_lowercase()).unwrap_or_else(|| text.to_owned());
            let at: usize = at.parse().ok()?;
            let many: usize = many.first().map_or(Some(1), |n| n.parse().ok())?;
            let known = at <= text.chars().count() && many <= 1024;
            return known.then(|| text.chars().skip(at).take(many).collect());
        }
        [a] => number(a)?,
        [a, op, b] => {
            let (a, b) = (number(a)?, number(b)?);
            let truth = |t: bool| f64::from(u8::from(t));
            match op.to_ascii_lowercase().as_str() {
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                "and" => truth(a != 0.0 && b != 0.0),
                "or" => truth(a != 0.0 || b != 0.0),
                "/" if b != 0.0 => a / b,
                "div" if b != 0.0 => (a / b).trunc(),
                "%" | "mod" if b != 0.0 => a % b,
                _ => return None,
            }
        }
        _ => return None,
    };
    whole(sum)
}

/// Quake's own characters: `$x8d`, `$R` and friends; outside of chat, `^x` for x in the second colour.
pub fn fun_chars(text: &str, chat: bool) -> String {
    let mark = |c| {
        Some(match c {
            '\\' => 0x0d,
            ':' => 0x0a,
            '[' => 0x10,
            ']' => 0x11,
            'G' => 0x86,
            'R' => 0x87,
            'Y' => 0x88,
            'B' => 0x89,
            'W' => 0x84,
            '(' => 0x80,
            '=' => 0x81,
            ')' => 0x82,
            'a' => 0x83,
            '<' => 0x1d,
            '-' => 0x1e,
            '>' => 0x1f,
            ',' => 0x1c,
            '.' => 0x9c,
            'b' => 0x8b,
            'c' | 'd' => 0x8d,
            '$' | '^' => c as u8,
            '0'..='9' => c as u8 - b'0' + 0x12,
            _ => return None,
        })
    };
    let all: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = all.get(i) {
        let next = all.get(i + 1).copied();
        let hex = |at: usize| all.get(at).and_then(|c| c.to_digit(16));
        i += 1;
        match (c, next) {
            ('$', Some('x')) if hex(i + 1).is_some() && hex(i + 2).is_some() => {
                let code = hex(i + 1).unwrap_or(0) * 16 + hex(i + 2).unwrap_or(0);
                out.push(char::from_u32(code).filter(|_| code > 0).unwrap_or(' '));
                i += 3;
            }
            ('$', Some(n)) if let Some(byte) = mark(n) => {
                out.push(char::from(byte));
                i += 1;
            }
            ('^', Some(n @ '!'..='\x7f')) if !chat => {
                out.push(char::from(n as u8 | 0x80));
                i += 1;
            }
            _ => out.push(c),
        }
    }
    out
}

/// The text in pieces of one colour: `&cRGB` starts one, `&r` ends it. `None` = the usual colour. Never empty.
pub fn color_runs(text: &str) -> Vec<(Option<[u8; 3]>, String)> {
    let mut out: Vec<(Option<[u8; 3]>, String)> = vec![(None, String::new())];
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let color = rest.strip_prefix("&c").and_then(|after| {
            let mut digits = after.chars().map(|c| c.to_digit(16));
            let mut one = || digits.next().flatten().map(|d| (d * 17) as u8);
            Some([one()?, one()?, one()?])
        });
        let (wanted, taken) = if color.is_some() {
            (color, 5)
        } else if rest.starts_with("&r") {
            (None, 2)
        } else {
            if let Some((_, last)) = out.last_mut() {
                last.push(c);
            }
            rest = &rest[c.len_utf8()..];
            continue;
        };
        rest = &rest[taken..];
        match out.last_mut() {
            Some((color, text)) if text.is_empty() => *color = wanted,
            Some((color, _)) if *color == wanted => {}
            _ => out.push((wanted, String::new())),
        }
    }
    if out.len() > 1 && out.last().is_some_and(|(_, t)| t.is_empty()) {
        out.pop();
    }
    out
}

/// Without the codes of colour: for what cannot show them.
pub fn plain(text: &str) -> String {
    let runs = color_runs(text).into_iter();
    let all: String = runs.map(|(_, t)| t).collect();
    all.replace(['{', '}'], "")
}

/// The commands of an alias with `%1` to `%9` (its arguments), `%0` and `%*` (all of them) filled in.
pub fn arguments(body: &str, words: &[String]) -> String {
    let mut out = String::new();
    let mut all = body.chars().peekable();
    while let Some(c) = all.next() {
        match (c, all.peek()) {
            ('%', Some('*' | '0')) => out.push_str(&words.get(1..).unwrap_or_default().join(" ")),
            ('%', Some(&n @ '1'..='9')) => {
                let word = words.get(n as usize - '0' as usize);
                out.push_str(word.map_or("", |w| w));
            }
            _ => {
                out.push(c);
                continue;
            }
        }
        all.next();
    }
    out
}

pub type Stats = [i32; 32];

pub const HEALTH: usize = 0;
pub const AMMO: usize = 3;
pub const ARMOR: usize = 4;
pub const SHELLS: usize = 6;
pub const NAILS: usize = 7;
pub const ROCKETS: usize = 8;
pub const CELLS: usize = 9;
pub const ACTIVE: usize = 10;
pub const ITEMS: usize = 15;

/// By weapon, 1 (axe) to 8 (lightning): its bit in the items, where its ammunition is, and how much a shot takes.
const GUNS: [(i32, Option<usize>, i32); 8] = [
    (4096, None, 0),
    (1, Some(SHELLS), 1),
    (2, Some(SHELLS), 2),
    (4, Some(NAILS), 1),
    (8, Some(NAILS), 2),
    (16, Some(ROCKETS), 1),
    (32, Some(ROCKETS), 1),
    (64, Some(CELLS), 1),
];

/// The bit of a weapon in the items; 0 if there is none of this number.
pub fn gun_item(weapon: usize) -> i32 {
    let gun = weapon.checked_sub(1).and_then(|w| GUNS.get(w));
    gun.map_or(0, |g| g.0)
}

/// The first weapon of the list that the player has with ammunition for a shot.
pub fn best_weapon(order: &[u8], stats: &Stats) -> Option<u8> {
    order.iter().copied().find(|&n| {
        let gun = usize::from(n).checked_sub(1).and_then(|w| GUNS.get(w));
        gun.is_some_and(|&(item, ammo, needs)| {
            stats[ITEMS] & item != 0 && ammo.is_none_or(|a| stats[a] >= needs)
        })
    })
}

/// The weapon in the hands, 0 = none.
pub fn held_weapon(stats: &Stats) -> u8 {
    let at = GUNS.iter().position(|g| g.0 == stats[ACTIVE]);
    at.map_or(0, |a| a as u8 + 1)
}

/// What follows `weapon`: numbers in the order of preference, or 10 and 12 for the next and the previous one that can fire.
pub fn read_weapons(words: &[String], stats: &Stats, order: &[u8]) -> Option<Vec<u8>> {
    let next: Option<Vec<u8>> = words.iter().map(|w| w.parse().ok()).collect();
    let next = next.filter(|n| !n.is_empty())?;
    let step = match next[0] {
        10 => 1,
        12 => 7,
        _ => return Some(next.into_iter().take(10).collect()),
    };
    let from = best_weapon(order, stats).or(order.first().copied());
    let from = from.unwrap_or(1).clamp(1, 8);
    let round: Vec<u8> = (1..=8).map(|k| (from - 1 + step * k) % 8 + 1).collect();
    Some(vec![best_weapon(&round, stats).unwrap_or(1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        split(line)
    }

    #[test]
    fn splits_lines() {
        assert_eq!(statements("a \"b;c\"; d // e; f"), ["a \"b;c\"", " d "]);
        assert_eq!(words("say \"a b\"  c\td"), ["say", "a b", "c", "d"]);
        assert_eq!(words("x \"open"), ["x", "open"]);
        assert_eq!(to_bytes(&from_bytes(b"\x10\xe1\xff")), b"\x10\xe1\xff");
    }

    #[test]
    fn expands_the_longest_name() {
        let value = |n: &str| match n {
            "qt" => Some("\"".to_owned()),
            "a" => Some("1".to_owned()),
            "ab" => Some("2".to_owned()),
            _ => None,
        };
        assert_eq!(
            expand("$qtdm2$qt $abc $x \"$a\" $", value),
            "\"dm2\" 2c $x \"$a\" $"
        );
        assert_eq!(expand("a\u{e1}$a\u{e1}", value), "a\u{e1}1\u{e1}");
    }

    #[test]
    fn conditions() {
        let run = |line: &str| if_command(&words(line));
        assert_eq!(run("if 1 = 1.0 then a b else c").as_deref(), Some("a b"));
        assert_eq!(run("if 2 < 1 a else c d").as_deref(), Some("c d"));
        assert_eq!(run("if 2 < 1 a").as_deref(), Some(""));
        assert_eq!(run("if rl isin \"my rl\" a").as_deref(), Some("a"));
        assert_eq!(run("if dm3 =~ ^dm[0-9]$ a else b").as_deref(), Some("a"));
        let long = "if (1 == 1 and 'a b' == 'a b') then x else y";
        assert_eq!(run(long).as_deref(), Some("x"));
        assert_eq!(run("if (1 == 2 or 3 > 2) then x").as_deref(), Some("x"));
        assert_eq!(run("if 1 ? 2 a"), None);
        assert_eq!(run("if (1 == 1"), None);
        assert_eq!(run("if"), None);
    }

    #[test]
    fn sums() {
        let run = |line: &str| calculate(&words(line), |n| (n == "v").then(|| "hello".into()));
        assert_eq!(run("7 / 2").as_deref(), Some("3.5"));
        assert_eq!(run("7 div 2").as_deref(), Some("3"));
        assert_eq!(run("1 / 0"), None);
        assert_eq!(run("strlen abc").as_deref(), Some("3"));
        assert_eq!(run("substr v 1 3").as_deref(), Some("ell"));
        assert_eq!(run("substr v 9"), None);
        assert_eq!(number_text(-0.0000001), "0");
        assert_eq!(leading("12.5px"), 12.5);
        assert_eq!(leading("x"), 0.0);
    }

    #[test]
    fn letters_and_colors() {
        assert_eq!(
            to_bytes(&fun_chars("$x8d$R$[a$] ^b $z", true)),
            b"\x8d\x87\x10a\x11 ^b $z"
        );
        assert_eq!(to_bytes(&fun_chars("^b$5", false)), b"\xe2\x17");
        let runs = color_runs("a&cf00b&rc&czz");
        let red = Some([255, 0, 0]);
        let wanted = [(None, "a"), (red, "b"), (None, "c&czz")];
        assert_eq!(runs, wanted.map(|(c, t)| (c, t.to_owned())));
        assert_eq!(plain("{&cf00rl&cfff} x"), "rl x");
        assert_eq!(arguments("say %1 %* %5%", &words("a b c")), "say b b c %");
    }

    #[test]
    fn weapons() {
        let mut stats = [0; 32];
        stats[ITEMS] = 4096 | 1 | 32 | 64;
        stats[SHELLS] = 5;
        stats[ROCKETS] = 1;
        assert_eq!(best_weapon(&[8, 7, 2], &stats), Some(7));
        assert_eq!(best_weapon(&[8], &stats), None);
        stats[ACTIVE] = 32;
        assert_eq!(held_weapon(&stats), 7);
        assert_eq!(
            read_weapons(&words("8 7 1"), &stats, &[1]),
            Some(vec![8, 7, 1])
        );
        assert_eq!(read_weapons(&words("10"), &stats, &[7]), Some(vec![1]));
        assert_eq!(read_weapons(&words("12"), &stats, &[7]), Some(vec![2]));
        assert_eq!(read_weapons(&words("rl"), &stats, &[7]), None);
        assert_eq!(read_weapons(&[], &stats, &[7]), None);
    }
}
