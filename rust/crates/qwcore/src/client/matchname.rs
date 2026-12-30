//! The kind of the match that is played, and the name its files get (`match_format_*`), as in ezQuake's match tools.

use super::config::Config;
use super::scene::is_spectator;
use super::script::{from_bytes, leading};
use crate::proto::info;
use crate::proto::svc::Parser;
use crate::proto::text::readable;

/// Only readable letters, and "_" for those that a file name cannot have.
fn clean(text: &str, folders: bool) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let bad = c < ' ' || "?*:<>\"|".contains(c) || !folders && " /\\".contains(c);
        let c = if bad { '_' } else { c };
        if c != '_' || !out.ends_with('_') {
            out.push(c);
        }
    }
    out
}

/// Windows keeps these for itself, whatever comes after a dot.
fn is_device(stem: &str) -> bool {
    let stem = stem.trim_end().to_ascii_lowercase();
    let numbered = ["com", "lpt"].iter().any(|n| {
        let rest = stem.strip_prefix(n);
        rest.is_some_and(|r| r.len() == 1 && r.starts_with(|c: char| c.is_ascii_digit()))
    });
    numbered || ["con", "prn", "aux", "nul"].contains(&stem.as_str())
}

/// A path made safe to be put after a folder: no drive, no "..", no names that Windows keeps. Empty when nothing is left.
pub fn safe_relative(path: &str) -> String {
    let part = |part: &str| {
        let part = clean(part, true);
        let part = part.trim_end_matches([' ', '.']).trim_start_matches(' ');
        let stem = part.split('.').next().unwrap_or_default();
        if is_device(stem) {
            format!("_{part}") // con, nul, com1...
        } else {
            part.to_owned()
        }
    };
    let parts = path.split(['/', '\\']).map(part);
    let parts: Vec<_> = parts.filter(|p| !p.is_empty()).collect();
    parts.join("/")
}

/// `duel`, `4on4`, `ffa`...; and the name, which may hold folders. `when`: year, month, day, hour, minute, second.
pub fn match_name(p: &Parser, map: &str, when: [i64; 6], c: &Config) -> (&'static str, String) {
    let field = |slot: usize, key: &[u8]| {
        let player = p.players.get(slot);
        player.map_or(String::new(), |p| readable(info::get(&p.userinfo, key)))
    };
    let mut all: Vec<(String, String)> = Vec::new();
    let mut teams: Vec<String> = Vec::new();
    for i in 0..p.players.len() {
        let who = (field(i, b"name"), field(i, b"team"));
        if who.0.is_empty() || is_spectator(p, i) {
            continue;
        }
        if !teams.contains(&who.1) {
            teams.push(who.1.clone());
        }
        all.push(who);
    }
    let number = |key: &[u8]| {
        let value = p.serverinfo.get(key);
        value.map_or(0, |v| leading(&from_bytes(v)) as i32)
    };
    let members = |team: &str| all.iter().filter(|w| w.1 == team).count();
    let me = field(p.playernum, b"name");
    let nth = |list: &[String], i: usize| list.get(i).cloned().unwrap_or_default();
    let (player1, player2, team1, team2);
    if p.spectator {
        let names: Vec<_> = all.iter().take(2).map(|w| w.0.clone()).collect();
        (player1, player2) = (nth(&names, 0), nth(&names, 1));
        (team1, team2) = (nth(&teams, 0), nth(&teams, 1));
    } else {
        let mine = field(p.playernum, b"team");
        let other = all.iter().find(|w| w.0 != me).map(|w| w.0.clone());
        let side = teams.iter().find(|t| **t != mine).cloned();
        (player1, player2) = (me.clone(), other.unwrap_or_default());
        (team1, team2) = (mine, side.unwrap_or_default());
    }
    let teamplay = number(b"teamplay");
    let largest = teams.iter().filter(|t| !t.is_empty());
    let largest = largest.map(|t| members(t)).max().unwrap_or(0);
    let kind = match all.len() {
        0 => "empty",
        1 => "solo",
        _ if p.gamedir.windows(5).any(|w| w == b"arena") => "arena",
        _ if number(b"deathmatch") == 0 => "coop",
        2 if teamplay == 0 || teams.len() == 2 => "duel",
        2 => "unknown",
        _ if teamplay == 0 || largest <= 1 => "ffa",
        _ => match (teams.len(), largest) {
            (2, 2) => "2on2",
            (2, 3) => "3on3",
            (2, 4) => "4on4",
            (2, _) => "tdm",
            (3.., _) => "multiteam",
            _ => "unknown",
        },
    };
    let format = match kind {
        "empty" => "%n - [%M]",
        "unknown" => "%n - [%C players] - [%M]",
        _ => c.text(&format!("match_format_{kind}")),
    };
    let roster = |team: &str| {
        let names = all.iter().filter(|w| w.1 == team);
        let names: Vec<_> = names.map(|w| clean(&w.0, false)).collect();
        names.join(c.text("match_name_and"))
    };
    let mut out = String::new();
    let mut letters = format.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            out.push(letter);
            continue;
        }
        let Some(code) = letters.next() else {
            out.push('%');
            break;
        };
        out += &match code {
            '%' => "%".to_owned(),
            'n' => {
                let nick = c.text("match_name_nick");
                let nick = if nick.is_empty() {
                    clean(&me, false)
                } else {
                    nick.to_owned()
                };
                let spec = if p.spectator {
                    c.text("match_name_spec")
                } else {
                    ""
                };
                nick + spec
            }
            'p' => clean(&player1, false),
            't' => clean(&team1, false),
            'e' => clean(if all.len() == 2 { &player2 } else { &team2 }, false),
            'k' => roster(&team1),
            'l' => roster(&team2),
            'O' if teamplay == 0 => "1".to_owned(),
            'O' => members(&team1).to_string(),
            'E' if teamplay == 0 => all.len().saturating_sub(1).to_string(),
            'E' => members(&team2).to_string(),
            'C' => all.len().to_string(),
            'a' => {
                let counts: Vec<_> = teams.iter().map(|t| members(t).to_string()).collect();
                counts.join(c.text("match_name_on"))
            }
            'b' => {
                let names: Vec<_> = teams.iter().map(|t| clean(t, false)).collect();
                names.join(c.text("match_name_versus"))
            }
            'v' => c.text("match_name_versus").to_owned(),
            'T' => number(b"timelimit").to_string(),
            'F' => number(b"fraglimit").to_string(),
            'N' => teamplay.to_string(),
            'D' => number(b"deathmatch").to_string(),
            'M' => map.to_owned(),
            'G' => readable(&p.gamedir),
            'Y' => format!("{:04}", when[0]),
            'y' => format!("{:02}", when[0].rem_euclid(100)),
            'm' => format!("{:02}", when[1]),
            'd' => format!("{:02}", when[2]),
            'H' => format!("{:02}", when[3]),
            'Q' => format!("{:02}", when[4]),
            'S' => format!("{:02}", when[5]),
            other => format!("%{other}"),
        };
    }
    let name = safe_relative(&out);
    let kind = if kind == "multiteam" { "tdm" } else { kind };
    (
        kind,
        if name.is_empty() {
            "match".to_owned()
        } else {
            name
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(players: &[(&str, &str)], teamplay: &str) -> Parser {
        let mut p = Parser::default();
        for (i, (name, team)) in players.iter().enumerate() {
            p.players[i].userinfo = format!("\\name\\{name}\\team\\{team}").into_bytes();
        }
        p.serverinfo.insert(b"deathmatch".to_vec(), b"3".to_vec());
        p.serverinfo
            .insert(b"teamplay".to_vec(), teamplay.as_bytes().to_vec());
        p
    }

    #[test]
    fn names_of_matches() {
        let c = Config::default();
        let when = [2026, 12, 31, 23, 5, 9];
        let name = |p: &Parser| match_name(p, "dm6", when, &c);
        let duel = game(&[("a b", "x"), ("c:d", "x")], "0");
        assert_eq!(
            name(&duel),
            ("duel", "duel/a_b - a_b_vs_c_d - [dmm3] - [dm6]".into())
        );
        let two = game(&[("a", "r"), ("b", "s"), ("c", "r"), ("d", "s")], "2");
        assert_eq!(
            name(&two),
            ("2on2", "2on2/a - [a_&_c_vs_b_&_d] - [dm6]".into())
        );
        assert_eq!(name(&game(&[], "0")).0, "empty");
    }

    #[test]
    fn paths_stay_inside() {
        assert_eq!(safe_relative("../../a/./b "), "a/b");
        assert_eq!(safe_relative("c:\\x\\con"), "c_/x/_con");
        assert_eq!(safe_relative("/"), "");
    }
}
