//! The color of the menu (`menu_color`) and the size of its letters (`menu_textsize`). The pages are written in the blue of our
//! logo; as a file is read, that blue and its darker and lighter shades become those of the color chosen.

pub const MENU_BLUE: u32 = 0x00_70_f0;

/// Degrees, 0 to 1, 0 to 1.
#[derive(Clone, Copy)]
struct Hls {
    h: f32,
    l: f32,
    s: f32,
}

fn parts(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|by| (rgb >> by & 255) as f32 / 255.0)
}

fn hls(color: u32) -> Hls {
    let [r, g, b] = parts(color);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (hi - lo, (hi + lo) / 2.0);
    if d <= 0.0 {
        return Hls { h: 0.0, l, s: 0.0 };
    }
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        2.0 + (b - r) / d
    } else {
        4.0 + (r - g) / d
    };
    Hls {
        h: (h * 60.0 + 360.0) % 360.0,
        l,
        s: d / (1.0 - (2.0 * l - 1.0).abs()),
    }
}

fn rgb(c: Hls) -> u32 {
    let a = c.s * c.l.min(1.0 - c.l);
    [0.0f32, 8.0, 4.0].into_iter().fold(0, |out, n| {
        let k = (n + c.h / 30.0) % 12.0;
        let part = c.l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        out << 8 | (part.clamp(0.0, 1.0) * 255.0).round() as u32
    })
}

/// Words on this color are dark: white ones do not stand out enough.
pub fn dark_words_on(color: u32) -> bool {
    let [r, g, b] = parts(color).map(|v| {
        if v <= 0.04 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b > 0.3
}

/// A page or a style sheet, in the color. `#fffffe` there is the color of words written on the accent.
pub fn tinted(text: &str, color: u32) -> String {
    if color == MENU_BLUE {
        return text.to_owned();
    }
    let (from, to) = (hls(MENU_BLUE), hls(color));
    let dark = dark_words_on(color);
    let shade = |was: u32| -> Option<u32> {
        match was {
            0xff_ff_fe => return Some(if dark { 0x0a_0c_10 } else { 0xff_ff_ff }),
            // those mean something: a team, an item
            0x4a_a3_ff | 0x4a_9c_ff | 0x4a_8c_ff | 0x6f_c3_ff => return None,
            _ => {}
        }
        let mut c = hls(was);
        if c.h < 205.0 || c.h > 227.0 || c.s < 0.6 {
            return None;
        }
        c.h = (c.h - from.h + to.h + 360.0) % 360.0;
        c.s = (c.s * to.s / from.s).min(1.0);
        if c.l > from.l {
            c.l = 1.0 - (1.0 - c.l) * (1.0 - to.l) / (1.0 - from.l);
        } else if dark && c.l > 0.2 {
            c.l = to.l - (from.l - c.l) * 0.35; // a surface with dark words on it stays light
        } else {
            c.l *= to.l / from.l;
        }
        Some(rgb(c))
    };
    let mut pieces = text.split('#');
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        out.push('#');
        let digits = piece.bytes().take_while(u8::is_ascii_hexdigit).count();
        let new = (digits == 6 || digits == 8)
            .then(|| u32::from_str_radix(&piece[..6], 16).ok())
            .flatten()
            .and_then(shade);
        match new {
            Some(new) => out.push_str(&format!("{new:06x}{}", &piece[6..])),
            None => out.push_str(piece),
        }
    }
    out
}

/// A style sheet with its letters larger or smaller. The small ones change in full and the titles, large already, hardly at all,
/// so that everything keeps its place.
pub fn sized(text: &str, percent: i32) -> String {
    if percent == 100 {
        return text.to_owned();
    }
    let mut pieces = text.split("font-size:");
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        out.push_str("font-size:");
        let number = piece.trim_start();
        let end = number
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(number.len());
        match number[..end].parse::<f32>() {
            Ok(was) if number[end..].starts_with("dp") => {
                let share = ((26.0 - was) / 10.0).clamp(0.0, 1.0);
                let now = was * (1.0 + (percent as f32 / 100.0 - 1.0) * share);
                out.push_str(&format!(" {now:.1}{}", &number[end..]));
            }
            _ => out.push_str(piece),
        }
    }
    out
}

/// A file of the interface as it is read, by its path. The broadcast has the colors of the teams, and what is over the game has
/// sizes of its own.
pub fn dyed_page(path: &str, text: &str, color: u32, percent: i32) -> Option<String> {
    let is = |name: &str| path.ends_with(name);
    if !(is(".rcss") || is(".rml") && !is("broadcast.rml")) {
        return None;
    }
    let text = tinted(text, color);
    let over = ["hud.rml", "hud.rcss", "console.rml", "viewer.rml"];
    Some(if over.into_iter().any(is) {
        text
    } else {
        sized(&text, percent)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dyes_only_the_blue_of_the_menu() {
        let page = "a { color: #0070f0; } b { color: #0070f080 } c { color: #4aa3ff } d { color: #123 } # é #fffffe";
        assert_eq!(tinted(page, MENU_BLUE), page);
        let green = tinted(page, 0x00_c0_40);
        assert!(green.starts_with("a { color: #00c040; } b { color: #00c04080 } c { color: #4aa3ff } d { color: #123 } # é #"));
        assert!(green.ends_with(if dark_words_on(0x00_c0_40) {
            "#0a0c10"
        } else {
            "#ffffff"
        }));
        assert!(tinted("#fffffe", 0xff_ff_00).ends_with("0a0c10"));
    }

    #[test]
    fn small_letters_change_and_titles_stay() {
        let page = "p { font-size: 14dp; } h { font-size:40dp } s { font-size: 1.2em } font-size:";
        let large =
            "p { font-size: 18.2dp; } h { font-size: 40.0dp } s { font-size: 1.2em } font-size:";
        assert_eq!(sized(page, 130), large);
        assert_eq!(
            dyed_page("ui/rml/hud.rml", page, MENU_BLUE, 130).as_deref(),
            Some(page)
        );
        assert_eq!(
            dyed_page("ui/rml/menu.rml", page, MENU_BLUE, 130).as_deref(),
            Some(large)
        );
        assert_eq!(dyed_page("ui/fonts/a.ttf", page, MENU_BLUE, 130), None);
    }
}
