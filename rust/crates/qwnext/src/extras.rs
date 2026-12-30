//! Commands that look at files outside the game: the art that there is, and the settings of another client.

use std::path::Path;

use qwcore::client::art::{Art, WEAPONS, texture_packs, weapon_skins};
use qwcore::client::config::Config;
use qwcore::client::import::{self, translate};
use qwcore::client::script::from_bytes;
use qwcore::client::shell::COMMANDS;
use qwcore::fs::Vfs;

/// Names of what was left out that are said.
const NAMED: usize = 12;

/// What a command says, and the lines that it runs.
#[derive(Default)]
pub struct Answer {
    pub says: Vec<String>,
    pub runs: Vec<String>,
}

/// `weapon_skin`: the skins that there are, and the one in use.
fn skins(vfs: &Vfs, art: &Art) -> Vec<String> {
    let all = weapon_skins(vfs);
    let mut out = Vec::new();
    for (weapon, ..) in WEAPONS {
        let now = art.skins.get(weapon).map_or("qwnext", String::as_str);
        let mut ids = vec!["qwnext".to_owned(), "quake".to_owned()];
        let own = all.iter().filter(|s| s.weapon == weapon);
        ids.extend(own.map(|s| {
            let earned = art.frags.get(weapon).copied().unwrap_or(0);
            match s.frags {
                need if need > earned => format!("{} ({need} frags)", s.id),
                _ => s.id.clone(),
            }
        }));
        out.push(format!("  {weapon} {now}  ({})", ids.join(" ")));
    }
    out
}

/// `texturepack NAME|off|default [MAP|all]`. `map`: the one of the game.
fn textures(vfs: &Vfs, words: &[String], map: &str) -> Answer {
    let word = |i: usize| words.get(i).map_or("", String::as_str).to_ascii_lowercase();
    let map = match word(2) {
        m if m.is_empty() => map.to_ascii_lowercase(),
        m => m,
    };
    let packs = texture_packs(vfs);
    let name = word(1);
    let mut out = Answer::default();
    if name.is_empty() || map.is_empty() {
        out.says = vec![
            "usage: texturepack NAME|off|default [MAP|all]".to_owned(),
            "A pack is a folder of pictures named as the textures: qwnext/textures/packs/MAP/NAME, or packs/all/NAME for every map.".to_owned(),
        ];
        let all = packs.iter().map(|(map, name)| format!("  {map}: {name}"));
        out.says.extend(all);
        return out;
    }
    let there = |(of, n): &(String, String)| (*of == map || of == "all") && *n == name;
    let plain = |c: char| c.is_ascii_alphanumeric() || "_.+-".contains(c);
    if !map.chars().all(plain) {
        out.says.push("texturepack: invalid map".to_owned());
    } else if name == "default" {
        out.runs.push(format!("set r_texturepack_{map} \"\""));
    } else if name == "off" || packs.iter().any(there) {
        out.runs.push(format!("set r_texturepack_{map} \"{name}\""));
    } else {
        let line = format!("texturepack: there is no textures/packs/{map}/{name}");
        out.says.push(line);
    }
    out
}

pub fn art(vfs: &Vfs, art: &Art, words: &[String], map: &str) -> Answer {
    if words.first().is_some_and(|w| w == "texturepack") {
        return textures(vfs, words, map);
    }
    Answer {
        says: skins(vfs, art),
        runs: Vec::new(),
    }
}

/// `importcfg FILE [apply]`: without `apply` it only tells what it would do.
pub fn import(file: &Path, apply: bool, config: &Config) -> Result<Answer, String> {
    let shown = file.display();
    let Some(text) = import::read(file) else {
        return Err(format!("{shown} is not there, or is too large"));
    };
    let found = translate(&from_bytes(&text), &COMMANDS);
    if found.commands.is_empty() {
        return Err(format!("{shown}: no settings in it"));
    }
    let mut out = Answer::default();
    let says = &mut out.says;
    if !apply {
        // somebody may look at the screen
        let safe = |l: &String| match l.find("password") {
            Some(at) => format!("  {}password ***", &l[..at]),
            None => format!("  {l}"),
        };
        says.extend(found.commands.iter().map(safe));
    }
    says.extend(found.notes.iter().map(|n| format!("  {n}")));
    let done = if apply { "applied" } else { "to apply" };
    let count = found.commands.len();
    says.push(format!(
        "{shown}: {count} lines {done}, {} aliases, {} binds to commands that only the server may know, {} exec not read",
        found.aliases, found.binds, found.execs
    ));
    if !found.ignored.is_empty() {
        let mut names = found.ignored[..found.ignored.len().min(NAMED)].join(", ");
        if found.ignored.len() > NAMED {
            names.push_str("...");
        }
        let count = found.ignored.len();
        says.push(format!("{count} variables left out: {names}"));
    }
    if apply {
        out.runs = found.commands;
    } else {
        let changed = import::changes(&found, config);
        out.says.push(format!(
            "{changed} lines differ from your settings; nothing has changed yet: importcfg \"{shown}\" apply does it"
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_not_shown() {
        let folder = std::env::temp_dir().join(format!("qwnext-import-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config.cfg");
        std::fs::write(
            &file,
            "sensitivity 4\npassword hidden\nsetinfo password hidden\n",
        )
        .unwrap();
        let look = import(&file, false, &Config::default()).unwrap();
        assert!(look.runs.is_empty());
        assert!(!look.says.join("\n").contains("hidden"));
        let done = import(&file, true, &Config::default()).unwrap();
        assert_eq!(done.runs[0], "sensitivity \"4\"");
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(import(&file, true, &Config::default()).is_err());
    }
}
