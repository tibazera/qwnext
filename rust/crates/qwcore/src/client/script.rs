//! Quake config scripting: `$name` expansion, `if`, expressions, weapon selection, color runs,
//! links, alias argument substitution, and `demo_jump_status` matching `src/client/script.cpp`.

use std::collections::BTreeMap;

pub type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;
pub type WeaponOrder = [i32; 10];

/// Lower-cases ASCII characters (Quake names are case-insensitive).
pub fn lower_name(s: &str) -> String {
    s.to_ascii_lowercase()
}

/// Expands `$NAME` outside double quotes using longest matching prefix (up to 64 bytes).
pub fn expand_names(line: &str, value: Lookup<'_>) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            quoted = !quoted;
        }
        if bytes[i] != b'$' || quoted {
            if let Some(ch) = line[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
            break;
        }
        i += 1;
        let start = i;
        while i < bytes.len() && bytes[i] > 32 && bytes[i] != b'$' {
            i += 1;
        }
        let name = lower_name(&line[start..i]);
        let mut found: Option<(usize, String)> = None;
        let mut n = name.len().min(64);
        while n > 0 {
            if let Some(v) = value(&name[..n]) {
                found = Some((n, v));
                break;
            }
            n -= 1;
        }
        match found {
            Some((len, v)) => {
                out.push_str(&v);
                if start + len < i {
                    out.push_str(&line[start + len..i]);
                }
            }
            None => {
                out.push('$');
                out.push_str(&line[start..i]);
            }
        }
        if out.len() > 4096 {
            let mut end = 4096;
            while end > 0 && !out.is_char_boundary(end) {
                end -= 1;
            }
            out.truncate(end);
            return out;
        }
    }
    out
}

fn parse_number(s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let v: f64 = s.parse().ok()?;
    v.is_finite().then_some(v)
}

fn prefix_number(s: &str) -> f64 {
    let trimmed = s.trim_start();
    let mut end = 0usize;
    let bytes = trimmed.as_bytes();
    if bytes.first().is_some_and(|b| *b == b'-' || *b == b'+') {
        end += 1;
    }
    let mut seen_dot = false;
    while end < bytes.len() {
        let b = bytes[end];
        if b.is_ascii_digit() {
            end += 1;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            end += 1;
        } else {
            break;
        }
    }
    trimmed[..end].parse::<f64>().unwrap_or(0.0)
}

/// Formats a floating-point number as Quake prints a cvar (no trailing zeros).
pub fn number_text(v: f64) -> String {
    let mut s = format!("{v:.6}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".to_string() } else { s }
}

fn compare(a: &str, op: &str, b: &str) -> Option<bool> {
    let ax = parse_number(a);
    let by = parse_number(b);
    let numbers = ax.is_some() && by.is_some();
    let x = ax.unwrap_or_else(|| prefix_number(a));
    let y = by.unwrap_or_else(|| prefix_number(b));
    let yes = match op {
        "=" | "==" => {
            if numbers {
                x == y
            } else {
                a == b
            }
        }
        "!=" | "<>" => {
            if numbers {
                x != y
            } else {
                a != b
            }
        }
        ">" => x > y,
        "<" => x < y,
        ">=" => x >= y,
        "<=" => x <= y,
        "isin" => b.contains(a),
        "!isin" => !b.contains(a),
        "=~" | "!~" => super::pattern::search(a, b)? == (op == "=~"),
        _ => return None,
    };
    Some(yes)
}

/// Evaluates `if A OP B [then] COMMAND [else COMMAND]`.
/// Returns `Some("")` when the condition is false without an `else` branch.
pub fn if_command(words: &[String]) -> Option<String> {
    if words.len() < 3 {
        return None;
    }
    let mut i = 4usize;
    let result: Option<bool> = if words[1].starts_with('(') {
        let mut t: Vec<String> = Vec::new();
        let mut depth = 0i32;
        let mut quoted: Option<char> = None;
        let mut idx = 1usize;
        while idx < words.len() && (idx == 1 || depth > 0) {
            let mut fresh = quoted.is_none();
            if quoted.is_some()
                && let Some(last) = t.last_mut()
            {
                last.push(' ');
            }
            for c in words[idx].chars() {
                if let Some(q) = quoted {
                    if c == q {
                        quoted = None;
                        fresh = true;
                    } else if let Some(last) = t.last_mut() {
                        last.push(c);
                    }
                    continue;
                }
                if c == '\'' {
                    quoted = Some(c);
                    t.push(String::new());
                    continue;
                }
                if c == '(' || c == ')' {
                    depth += if c == '(' { 1 } else { -1 };
                    fresh = true;
                    continue;
                }
                if fresh {
                    t.push(String::new());
                    fresh = false;
                }
                if let Some(last) = t.last_mut() {
                    last.push(c);
                }
            }
            idx += 1;
        }
        i = idx;
        if depth != 0 {
            return None;
        }
        let mut acc: Option<bool> = None;
        let mut k = 0usize;
        while k + 2 < t.len() {
            let one = compare(&t[k], &t[k + 1], &t[k + 2])?;
            if k == 0 {
                acc = Some(one);
            } else {
                let join = lower_name(&t[k - 1]);
                let prev = acc?;
                acc = Some(match join.as_str() {
                    "and" | "&&" => prev && one,
                    "or" | "||" => prev || one,
                    _ => return None,
                });
            }
            k += 4;
        }
        acc
    } else if words.len() >= 5 {
        compare(&words[1], &words[2], &words[3])
    } else {
        None
    };
    let yes = result?;
    if i >= words.len() {
        return None;
    }
    if yes {
        if lower_name(&words[i]) == "then" {
            i += 1;
        }
    } else {
        while i < words.len() && lower_name(&words[i]) != "else" {
            i += 1;
        }
        i += 1;
    }
    let mut out = String::new();
    while i < words.len() && !(yes && lower_name(&words[i]) == "else") {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&words[i]);
        i += 1;
    }
    Some(out)
}

/// Evaluates `set_calc` arguments: `strlen`, `int`, `substr`, single number, or binary op.
pub fn calculate(words: &[String], value: Option<Lookup<'_>>) -> Option<String> {
    if words.iter().any(|w| w.len() > 1024) {
        return None;
    }
    if words.len() == 2 && lower_name(&words[0]) == "strlen" {
        return Some(words[1].len().to_string());
    }
    if words.len() == 2 && lower_name(&words[0]) == "int" {
        let a = parse_number(&words[1])?;
        if a.abs() <= 1e15 {
            return Some(number_text(a.trunc()));
        }
        return None;
    }
    if (words.len() == 3 || words.len() == 4) && lower_name(&words[0]) == "substr" {
        let s = match value {
            Some(f) => f(&lower_name(&words[1])).unwrap_or_else(|| words[1].clone()),
            None => words[1].clone(),
        };
        let a = parse_number(&words[2])?;
        let b = if words.len() == 4 {
            parse_number(&words[3])?
        } else {
            1.0
        };
        if a < 0.0
            || a > s.len() as f64
            || b < 0.0
            || b > 1024.0
            || a != a.trunc()
            || b != b.trunc()
        {
            return None;
        }
        let start = a as usize;
        let len = b as usize;
        let end = start.saturating_add(len).min(s.len());
        return Some(s[start..end].to_string());
    }
    let a = parse_number(words.first()?)?;
    if words.len() == 1 {
        return Some(number_text(a));
    }
    if words.len() != 3 {
        return None;
    }
    let b = parse_number(&words[2])?;
    let op = lower_name(&words[1]);
    let r = match op.as_str() {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "and" => f64::from(a != 0.0 && b != 0.0),
        "or" => f64::from(a != 0.0 || b != 0.0),
        "/" if b != 0.0 => a / b,
        "div" if b != 0.0 => (a / b).trunc(),
        "%" | "mod" if b != 0.0 => a % b,
        _ => return None,
    };
    if !r.is_finite() || r.abs() > 1e15 {
        return None;
    }
    Some(number_text(r))
}

struct ExprParser<'a> {
    text: &'a str,
    pos: usize,
    depth: usize,
    value: Option<Lookup<'a>>,
}

impl<'a> ExprParser<'a> {
    fn space(&mut self) {
        while self.pos < self.text.len() && self.text.as_bytes()[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn is_named(&self, k: usize) -> bool {
        self.text
            .as_bytes()
            .get(k)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'.')
    }

    fn took(&mut self, op: &str) -> bool {
        self.space();
        if !self.text[self.pos..].starts_with(op) {
            return false;
        }
        if op
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic())
            && self.is_named(self.pos + op.len())
        {
            return false;
        }
        self.pos += op.len();
        true
    }

    fn level(&mut self, n: u8) -> Option<f64> {
        self.depth += 1;
        if self.depth > 400 {
            self.depth -= 1;
            return None;
        }
        let res = self.level_inner(n);
        self.depth -= 1;
        res
    }

    fn level_inner(&mut self, n: u8) -> Option<f64> {
        if n == 5 {
            if self.took("-") {
                return Some(-self.level(5)?);
            }
            if self.took("!") {
                return Some(f64::from(self.level(5)? == 0.0));
            }
            if self.took("(") {
                let v = self.level(0)?;
                if !self.took(")") {
                    return None;
                }
                return Some(v);
            }
            self.space();
            let from = self.pos;
            while self.is_named(self.pos) {
                self.pos += 1;
            }
            let word = &self.text[from..self.pos];
            if let Some(v) = parse_number(word) {
                return Some(v);
            }
            if let Some(f) = self.value
                && !word.is_empty()
                && let Some(held) = f(&lower_name(word))
            {
                return parse_number(&held);
            }
            return None;
        }

        let mut a = self.level(n + 1)?;
        loop {
            match n {
                0 => {
                    if !self.took("||") && !self.took("or") {
                        return Some(a);
                    }
                    let b = self.level(1)?;
                    a = f64::from(a != 0.0 || b != 0.0);
                }
                1 => {
                    if !self.took("&&") && !self.took("and") {
                        return Some(a);
                    }
                    let b = self.level(2)?;
                    a = f64::from(a != 0.0 && b != 0.0);
                }
                2 => {
                    if self.took("<=") {
                        a = f64::from(a <= self.level(3)?);
                    } else if self.took(">=") {
                        a = f64::from(a >= self.level(3)?);
                    } else if self.took("==") {
                        a = f64::from(a == self.level(3)?);
                    } else if self.took("!=") {
                        a = f64::from(a != self.level(3)?);
                    } else if self.took("<") {
                        a = f64::from(a < self.level(3)?);
                    } else if self.took(">") {
                        a = f64::from(a > self.level(3)?);
                    } else {
                        return Some(a);
                    }
                }
                3 => {
                    if self.took("+") {
                        a += self.level(4)?;
                    } else if self.took("-") {
                        a -= self.level(4)?;
                    } else {
                        return Some(a);
                    }
                }
                _ => {
                    let times = self.took("*");
                    let over = !times && self.took("/");
                    if !times && !over && !self.took("%") {
                        return Some(a);
                    }
                    let b = self.level(5)?;
                    if !times && b == 0.0 {
                        return None;
                    }
                    a = if times {
                        a * b
                    } else if over {
                        a / b
                    } else {
                        a % b
                    };
                }
            }
        }
    }
}

/// Evaluates an expression with numbers, variable names, `()`, `!`, `-`, `*`, `/`, `%`, `+`, comparisons, `and`/`or`.
pub fn evaluate(text: &str, value: Option<Lookup<'_>>) -> Option<String> {
    if text.len() > 1024 {
        return None;
    }
    let mut parser = ExprParser {
        text,
        pos: 0,
        depth: 0,
        value,
    };
    let v = parser.level(0)?;
    parser.space();
    if parser.pos != text.len() || !v.is_finite() || v.abs() > 1e15 {
        return None;
    }
    Some(number_text(v))
}

pub fn valid_rate(s: &str) -> bool {
    (3..=6).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.parse::<i32>().is_ok_and(|v| (500..=300_000).contains(&v))
}

pub fn demo_multiplier(percent: &str) -> Option<f64> {
    if percent.len() > 32 {
        return None;
    }
    let v = parse_number(percent)?;
    ((10.0..=1600.0).contains(&v)).then_some(v / 100.0)
}

pub fn record_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 128
        || name.starts_with(' ')
        || name.ends_with(' ')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b' '))
    {
        return false;
    }
    let n = lower_name(name);
    if matches!(n.as_str(), "con" | "prn" | "aux" | "nul") {
        return false;
    }
    !(n.len() == 4
        && (n.starts_with("com") || n.starts_with("lpt"))
        && n.as_bytes()[3].is_ascii_digit())
}

pub fn easy_record_name(date: &str, map: &str, players: &[&str]) -> String {
    let part = |s: &str| -> String {
        let out: String = s
            .bytes()
            .take(24)
            .map(|b| {
                if b.is_ascii_alphanumeric() || b == b'-' {
                    b as char
                } else {
                    '_'
                }
            })
            .collect();
        if out.is_empty() {
            "unknown".to_string()
        } else {
            out
        }
    };
    let mut name = format!("{}_{}", part(date), part(map));
    for p in players {
        if name.len() + 25 > 128 {
            break;
        }
        name.push('_');
        name.push_str(&part(p));
    }
    name
}

pub fn fun_key(key: char) -> String {
    let c = match key {
        'g' | 'r' | 'y' | 'b' | 'w' => key.to_ascii_uppercase(),
        'B' | 'C' => key.to_ascii_lowercase(),
        'a' | '0'..='9' => key,
        c if "[]()=<>-,.".contains(c) => c,
        _ => return String::new(),
    };
    format!("${c}")
}

/// Converts Quake fun-char escapes (`$x8d`, `$R`, `$0..$9`, `^x`).
pub fn fun_chars(s: &str, chat: bool) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'$'
            && i + 3 < b.len()
            && b[i + 1] == b'x'
            && b[i + 2].is_ascii_hexdigit()
            && b[i + 3].is_ascii_hexdigit()
            && let Ok(hex) = std::str::from_utf8(&b[i + 2..i + 4])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(if val != 0 { val } else { b' ' });
            i += 4;
            continue;
        }
        if b[i] == b'$' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            out.push(b[i + 1] - b'0' + 0x12);
            i += 2;
            continue;
        }
        if b[i] == b'$' && i + 1 < b.len() {
            let mapped = match b[i + 1] {
                b'\\' => Some(0x0d),
                b':' => Some(0x0a),
                b'[' => Some(0x10),
                b']' => Some(0x11),
                b'G' => Some(0x86),
                b'R' => Some(0x87),
                b'Y' => Some(0x88),
                b'B' => Some(0x89),
                b'W' => Some(0x84),
                b'(' => Some(0x80),
                b'=' => Some(0x81),
                b')' => Some(0x82),
                b'a' => Some(0x83),
                b'<' => Some(0x1d),
                b'-' => Some(0x1e),
                b'>' => Some(0x1f),
                b',' => Some(0x1c),
                b'.' => Some(0x9c),
                b'b' => Some(0x8b),
                b'c' | b'd' => Some(0x8d),
                b'$' => Some(b'$'),
                b'^' => Some(b'^'),
                _ => None,
            };
            if let Some(m) = mapped {
                out.push(m);
                i += 2;
                continue;
            }
        }
        if !chat && b[i] == b'^' && i + 1 < b.len() && b[i + 1] > b' ' {
            out.push(b[i + 1] | 0x80);
            i += 2;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRun {
    pub css: String,
    pub text: String,
}

/// Splits `&cRGB` / `&r` colored Quake text into uniform-color runs.
pub fn color_runs(s: &str, normal: &str) -> Vec<TextRun> {
    let mut out = vec![TextRun {
        css: normal.to_string(),
        text: String::new(),
    }];
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let push_color = |runs: &mut Vec<TextRun>, css: String| {
        if let Some(last) = runs.last_mut() {
            if last.text.is_empty() {
                last.css = css;
            } else if last.css != css {
                runs.push(TextRun {
                    css,
                    text: String::new(),
                });
            }
        }
    };
    while i < bytes.len() {
        if bytes[i] == b'&'
            && i + 4 < bytes.len()
            && bytes[i + 1] == b'c'
            && bytes[i + 2].is_ascii_hexdigit()
            && bytes[i + 3].is_ascii_hexdigit()
            && bytes[i + 4].is_ascii_hexdigit()
        {
            let r = bytes[i + 2] as char;
            let g = bytes[i + 3] as char;
            let b = bytes[i + 4] as char;
            push_color(&mut out, format!("#{r}{r}{g}{g}{b}{b}"));
            i += 5;
            continue;
        }
        if bytes[i] == b'&' && i + 1 < bytes.len() && bytes[i + 1] == b'r' {
            push_color(&mut out, normal.to_string());
            i += 2;
            continue;
        }
        if let Some(ch) = s[i..].chars().next() {
            if let Some(last) = out.last_mut() {
                last.text.push(ch);
            }
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if out.len() > 1 && out.last().is_some_and(|r| r.text.is_empty()) {
        out.pop();
    }
    out
}

/// Removes `&cRGB`, `&r`, and `{`/`}` markers from text.
pub fn plain_text(s: &str) -> String {
    let mut out = String::new();
    for run in color_runs(s, "") {
        out.push_str(&run.text);
    }
    out.retain(|c| c != '{' && c != '}');
    out
}

/// ezQuake `cvar_in`/`alias_in` (`is_in = true`) and `cvar_out`/`alias_out` (`is_in = false`).
pub fn spliced(mut text: String, piece: &str, options: i32, is_in: bool) -> Option<String> {
    let at = text.find(piece);
    if is_in {
        if (options & 2) != 0 && at.is_some() {
            return None;
        }
        return Some(if (options & 1) != 0 {
            format!("{text}{piece}")
        } else {
            format!("{piece}{text}")
        });
    }
    let pos = at?;
    if (options & 1) == 0 {
        text.replace_range(pos..pos + piece.len(), "");
    }
    Some(text)
}

/// Translates a `qw://HOST[:PORT][/join|/observe|/spectate|/qtv[/PASS]]` link into a safe command line.
pub fn link_command(url: &str) -> String {
    if url.len() > 200 || url.len() < 5 || lower_name(&url[..5]) != "qw://" {
        return String::new();
    }
    let rest = &url[5..];
    let (to, raw_what) = match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash + 1..]),
        None => (rest, ""),
    };
    let (what_part, raw_word) = match raw_what.find('/') {
        Some(end) => (&raw_what[..end], &raw_what[end + 1..]),
        None => (raw_what, ""),
    };
    let word = raw_word.strip_suffix('/').unwrap_or(raw_word);
    let what = lower_name(what_part.split('?').next().unwrap_or(""));
    let plain = |s: &str, also: &str| {
        s.bytes().all(|b| {
            b < 128 && (b.is_ascii_alphanumeric() || also.as_bytes().contains(&b)) && b != 0
        })
    };
    if to.is_empty() || to.starts_with('-') || !plain(to, ".:-_@") || !plain(word, ".-_") {
        return String::new();
    }
    if what == "qtv" || what == "qtvplay" {
        return if word.is_empty() {
            format!("qtvplay {to}")
        } else {
            format!("qtvplay {to} {word}")
        };
    }
    if to.contains('@') {
        return if what.is_empty() {
            format!("qtvplay {to}")
        } else {
            String::new()
        };
    }
    if what.is_empty() || what == "join" || what == "connect" || what == "challenge" {
        return format!("join {to}");
    }
    if what == "observe" || what == "spectate" {
        return format!("observe {to}");
    }
    String::new()
}

/// Substitutes `%1..%9`, `%0`, and `%*` placeholders in an alias body.
pub fn alias_arguments(body: &str, words: &[String]) -> String {
    const ERROR: &str = "echo alias: the line got too long. Does an alias call itself?";
    let mut out = String::new();
    let mut chars = body.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' || !matches!(chars.peek(), Some('0'..='9' | '*')) {
            out.push(ch);
            continue;
        }
        let args = match chars.next() {
            Some('*' | '0') => words.get(1..),
            Some(n) => words
                .get(n as usize - '0' as usize)
                .map(std::slice::from_ref),
            None => None,
        };
        for (i, arg) in args.unwrap_or_default().iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            if arg.len() > 8192usize.saturating_sub(out.len()) {
                return ERROR.into();
            }
            out.push_str(arg);
        }
        if out.len() > 8192 {
            return ERROR.into();
        }
    }
    out
}

/// Computes screen tint RGBA (`0..1`) from powerups, damage, and bonus flashes.
pub fn screen_tint(
    items: i32,
    damage: f64,
    armour: bool,
    bonus: f64,
    strength: &dyn Fn(&str) -> f64,
) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    let mut add = |r: f32, g: f32, b: f32, percent: f64| {
        let a2 = (percent.clamp(0.0, 255.0) / 255.0) as f32;
        if a2 <= 0.0 {
            return;
        }
        let a = out[3] + a2 * (1.0 - out[3]);
        let t = a2 / a;
        let c = [r, g, b];
        for (k, slot) in out[..3].iter_mut().enumerate() {
            *slot = *slot * (1.0 - t) + (c[k] / 255.0) * t;
        }
        out[3] = a;
    };
    let power = |cvar: &str| strength(cvar).clamp(0.0, 1.0);
    add(
        255.0,
        if armour { 60.0 } else { 0.0 },
        if armour { 60.0 } else { 0.0 },
        damage,
    );
    add(215.0, 186.0, 69.0, bonus);
    if (items & 4_194_304) != 0 {
        add(0.0, 0.0, 255.0, 30.0 * power("v_quadcshift"));
    } else if (items & 2_097_152) != 0 {
        add(0.0, 255.0, 0.0, 20.0 * power("v_suitcshift"));
    } else if (items & 524_288) != 0 {
        add(100.0, 100.0, 100.0, 100.0 * power("v_ringcshift"));
    } else if (items & 1_048_576) != 0 {
        add(255.0, 255.0, 0.0, 30.0 * power("v_pentcshift"));
    }
    out
}

/// Returns `true` for ezQuake client/graphics setting prefixes that should never be sent to a server.
pub fn graphics_name(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "gl_", "vid_", "r_", "scr_", "hud_", "con_", "sys_", "cl_", "fs_", "sb_", "qtv_", "demo_",
        "match_", "in_", "v_", "m_", "s_", "tp_",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Picks the first weapon (`1..=8`) in `order` that the player owns with enough ammo.
pub fn best_weapon(order: &WeaponOrder, stats: &[i32; 32], otherwise: i32) -> i32 {
    const GUNS: [(i32, Option<usize>, i32); 9] = [
        (0, None, 0),
        (4096, None, 0),
        (1, Some(6), 1),
        (2, Some(6), 2),
        (4, Some(7), 1),
        (8, Some(7), 2),
        (16, Some(8), 1),
        (32, Some(8), 1),
        (64, Some(9), 1),
    ];
    for &n in order {
        if (1..=8).contains(&n) {
            let (item, ammo, needs) = GUNS[n as usize];
            if (stats[15] & item) != 0 && ammo.is_none_or(|idx| stats[idx] >= needs) {
                return n;
            }
        }
    }
    otherwise
}

/// Weapon currently in hand according to `STAT_ACTIVEWEAPON` (`stats[10]`), or `0`.
pub fn held_weapon(stats: &[i32; 32]) -> i32 {
    const ITEMS: [i32; 8] = [4096, 1, 2, 4, 8, 16, 32, 64];
    for (k, &item) in ITEMS.iter().enumerate() {
        if stats[10] == item {
            return (k + 1) as i32;
        }
    }
    0
}

/// Parses a `weapon ...` command into `order`, resolving `10` / `12` as next/previous firing weapon.
pub fn read_weapons(words: &[String], stats: &[i32; 32], order: &mut WeaponOrder) -> bool {
    if words.len() < 2 {
        return false;
    }
    let mut next = [0i32; 10];
    for (i, w) in words[1..].iter().take(next.len()).enumerate() {
        let Some(v) = parse_number(w) else {
            return false;
        };
        if !(0.0..=255.0).contains(&v) {
            return false;
        }
        next[i] = v as i32;
    }
    if next[0] == 10 || next[0] == 12 {
        let from = best_weapon(order, stats, order[0]);
        let step = if next[0] == 10 { 1 } else { 7 };
        for (k, slot) in next[..8].iter_mut().enumerate() {
            *slot = (from - 1 + step * (k as i32 + 1) + 64) % 8 + 1;
        }
        let picked = best_weapon(&next, stats, 1);
        next = [0; 10];
        next[0] = picked;
    }
    *order = next;
    true
}

/// Core ezQuake script/teamplay variable defaults recognised by `cfgimport`.
pub fn core_script_defaults() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("cl_chatmode", "2"),
        ("msg_filter", "0"),
        ("ignore_qizmo_spec", "0"),
        ("log_readable", "1"),
        ("scr_conspeed", "9999"),
        ("con_textsize", "100"),
        ("scr_textsize", "100"),
        ("menu_textsize", "100"),
        ("s_khz", "44"),
        ("s_desiredsamples", "0"),
        ("mvd_autotrack_lockteam", "0"),
        ("cl_mvinset", "0"),
        ("cl_mvinset_corner", "bottomright"),
        ("cl_mvinset_size", "0.25"),
        ("cl_mvdisplayhud", "1"),
        ("cl_mvinsethud", "1"),
        ("cl_mvinsetcrosshair", "0"),
        ("m_hz", "0"),
        ("gl_simpleitems_ours", "3"),
        ("viewer_keys", "1"),
        ("demo_mvdz", "0"),
        ("gl_powerupshells_weapon", "1"),
        ("m_forward", "1"),
        ("freelook", "1"),
        ("con_funchars_mode", "0"),
        ("cl_sayfilter_sendboth", "0"),
        ("scr_cursor_sensitivity", "1"),
        ("menu_ingame", "1"),
        ("mvd_status", "0"),
        ("cl_hudswap", "0"),
        ("r_tracker_images", "1"),
        ("r_farclip", "16384"),
        ("gl_simpleitems_orientation", "2"),
        ("gl_flashblend", "0"),
        ("r_bloom_tonemap", "0"),
        ("cfg_folder", "game"),
        ("con_completion_format", "4"),
        ("scr_conback", "1"),
        ("menu_sounds", "0.5"),
        ("menu_sparks", "1"),
        ("menu_color", "0 112 240"),
        ("menu_pointer", "1"),
        ("menu_league", "1"),
        ("league_alert", "1"),
        ("league_modes", "1on1"),
        ("league_quick", "0"),
        ("league_mode", "1on1"),
        ("league_region", "sa"),
        ("menu_player", "3"),
        ("menu_player_ours", "1"),
        ("r_texturecache", "1"),
        ("tp_name_axe", "axe"),
        ("tp_name_sg", "sg"),
        ("tp_name_ssg", "ssg"),
        ("tp_name_ng", "ng"),
        ("tp_name_sng", "sng"),
        ("tp_name_gl", "gl"),
        ("tp_name_rl", "{&cf13rl&cfff}"),
        ("tp_name_lg", "{&c2aalg&cfff}"),
        ("tp_weapon_order", "78654321"),
        ("tp_took", "default"),
        ("tp_pickup", "default"),
        ("tp_point", "default"),
        ("tp_msgtriggers", "1"),
        ("rate", "25000"),
        ("cl_safeswitch", "0"),
        ("cl_smartjump", "1"),
        ("cl_socd", "0"),
        ("cl_safestrafe", "0"),
        ("cl_forwardspeed", "400"),
        ("cl_backspeed", "400"),
        ("cl_sidespeed", "400"),
        ("cl_upspeed", "400"),
        ("scr_viewsize", "100"),
        ("v_contrast", "1"),
        ("r_drawflat", "0"),
        ("r_floorcolor", ""),
        ("r_wallcolor", ""),
        ("fx_amount", "1"),
        ("fx_blood_color", ""),
        ("fx_explosion_color", ""),
        ("gl_weather_rain", "0"),
        ("hud_team", "1"),
    ])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusTerm {
    pub stat: usize,
    pub how: char,
    pub value: i32,
    pub negated: bool,
}

/// `demo_jump_status` query matcher (`rl`, `+rl`, `h<1`, `a>100`, `s=`, `!`, `or`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusSearch {
    pub all: Vec<Vec<StatusTerm>>,
}

impl StatusSearch {
    pub fn parse(words: &[String]) -> Result<Self, String> {
        let held = |s: &str| -> Option<i32> {
            match s {
                "sg" => Some(1),
                "ssg" => Some(2),
                "ng" => Some(4),
                "sng" => Some(8),
                "gl" => Some(16),
                "rl" => Some(32),
                "lg" => Some(64),
                "axe" => Some(4096),
                "ga" => Some(8192),
                "ya" => Some(16384),
                "ra" => Some(32768),
                "ring" => Some(1 << 19),
                "pent" => Some(1 << 20),
                "suit" => Some(1 << 21),
                "quad" => Some(1 << 22),
                _ => None,
            }
        };
        let amount_stat = |c: char| -> Option<usize> {
            match c {
                'h' => Some(0),
                'a' => Some(4),
                's' => Some(6),
                'n' => Some(7),
                'r' => Some(8),
                'c' => Some(9),
                _ => None,
            }
        };
        let mut out = Self::default();
        let mut either = false;
        for w in words.iter().skip(1) {
            let mut t = lower_name(w);
            if t == "or" {
                if out.all.is_empty() || either {
                    return Err(w.clone());
                }
                either = true;
                continue;
            }
            let negated = if let Some(rest) = t.strip_prefix('!') {
                t = rest.to_string();
                true
            } else {
                false
            };
            let (hand, key) = match t.strip_prefix('+') {
                Some(rest) => (true, rest),
                None => (false, t.as_str()),
            };
            let term = if let Some(bit) = held(key)
                && (!hand || bit <= 64 || bit == 4096)
            {
                StatusTerm {
                    stat: if hand { 10 } else { 15 },
                    how: if hand { '=' } else { '&' },
                    value: bit,
                    negated,
                }
            } else {
                let mut chars = t.chars();
                let (Some(k), Some(op)) = (chars.next(), chars.next()) else {
                    return Err(w.clone());
                };
                let rest: String = chars.collect();
                let Some(stat) = amount_stat(k) else {
                    return Err(w.clone());
                };
                if !matches!(op, '<' | '>' | '=') {
                    return Err(w.clone());
                }
                let Ok(value) = rest.parse::<i32>() else {
                    return Err(w.clone());
                };
                StatusTerm {
                    stat,
                    how: op,
                    value,
                    negated,
                }
            };
            if either {
                if let Some(last) = out.all.last_mut() {
                    last.push(term);
                }
            } else {
                out.all.push(vec![term]);
            }
            either = false;
        }
        if either || out.all.is_empty() {
            return Err(words.last().cloned().unwrap_or_default());
        }
        Ok(out)
    }

    pub fn holds(&self, stats: &[i32; 32]) -> bool {
        self.all.iter().all(|any| {
            any.iter().any(|t| {
                let v = stats[t.stat];
                let matched = match t.how {
                    '&' => (v & t.value) != 0,
                    '<' => v < t.value,
                    '>' => v > t.value,
                    _ => v == t.value,
                };
                matched != t.negated
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_if_and_evaluate() {
        let lookup = |k: &str| match k {
            "qt" => Some("\"".to_string()),
            "x" => Some("5".to_string()),
            _ => None,
        };
        assert_eq!(expand_names("$qtdm2$qt", &lookup), "\"dm2\"");
        assert_eq!(
            evaluate("2 + 3 * $x".replace("$x", "x").as_str(), Some(&lookup)),
            Some("17".to_string())
        );
        assert_eq!(
            if_command(
                &["if", "5", ">", "2", "then", "echo", "ok", "else", "no"].map(String::from)
            ),
            Some("echo ok".to_string())
        );
        assert_eq!(
            if_command(
                &["if", "1", "==", "2", "echo", "ok", "else", "echo", "no"].map(String::from)
            ),
            Some("echo no".to_string())
        );
    }

    #[test]
    fn links_weapons_and_status_search() {
        assert_eq!(
            link_command("qw://example.com:27500/join"),
            "join example.com:27500"
        );
        assert_eq!(
            link_command("qw://example.com:28000/qtv/pw"),
            "qtvplay example.com:28000 pw"
        );
        assert_eq!(link_command("https://evil.example"), "");

        let mut stats = [0i32; 32];
        stats[0] = 50; // health
        stats[15] = 32 | 64; // RL | LG
        stats[8] = 10; // rockets
        stats[9] = 0; // cells
        stats[10] = 32; // active RL
        assert_eq!(best_weapon(&[8, 7, 6, 5, 4, 3, 2, 1, 0, 0], &stats, 1), 7);
        assert_eq!(held_weapon(&stats), 7);

        let search = StatusSearch::parse(
            &["demo_jump_status", "+rl", "h<60", "or", "quad"].map(String::from),
        );
        assert!(search.is_ok_and(|s| s.holds(&stats)));
    }

    #[test]
    fn color_runs_and_alias_args() {
        let runs = color_runs("&cf00red&r plain", "#ffffff");
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].css, "#ff0000");
        assert_eq!(runs[0].text, "red");
        assert_eq!(plain_text("{&cf00hi&r}"), "hi");
        assert_eq!(
            alias_arguments("say %1 (%*)", &["greet", "world", "!"].map(String::from)),
            "say world (world !)"
        );
    }
}
