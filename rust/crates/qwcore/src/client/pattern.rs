//! Byte-oriented script conditions. Each state runs at most once per input position.

#[derive(Clone)]
enum Test {
    Ahead(Vec<bool>),
    Empty,
    Start,
    End,
    Boundary(bool),
    Bytes(Box<[bool; 256]>),
}
type Graph = Vec<Vec<(Test, usize)>>;

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn character(p: &mut &[u8]) -> Option<(u8, bool)> {
    let (&c, rest) = p.split_first()?;
    *p = rest;
    if c != b'\\' {
        return Some((c, false));
    }
    let (&c, rest) = p.split_first()?;
    *p = rest;
    Some(match c {
        b'd' | b'D' | b's' | b'S' | b'w' | b'W' => (c, true),
        b'n' => (10, false),
        b'r' => (13, false),
        b't' => (9, false),
        b'f' => (12, false),
        b'v' => (11, false),
        b'b' => (8, false),
        b'0' => (0, false),
        b'1'..=b'9' => return None,
        b'x' | b'u' => {
            let (digits, rest) = p.split_at_checked(if c == b'x' { 2 } else { 4 })?;
            *p = rest;
            (
                u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?,
                false,
            )
        }
        _ => (c, false),
    })
}
fn byte_test(p: &mut &[u8]) -> Option<Test> {
    let class = take(p, b'[');
    let invert = class && take(p, b'^');
    let mut set = Box::new([false; 256]);
    if !class && take(p, b'.') {
        set.fill(true);
        set[10] = false;
        set[13] = false;
    } else {
        while !class || !take(p, b']') {
            let (c, special) = character(p)?;
            if special {
                for b in 0..=255u8 {
                    let hit = match c.to_ascii_lowercase() {
                        b'd' => b.is_ascii_digit(),
                        b'w' => word(b),
                        _ => b.is_ascii_whitespace() || b == 11,
                    };
                    set[b as usize] |= hit != c.is_ascii_uppercase();
                }
            } else if class && p.first() == Some(&b'-') && p.get(1) != Some(&b']') {
                *p = &p[1..];
                let (last, false) = character(p)? else {
                    return None;
                };
                if last < c {
                    return None;
                }
                set[c as usize..=last as usize].fill(true);
            } else {
                set[c as usize] = true;
            }
            if !class {
                break;
            }
        }
    }
    if invert {
        for b in set.iter_mut() {
            *b = !*b;
        }
    }
    Some(Test::Bytes(set))
}
fn take(p: &mut &[u8], c: u8) -> bool {
    if p.first() != Some(&c) {
        return false;
    }
    *p = &p[1..];
    true
}
fn state(g: &mut Graph) -> usize {
    g.push(Vec::new());
    g.len() - 1
}

fn count(p: &mut &[u8]) -> Option<usize> {
    let n = p.iter().take_while(|b| b.is_ascii_digit()).count();
    let (digits, rest) = p.split_at(n);
    *p = rest;
    std::str::from_utf8(digits).ok()?.parse().ok()
}

// Duplicate only the preceding atom. Bound expansion even for nested counts.
fn repeat(p: &mut &[u8], g: &mut Graph, a: usize, b: usize) -> Option<usize> {
    let min = count(p)?;
    let max = if !take(p, b',') {
        Some(min)
    } else if p.first() == Some(&b'}') {
        None
    } else {
        Some(count(p)?)
    };
    if !take(p, b'}') || max.is_some_and(|m| m < min) {
        return None;
    }
    take(p, b'?');
    let copies = max.unwrap_or(min.max(1));
    if copies == 0 {
        g.truncate(a + 1);
        g[a].clear();
        return Some(a);
    }
    let width = g.len() - a;
    if copies > 100_000usize.saturating_sub(a) / width {
        return None;
    }
    for k in 1..copies {
        let shift = k * width;
        for i in a..a + width {
            let mut edges = g[i].clone();
            for (_, to) in &mut edges {
                *to += shift;
            }
            g.push(edges);
        }
    }
    for k in 1..copies {
        g[b + (k - 1) * width].push((Test::Empty, a + k * width));
    }
    let last = b + (copies - 1) * width;
    for k in min..copies {
        g[a + k * width].push((Test::Empty, last));
    }
    if max.is_none() {
        g[last].push((Test::Empty, a + (copies - 1) * width));
    }
    Some(last)
}
fn expression(p: &mut &[u8], g: &mut Graph, start: usize, end: usize, text: &[u8]) -> Option<()> {
    loop {
        let mut at = start;
        while let Some(&c) = p.first() {
            if matches!(c, b')' | b'|') {
                break;
            }
            let a = state(g);
            let b = state(g);
            g[at].push((Test::Empty, a));
            if take(p, b'(') {
                if p.starts_with(b"?=") || p.starts_with(b"?!") {
                    let positive = p[1] == b'=';
                    *p = &p[2..];
                    let mut sub = vec![vec![], vec![]];
                    expression(p, &mut sub, 0, 1, text)?;
                    let mut hit = starts(sub, text);
                    if !positive {
                        for v in &mut hit {
                            *v = !*v;
                        }
                    }
                    g[a].push((Test::Ahead(hit), b));
                } else {
                    if let Some(rest) = p.strip_prefix(b"?:") {
                        *p = rest;
                    }
                    expression(p, g, a, b, text)?;
                }
                if !take(p, b')') {
                    return None;
                }
            } else {
                let test = if take(p, b'^') {
                    Test::Start
                } else if take(p, b'$') {
                    Test::End
                } else if p.starts_with(br"\b") || p.starts_with(br"\B") {
                    let yes = p[1] == b'b';
                    *p = &p[2..];
                    Test::Boundary(yes)
                } else if matches!(c, b'*' | b'+' | b'?' | b'{') {
                    return None;
                } else {
                    byte_test(p)?
                };
                g[a].push((test, b));
            }
            if matches!(
                g[a].first(),
                Some((Test::Start | Test::End | Test::Boundary(_), _))
            ) && matches!(p.first(), Some(b'+' | b'*' | b'?' | b'{'))
            {
                return None;
            }
            if take(p, b'{') {
                at = repeat(p, g, a, b)?;
                continue;
            }
            if let Some(&q @ (b'*' | b'+' | b'?')) = p.first() {
                *p = &p[1..];
                take(p, b'?');
                if q != b'+' {
                    g[a].push((Test::Empty, b));
                }
                if q != b'?' {
                    g[b].push((Test::Empty, a));
                }
            }
            at = b;
        }
        g[at].push((Test::Empty, end));
        if !take(p, b'|') {
            return Some(());
        }
    }
}

pub fn search(text: &str, pattern: &str) -> Option<bool> {
    if text.len() > 512 || pattern.len() > 128 {
        return None;
    }
    let mut p = pattern.as_bytes();
    let mut g = vec![vec![], vec![]];
    expression(&mut p, &mut g, 0, 1, text.as_bytes())?;
    if !p.is_empty() {
        return None;
    }
    Some(starts(g, text.as_bytes()).contains(&true))
}

// Walk backwards to obtain all matching starts in one pass, including for lookahead.
fn starts(graph: Graph, text: &[u8]) -> Vec<bool> {
    let mut g: Graph = (0..graph.len()).map(|_| Vec::new()).collect();
    for (from, edges) in graph.into_iter().enumerate() {
        for (test, to) in edges {
            g[to].push((test, from));
        }
    }
    let mut hits = vec![false; text.len() + 1];
    let mut open = Vec::new();
    let mut next = Vec::new();
    let mut seen = vec![false; g.len()];
    for i in (0..=text.len()).rev() {
        seen.fill(false);
        open.push(1);
        while let Some(n) = open.pop() {
            if n == 0 {
                hits[i] = true;
                continue;
            }
            if seen[n] {
                continue;
            }
            seen[n] = true;
            for (test, to) in &g[n] {
                match test {
                    Test::Empty => open.push(*to),
                    Test::Start if i == 0 => open.push(*to),
                    Test::End if i == text.len() => open.push(*to),
                    Test::Boundary(yes)
                        if ((i > 0 && word(text[i - 1]))
                            != text.get(i).is_some_and(|&b| word(b)))
                            == *yes =>
                    {
                        open.push(*to)
                    }
                    Test::Ahead(hit) if hit[i] => open.push(*to),
                    Test::Bytes(set) if i > 0 && set[text[i - 1] as usize] => next.push(*to),
                    _ => {}
                }
            }
        }
        std::mem::swap(&mut open, &mut next);
    }
    hits
}
