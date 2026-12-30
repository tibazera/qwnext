//! Which art the player sees: Quake's own, or that of the packs. The settings and the names of the files; `wardrobe` reads them.

use std::collections::BTreeMap;

use crate::fs::Vfs;
use crate::proto::text::readable;

/// The weapons that a skin can dress, and the models of each.
pub const WEAPONS: [(&str, &str, &[&str]); 8] = [
    ("axe", "Axe", &["v_axe"]),
    ("sg", "Shotgun", &["v_shot"]),
    ("ssg", "Super shotgun", &["v_shot2", "g_shot"]),
    ("ng", "Nailgun", &["v_nail", "g_nail", "spike"]),
    ("sng", "Super nailgun", &["v_nail2", "g_nail2", "s_spike"]),
    ("gl", "Grenade launcher", &["v_rock", "g_rock", "grenade"]),
    ("rl", "Rocket launcher", &["v_rock2", "g_rock2", "missile"]),
    ("lg", "Lightning gun", &["v_light", "g_light"]),
];
/// The switches of the art, one for each part.
pub const PARTS: [&str; 4] = [
    "r_newart_world",
    "r_newart_weapons",
    "r_newart_items",
    "r_newart_players",
];
const MOST: usize = 4096;

/// 0 is Quake's art, 1 the remastered one and 2 the new. [`Art::default`] is Quake's in all.
#[derive(Clone, Debug, PartialEq)]
pub struct Art {
    /// `r_newart_world`, `r_newart_weapons`, `r_newart_items`, `r_newart_players`.
    pub parts: [u8; 4],
    /// `weapon_skin WEAPON ID`.
    pub skins: BTreeMap<String, String>,
    /// `model_art MODEL WHICH`: models with a look of their own.
    pub models: BTreeMap<String, u8>,
    /// `r_playermodel`: `progs/players/NAME.mdl` for every player.
    pub body: String,
    /// `r_texturepack_MAP` and `r_texturepack_all`: folders of `textures/packs`.
    pub packs: BTreeMap<String, String>,
    /// `gl_max_size`: the longest side of a picture; a larger one is halved.
    pub longest: u32,
    /// `gl_lumatextures`: parts of the pictures and models shine in the dark.
    pub lumas: bool,
    /// `gl_playermip`: how many times the skins of the players are halved.
    pub player_mip: u8,
    /// `ruleset`: those of ezQuake keep the pack, or the players too, as the game's.
    own_pack: bool,
    own_player: bool,
    /// What the player did with each weapon: see [`read_frags`].
    pub frags: BTreeMap<&'static str, u32>,
}

impl Default for Art {
    fn default() -> Art {
        Art {
            parts: [0; 4],
            skins: BTreeMap::new(),
            models: BTreeMap::new(),
            body: String::new(),
            packs: BTreeMap::new(),
            longest: 2048,
            lumas: true,
            player_mip: 0,
            own_pack: false,
            own_player: false,
            frags: BTreeMap::new(),
        }
    }
}

/// Fit for the name of a skin or of a model: small letters, numbers, `_` and `-`.
pub fn is_id(text: &str) -> bool {
    let plain = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-');
    (1..=24).contains(&text.len()) && text.bytes().all(plain)
}

/// `progs/v_axe.mdl` is `v_axe`.
pub fn stem(model: &[u8]) -> &[u8] {
    let name = model.rsplit(|&c| c == b'/').next().unwrap_or(model);
    let dot = name.iter().rposition(|&c| c == b'.');
    &name[..dot.unwrap_or(name.len())]
}

/// The weapon that a model belongs to.
pub fn weapon_of(model: &[u8]) -> Option<&'static str> {
    let stem = stem(model);
    let found = WEAPONS
        .iter()
        .find(|(.., all)| all.iter().any(|m| m.as_bytes() == stem));
    found.map(|w| w.0)
}

pub fn is_body(model: &[u8]) -> bool {
    matches!(model, b"progs/player.mdl" | b"progs/vwplayer.mdl")
}

/// Where the pictures and models of a look are, the best first: one look stands in for the other.
pub fn folders(art: u8) -> [&'static str; 3] {
    match art {
        2 => ["new/", "", "remaster/"],
        _ => ["remaster/", "", "new/"],
    }
}

/// The longest side of a picture for a graphics card: a map in the new art takes 2.5 GB at 2048 and 1.1 GB at 1024.
pub fn limit(wanted: u32, video_memory: u64) -> u32 {
    const GIGA: u64 = 1 << 30;
    let most = match video_memory {
        m if m < 3 * GIGA => 512,
        m if m < 11 * GIGA / 2 => 1024,
        _ => 8192,
    };
    wanted.clamp(16, 8192).min(most)
}

/// A skin of a weapon, as its `skin.txt` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponSkin {
    pub weapon: &'static str,
    pub id: String,
    pub name: String,
    pub author: String,
    /// How many frags with the weapon open it.
    pub frags: u32,
}

fn read_weapon_skin(weapon: &'static str, id: &str, text: &str) -> WeaponSkin {
    let mut skin = WeaponSkin {
        weapon,
        id: id.to_owned(),
        name: id.to_owned(),
        author: String::new(),
        frags: 0,
    };
    for line in text.lines() {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        let value: String = value.chars().take(40).filter(|c| *c >= ' ').collect();
        match key {
            _ if value.is_empty() => {}
            "name" => skin.name = value,
            "author" => skin.author = value,
            "frags" => skin.frags = value.trim().parse().unwrap_or(0).min(1_000_000),
            _ => {}
        }
    }
    skin
}

/// Those that are here, by weapon, the easiest first.
pub fn weapon_skins(vfs: &Vfs) -> Vec<WeaponSkin> {
    let mut out = Vec::new();
    for (weapon, ..) in WEAPONS {
        let folder = format!("arsenal/{weapon}");
        let ids = vfs.folders(&folder).into_iter();
        let ids = ids.filter_map(|id| String::from_utf8(id).ok().filter(|id| is_id(id)));
        let mut own: Vec<WeaponSkin> = ids
            .filter_map(|id| {
                let file = vfs.read(format!("{folder}/{id}/skin.txt"))?;
                Some(read_weapon_skin(weapon, &id, &readable(&file)))
            })
            .collect();
        own.sort_by(|a, b| (a.frags, &a.id).cmp(&(b.frags, &b.id)));
        out.extend(own);
    }
    out
}

/// The frags of this computer with each weapon (`arsenal.txt` beside the settings, `rl 12` a line).
pub fn read_frags(text: &str) -> BTreeMap<&'static str, u32> {
    let mut words = text.split_whitespace();
    let mut out = BTreeMap::new();
    while let (Some(weapon), Some(count)) = (words.next(), words.next()) {
        let known = WEAPONS.iter().find(|w| w.0 == weapon);
        if let (Some(known), Ok(count)) = (known, count.parse()) {
            out.insert(known.0, count);
        }
    }
    out
}

/// The bodies that the player has for [`Art::body`].
pub fn bodies(vfs: &Vfs) -> Vec<String> {
    let files = vfs.files("progs/players").into_iter();
    let names = files.filter_map(|f| {
        let name = String::from_utf8(f).ok()?;
        let name = name.strip_suffix(".mdl")?;
        is_id(name).then(|| name.to_owned())
    });
    names.collect()
}

/// A folder with pictures named as the textures, for one map or for `all`.
pub fn texture_packs(vfs: &Vfs) -> Vec<(String, String)> {
    let folders = |of: &str| {
        let all = vfs.folders(of).into_iter();
        all.filter_map(|f| String::from_utf8(f).ok())
            .collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    for map in folders("textures/packs") {
        for name in folders(&format!("textures/packs/{map}")) {
            let good = name != "off" && name.len() <= 60 && !name.contains(['"', ';', '$', '%']);
            let files = vfs.files(&format!("textures/packs/{map}/{name}"));
            let picture = |f: &Vec<u8>| {
                let ends = [&b".png"[..], b".tga", b".jpg"];
                ends.iter().any(|e| f.ends_with(e))
            };
            if good && files.iter().any(picture) {
                out.push((map.clone(), name));
            }
        }
    }
    out
}

impl Art {
    /// Changes one setting. False: not one of these.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let number = crate::scan::atoi(value.as_bytes());
        if let Some(map) = name.strip_prefix("r_texturepack_") {
            if value.is_empty() {
                self.packs.remove(map);
            } else if self.packs.len() < MOST {
                self.packs
                    .insert(map.to_owned(), value.to_ascii_lowercase());
            }
            return true;
        }
        if let Some(part) = PARTS.iter().position(|p| *p == name) {
            self.parts[part] = number.clamp(0, 2) as u8;
            return true;
        }
        match name {
            "r_newart" => self.parts = [number.clamp(0, 2) as u8; 4],
            "gl_max_size" => self.longest = number.clamp(16, 8192) as u32,
            "gl_lumatextures" => self.lumas = number != 0,
            "gl_playermip" => self.player_mip = number.clamp(0, 8) as u8,
            "r_playermodel" => {
                self.body.clear();
                if is_id(value) {
                    self.body.push_str(value);
                }
            }
            "ruleset" => {
                self.own_player = value == "qcon";
                self.own_pack = matches!(value, "smackdown" | "smackdrive" | "qcon");
            }
            "weapon_skin" => _ = self.set_skin(value),
            "model_art" => _ = self.set_model(value),
            _ => return false,
        }
        true
    }

    /// `rl moderno`; `qwnext` is ours and `quake` the original. False: no such weapon, or not a name.
    pub fn set_skin(&mut self, line: &str) -> bool {
        let Some((weapon, id)) = line.split_once(' ') else {
            return false;
        };
        if !is_id(id) || !WEAPONS.iter().any(|w| w.0 == weapon) {
            return false;
        }
        if id == "qwnext" {
            self.skins.remove(weapon);
        } else {
            self.skins.insert(weapon.to_owned(), id.to_owned());
        }
        true
    }

    /// `v_axe new`; `off` forgets it.
    pub fn set_model(&mut self, line: &str) -> bool {
        let Some((model, look)) = line.split_once(' ') else {
            return false;
        };
        let look = match look {
            "off" => None,
            "quake" => Some(0),
            "remastered" => Some(1),
            "new" => Some(2),
            _ => return false,
        };
        if !is_id(model) || self.models.len() >= MOST {
            return false;
        }
        match look {
            Some(look) => _ = self.models.insert(model.to_owned(), look),
            None => _ = self.models.remove(model),
        }
        true
    }

    /// The lines of the settings file that say it.
    pub fn lines(&self) -> Vec<String> {
        let models = self.models.iter().map(|(model, look)| {
            let look = ["quake", "remastered", "new"][usize::from(*look).min(2)];
            format!("model_art {model} {look}")
        });
        let skins = self.skins.iter();
        let skins = skins.map(|(weapon, id)| format!("weapon_skin {weapon} {id}"));
        skins.chain(models).collect()
    }

    /// What of it there is to show: without the skins and bodies that are not here or not earned yet.
    pub fn here(&self, vfs: &Vfs) -> Art {
        let mut art = self.clone();
        if !art.skins.is_empty() {
            let all = weapon_skins(vfs);
            art.skins.retain(|weapon, id| {
                let earned = self.frags.get(weapon.as_str()).copied().unwrap_or(0);
                let mut own = all.iter().filter(|s| s.weapon == weapon && s.id == *id);
                id == "quake" || own.any(|s| s.frags <= earned)
            });
        }
        let body = format!("progs/players/{}.mdl", art.body);
        if art.own_player || art.body.is_empty() || vfs.read_pack_first(body).is_none() {
            art.body.clear();
        }
        art
    }

    /// Which look a model has. The eyes of who is invisible always stay as they are: anything easier to see would be a cheat.
    pub fn of(&self, model: &[u8]) -> u8 {
        let name = model.rsplit(|&c| c == b'/').next().unwrap_or(model);
        let is = |starts: &[&str]| starts.iter().any(|s| name.starts_with(s.as_bytes()));
        let pack = is(&["backpack."]);
        if is(&["eyes."]) || pack && self.own_pack || is_body(model) && self.own_player {
            return 0;
        }
        let first = name.split(|&c| c == b'.').next().unwrap_or(name);
        let own = std::str::from_utf8(first).ok();
        if let Some(&own) = own.and_then(|n| self.models.get(n)) {
            return own;
        }
        let skin = weapon_of(model).and_then(|w| self.skins.get(w));
        // the new body waits until it is made again: only `model_art` shows it
        let parked = is(&["player.", "vwplayer.", "h_player.", "gib"]);
        if parked || skin.is_some_and(|s| s == "quake") {
            return 0;
        }
        let weapon = is(&[
            "v_", "g_", "w_", "missile.", "grenade.", "spike.", "s_spike.", "bolt",
        ]);
        self.parts[if weapon { 1 } else { 2 }]
    }

    /// Whether a file of the packs may take the place of a model, or its light goes.
    pub fn changes(&self, model: &[u8]) -> bool {
        let known = model.ends_with(b".mdl") || model.starts_with(b"maps/b_");
        known && (self.of(model) != 0 || !self.lumas || is_body(model) && !self.body.is_empty())
    }

    /// The skin of a weapon that a model wears, unless the model has a look of its own.
    pub fn skin_of(&self, model: &[u8]) -> Option<(&'static str, &str)> {
        let own = std::str::from_utf8(stem(model)).ok()?;
        let weapon = weapon_of(model).filter(|_| !self.models.contains_key(own))?;
        Some((weapon, self.skins.get(weapon)?))
    }

    /// The folder of the pictures that the player chose for a map.
    pub fn pack(&self, vfs: &Vfs, map: &str) -> Option<String> {
        let map = map.to_ascii_lowercase();
        let want = self.packs.get(&map).or_else(|| self.packs.get("all"))?;
        let all = texture_packs(vfs);
        let found = [map.as_str(), "all"].into_iter().find(|place| {
            let mut here = all.iter();
            here.any(|(map, name)| map == place && name == want)
        });
        found.map(|place| format!("textures/packs/{place}/{want}"))
    }

    /// Which number stands for the pictures of the items (`gl_simpleitems_ours`): the player's own come first where the art is
    /// Quake's.
    pub fn signs(&self, model: &[u8], ours: u8) -> u8 {
        if self.of(model) == 0 { 0 } else { ours }
    }

    /// The files of a texture of a map or, with `item`, of a box, without their endings, the best first. `at` is its place in
    /// the map.
    pub fn texture_names(
        &self,
        (map, pack): (&str, Option<&str>),
        (at, name): (usize, &[u8]),
        item: bool,
    ) -> Vec<Vec<u8>> {
        let sky = name.len() >= 3 && name[..3].eq_ignore_ascii_case(b"sky");
        if sky || name.is_empty() && item {
            return Vec::new();
        }
        let mut name = match name {
            [] => format!("unnamed_{at}").into_bytes(),
            _ => name.to_vec(),
        };
        if name[0] == b'*' {
            name[0] = b'#';
        }
        let file = |folder: String| [folder.as_bytes(), &name].concat();
        let mut out = Vec::new();
        if let Some(pack) = pack.filter(|_| !item) {
            out.push(file(format!("{pack}/")));
        }
        let art = self.parts[if item { 2 } else { 0 }];
        if art != 0 {
            for folder in folders(art) {
                out.push(file(if item {
                    format!("{folder}textures/bmodels/")
                } else {
                    format!("{folder}textures/{map}/")
                }));
                out.push(file(format!("{folder}textures/")));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_look_a_model_has() {
        let mut art = Art::default();
        assert_eq!(art.of(b"progs/v_axe.mdl"), 0);
        assert!(art.set("r_newart", "2"));
        assert!(art.set("r_newart_items", "1"));
        assert_eq!(art.of(b"progs/v_axe.mdl"), 2);
        assert_eq!(art.of(b"progs/missile.mdl"), 2);
        assert_eq!(art.of(b"maps/b_bh25.bsp"), 1);
        assert_eq!(art.of(b"progs/backpack.mdl"), 1);
        for own in ["player", "vwplayer", "gib1", "eyes"] {
            assert_eq!(art.of(format!("progs/{own}.mdl").as_bytes()), 0);
        }
        assert!(art.set_model("player new") && art.set_model("eyes new"));
        assert_eq!(art.of(b"progs/player.mdl"), 2);
        assert_eq!(art.of(b"progs/eyes.mdl"), 0);
        assert!(art.set_skin("rl quake"));
        assert_eq!(art.of(b"progs/missile.mdl"), 0);
        assert!(art.set_model("missile remastered"));
        assert_eq!(art.of(b"progs/missile.mdl"), 1);
        art.set("ruleset", "qcon");
        assert_eq!(art.of(b"progs/backpack.mdl"), 0);
        assert_eq!(art.of(b"progs/player.mdl"), 0);
        for bad in ["rl", "bfg gold", "rl ../x", "rl Gold"] {
            assert!(!art.set_skin(bad), "{bad}");
        }
        assert!(!art.set_model("v_axe big") && !art.set_model("../v_axe new"));
        let all = [
            "weapon_skin rl quake",
            "model_art eyes new",
            "model_art missile remastered",
            "model_art player new",
        ];
        assert_eq!(art.lines(), all);
        assert!(art.set_model("eyes off") && art.set_skin("rl qwnext"));
        assert_eq!(art.lines(), all[2..]);
    }

    #[test]
    fn names_of_the_pictures() {
        let mut art = Art::default();
        let at = ("dm3", None);
        assert!(art.texture_names(at, (3, b"wall"), false).is_empty());
        art.set("r_newart_world", "2");
        let names = art.texture_names(("dm3", Some("p")), (3, b"*lava1"), false);
        let names: Vec<_> = names.iter().map(|n| readable(n)).collect();
        let all = [
            "p/#lava1",
            "new/textures/dm3/#lava1",
            "new/textures/#lava1",
            "textures/dm3/#lava1",
            "textures/#lava1",
            "remaster/textures/dm3/#lava1",
            "remaster/textures/#lava1",
        ];
        assert_eq!(names, all);
        assert!(art.texture_names(at, (3, b"Sky1"), false).is_empty());
        assert!(art.texture_names(at, (3, b"wall"), true).is_empty());
        assert_eq!(
            art.texture_names(at, (3, b""), false)[2],
            b"textures/dm3/unnamed_3"
        );
        assert_eq!(limit(2048, 2 << 30), 512);
        assert_eq!(limit(2048, 4 << 30), 1024);
        assert_eq!(limit(2048, 16 << 30), 2048);
    }

    #[test]
    fn a_skin_says_its_name() {
        let skin = read_weapon_skin("rl", "gold", "name Modern Gold\nfrags 25\nauthor\nx y");
        assert_eq!((skin.name.as_str(), skin.frags), ("Modern Gold", 25));
        assert_eq!(read_frags("rl 12 bfg 3 lg x sg 1").len(), 2);
    }
}
