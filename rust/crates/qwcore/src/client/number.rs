fn prefix(s: &str) -> &str {
    let s = s.trim_ascii_start();
    let mut b = s.as_bytes().iter().peekable();
    if matches!(b.peek(), Some(b'+' | b'-')) {
        b.next();
    }
    while b.peek().is_some_and(|c| c.is_ascii_digit()) {
        b.next();
    }
    if matches!(b.peek(), Some(b'.')) {
        b.next();
        while b.peek().is_some_and(|c| c.is_ascii_digit()) {
            b.next();
        }
    }
    let end = s.len() - b.len();
    if matches!(b.peek(), Some(b'e' | b'E')) {
        b.next();
        if matches!(b.peek(), Some(b'+' | b'-')) {
            b.next();
        }
        if !b.peek().is_some_and(|c| c.is_ascii_digit()) {
            return &s[..end];
        }
        while b.peek().is_some_and(|c| c.is_ascii_digit()) {
            b.next();
        }
    }
    &s[..s.len() - b.len()]
}
pub fn number_of(s: &str) -> f64 {
    prefix(s)
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.)
}
pub fn real_of(s: &str) -> f32 {
    prefix(s)
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.)
}
