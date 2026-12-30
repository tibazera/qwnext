//! The rows of the settings page: only what this program does.

use qwcore::client::config::{Config, DEFAULT_BINDS};
use qwcore::client::script::{split, statements};

pub enum Kind {
    /// A variable and what it can be: the label and the value of each.
    Pick(&'static str, &'static [(&'static str, &'static str)]),
    /// A variable from the first number to the second, in steps.
    Slide(&'static str, f32, f32, f32),
    /// A colour of the variable, or nothing.
    Dye(&'static str),
    /// Of the shirt (0) or the trousers (1).
    Clothes(usize),
    Text(&'static str),
    /// The keys of a command.
    Key(&'static str),
    /// Pictures of `crosshairs/`.
    Cross,
}

pub struct Row {
    pub tab: usize,
    pub block: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

/// The tabs, each with the group that it is in.
pub const TABS: [(&str, &str); 11] = [
    ("You", "Player"),
    ("You", "Mouse and keys"),
    ("You", "Crosshair"),
    ("You", "Team and enemies"),
    ("Picture", "Video"),
    ("Picture", "World"),
    ("Picture", "Effects"),
    ("Screen", "HUD"),
    ("Screen", "Chat and console"),
    ("System", "Sound"),
    ("System", "Settings files"),
];
pub const FILES: usize = 10;

const ON: &[(&str, &str)] = &[("On", "1"), ("Off", "0")];
const LOOKS: &[(&str, &str)] = &[("Quake", "0"), ("Remastered", "1"), ("New", "2")];
const HIDDEN: &[(&str, &str)] = &[("Hidden", "1"), ("Shown", "0")];
const TRAILS: &[(&str, &str)] = &[
    ("Off", "0"),
    ("Its own", "1"),
    ("The other's", "2"),
    ("Thin", "3"),
    ("Smoky", "12"),
    ("Blood", "5"),
    ("Tracer, green", "6"),
    ("Tracer, orange", "7"),
];

const fn row(tab: usize, block: &'static str, label: &'static str, kind: Kind) -> Row {
    Row {
        tab,
        block,
        label,
        kind,
    }
}

use Kind::{Clothes, Cross, Dye, Key, Pick, Slide, Text};

#[rustfmt::skip]
pub const ROWS: &[Row] = &[
    row(0, "", "Name", Text("name")),
    row(0, "", "Team", Text("team")),
    row(0, "", "Skin", Text("skin")),
    row(0, "", "Shirt color", Clothes(0)),
    row(0, "", "Pants color", Clothes(1)),
    row(0, "", "Rate", Pick("rate", &[("10000", "10000"), ("25000", "25000"), ("50000", "50000"), ("100000", "100000")])),

    row(1, "Mouse", "Sensitivity", Slide("sensitivity", 0.1, 30.0, 0.1)),
    row(1, "Mouse", "Invert mouse", Pick("invertmouse", ON)),
    row(1, "Moving", "Always run", Pick("cl_run", ON)),
    row(1, "Moving", "Move forward", Key("+forward")),
    row(1, "Moving", "Move back", Key("+back")),
    row(1, "Moving", "Strafe left", Key("+moveleft")),
    row(1, "Moving", "Strafe right", Key("+moveright")),
    row(1, "Moving", "Jump", Key("+jump")),
    row(1, "Moving", "Walk (hold)", Key("+speed")),
    row(1, "Moving", "Jump / swim up", Key("+moveup")),
    row(1, "Moving", "Swim down", Key("+movedown")),
    row(1, "Weapons", "Attack", Key("+attack")),
    row(1, "Weapons", "Axe", Key("impulse 1")),
    row(1, "Weapons", "Shotgun", Key("impulse 2")),
    row(1, "Weapons", "Super shotgun", Key("impulse 3")),
    row(1, "Weapons", "Nailgun", Key("impulse 4")),
    row(1, "Weapons", "Super nailgun", Key("impulse 5")),
    row(1, "Weapons", "Grenade launcher", Key("impulse 6")),
    row(1, "Weapons", "Rocket launcher", Key("impulse 7")),
    row(1, "Weapons", "Lightning gun", Key("impulse 8")),
    row(1, "Weapons", "Next weapon", Key("impulse 10")),
    row(1, "Weapons", "Previous weapon", Key("impulse 12")),
    row(1, "Weapons", "Zoom (hold)", Key("+zoom")),
    row(1, "Talking, and the match", "Chat", Key("messagemode")),
    row(1, "Talking, and the match", "Team chat", Key("messagemode2")),
    row(1, "Talking, and the match", "Scoreboard (hold)", Key("+showscores")),
    row(1, "Talking, and the match", "Ready", Key("ready")),
    row(1, "Talking, and the match", "Break", Key("break")),
    row(1, "Talking, and the match", "Respawn (kill)", Key("kill")),
    row(1, "Talking, and the match", "Reconnect", Key("reconnect")),
    row(1, "Talking, and the match", "Screenshot", Key("screenshot")),
    row(1, "Talking, and the match", "Console", Key("toggleconsole")),
    row(1, "Messages to the team", "Team: report status", Key("tp_msgreport")),
    row(1, "Messages to the team", "Team: item taken", Key("tp_msgtook")),
    row(1, "Messages to the team", "Team: lost the place", Key("tp_msglost")),
    row(1, "Messages to the team", "Team: point at", Key("tp_msgpoint")),
    row(1, "Messages to the team", "Team: safe", Key("tp_msgsafe")),
    row(1, "Messages to the team", "Team: help", Key("tp_msghelp")),
    row(1, "Messages to the team", "Team: coming", Key("tp_msgcoming")),
    row(1, "Messages to the team", "Team: I need", Key("tp_msgneed")),
    row(1, "Messages to the team", "Team: enemy powerup", Key("tp_msgenemypwr")),
    row(1, "Messages to the team", "Team: get quad", Key("tp_msggetquad")),
    row(1, "Messages to the team", "Team: get pentagram", Key("tp_msggetpent")),
    row(1, "Messages to the team", "Team: quad is dead", Key("tp_msgquaddead")),
    row(1, "Messages to the team", "Team: you take it", Key("tp_msgutake")),
    row(1, "Other keys", "Turn left", Key("+left")),
    row(1, "Other keys", "Turn right", Key("+right")),
    row(1, "Other keys", "Look up", Key("+lookup")),
    row(1, "Other keys", "Look down", Key("+lookdown")),
    row(1, "Other keys", "Look straight ahead", Key("centerview")),
    row(1, "Fine points", "Jump swims up in water", Pick("cl_smartjump", ON)),
    row(1, "Fine points", "Attack when dead", Pick("cl_smartspawn", &[("Comes back without shooting", "1"), ("As in Quake", "0")])),
    row(1, "Fine points", "Left and right held together", Pick("cl_socd", &[("Stand still", "0"), ("The last one", "1"), ("Left", "2"), ("Right", "3")])),

    row(2, "", "Crosshair picture", Cross),
    row(2, "", "Crosshair", Pick("crosshair", &[("Off", "0"), ("Cross", "1"), ("Dot", "2"), ("Circle", "3")])),
    row(2, "", "Crosshair size", Slide("crosshairsize", 0.2, 5.0, 0.1)),
    row(2, "", "Crosshair color", Dye("crosshaircolor")),
    row(2, "", "Crosshair opacity", Slide("crosshairalpha", 0.0, 1.0, 0.05)),

    row(3, "Colors", "Color of my team", Dye("r_teamskincolor")),
    row(3, "Colors", "Color of the enemies", Dye("r_enemyskincolor")),
    row(3, "Colors", "Bright skins", Slide("r_fullbrightskins", 0.0, 1.0, 0.05)),
    row(3, "Skins", "Skins of the players", Pick("noskins", &[("Shown", "0"), ("Only the usual one", "1")])),

    row(4, "Screen", "Full screen", Pick("fullscreen", ON)),
    row(4, "Screen", "V-sync", Pick("vsync", ON)),
    row(4, "Picture", "Field of view", Slide("fov", 60.0, 150.0, 1.0)),
    row(4, "Picture", "Gamma (lower is brighter)", Slide("gamma", 0.3, 1.5, 0.05)),
    row(4, "Picture", "Contrast", Slide("v_contrast", 1.0, 3.0, 0.1)),
    row(4, "FPS", "FPS cap", Pick("cl_maxfps", &[("Uncapped", "0"), ("77", "77"), ("144", "144"), ("240", "240"), ("360", "360"), ("500", "500"), ("1000", "1000")])),
    row(4, "FPS", "3D resolution", Slide("renderscale", 25.0, 200.0, 5.0)),
    row(4, "Sharpness", "Smooth edges (MSAA)", Pick("r_msaa", &[("Off", "0"), ("2x", "2"), ("4x", "4"), ("8x", "8")])),
    row(4, "Sharpness", "Sharp textures far away", Pick("r_anisotropy", &[("Off", "1"), ("4x", "4"), ("8x", "8"), ("16x", "16")])),

    row(5, "Art", "Map textures", Pick("r_newart_world", LOOKS)),
    row(5, "Art", "Weapons", Pick("r_newart_weapons", LOOKS)),
    row(5, "Art", "Items", Pick("r_newart_items", LOOKS)),
    row(5, "Art", "Texture size", Pick("gl_max_size", &[("256", "256"), ("512", "512"), ("1024", "1024"), ("Full", "2048")])),
    row(5, "Art", "Glowing parts", Pick("gl_lumatextures", ON)),
    row(5, "Art", "Skin detail", Pick("gl_playermip", &[("Full", "0"), ("Less", "2"), ("Little", "3"), ("Plain blocks", "5")])),
    row(5, "Walls and floor", "Without textures", Pick("r_drawflat", &[("Off", "0"), ("Walls and floor", "1"), ("Walls", "2"), ("Floor", "3")])),
    row(5, "Walls and floor", "Color of the walls", Dye("r_wallcolor")),
    row(5, "Walls and floor", "Color of the floor", Dye("r_floorcolor")),
    row(5, "Walls and floor", "Texture detail", Pick("gl_miptexlevel", &[("Full", "0"), ("Half", "1"), ("Low", "2"), ("Lowest", "3")])),
    row(5, "Walls and floor", "Colored light of the map", Pick("gl_loadlitfiles", ON)),
    row(5, "Walls and floor", "Fullbright world", Pick("r_fullbright", ON)),
    row(5, "Sky and liquids", "Simple sky", Pick("r_fastsky", ON)),
    row(5, "Sky and liquids", "Color of the sky", Dye("r_skycolor")),
    row(5, "Sky and liquids", "Simple liquids", Pick("r_fastturb", ON)),
    row(5, "Sky and liquids", "Water opacity", Slide("r_wateralpha", 0.1, 1.0, 0.05)),
    row(5, "Models", "Simple items (pictures)", Pick("gl_simpleitems", ON)),
    row(5, "Models", "Torch flames", Pick("r_drawflame", ON)),
    row(5, "Models", "Weapons in the hands of others", Pick("r_drawvweps", ON)),

    row(6, "Weapon in hand", "Weapon in hand", Slide("r_drawviewmodel", 0.0, 1.0, 0.05)),
    row(6, "Weapon in hand", "Weapon length", Slide("r_viewmodelsize", 0.1, 1.0, 0.05)),
    row(6, "Lights", "Dynamic lights", Slide("r_dynamic_scale", 0.0, 1.0, 0.05)),
    row(6, "Lights", "Colored lights", Pick("r_colorlights", ON)),
    row(6, "Lights", "Rocket light", Slide("r_rocketlight", 0.0, 1.0, 0.05)),
    row(6, "Lights", "Explosion light", Slide("r_explosionlight", 0.0, 1.0, 0.05)),
    row(6, "Lights", "Muzzle flashes", Slide("cl_muzzleflash_scale", 0.0, 1.0, 0.05)),
    row(6, "Lights", "Outline of quad and pentagram", Pick("gl_powerupshells", ON)),
    row(6, "Rockets and grenades", "Particles", Pick("r_particles", &[("Off", "0"), ("Classic", "1")])),
    row(6, "Rockets and grenades", "Rocket trail", Pick("r_rockettrail", TRAILS)),
    row(6, "Rockets and grenades", "Grenade trail", Pick("r_grenadetrail", TRAILS)),
    row(6, "Rockets and grenades", "Explosions", Pick("r_explosiontype", &[("Full", "0"), ("Fireball only", "1"), ("Sparks only", "9"), ("Small", "3")])),
    row(6, "Rockets and grenades", "Color of rockets", Dye("gl_custom_rocket_color")),
    row(6, "Rockets and grenades", "Color of the lightning", Dye("gl_custom_lg_color")),
    row(6, "What is left out", "Dead bodies", Pick("cl_deadbodyfilter", HIDDEN)),
    row(6, "What is left out", "Gibs", Pick("cl_gibfilter", HIDDEN)),
    row(6, "What is left out", "Backpacks", Pick("cl_backpackfilter", HIDDEN)),
    row(6, "What is left out", "Nails in flight", Pick("cl_hidenails", HIDDEN)),
    row(6, "Tints of the screen", "Screen tints (hits, powerups, liquids)", Pick("gl_polyblend", ON)),
    row(6, "Tints of the screen", "Flash when you take damage", Slide("v_damagecshift", 0.0, 1.0, 0.05)),
    row(6, "Tints of the screen", "Flash when you take an item", Slide("cl_bonusflash", 0.0, 1.0, 0.05)),

    row(7, "", "HUD", Pick("hud", &[("Visible", "1"), ("Hidden", "0")])),
    row(7, "", "Teammates (health, armor, weapon, place)", Pick("hud_team", &[("Off", "0"), ("On the left", "1"), ("On the right", "2")])),
    row(7, "", "Score and time at the top", Pick("hud_match", ON)),
    row(7, "", "Names over the players", Pick("scr_autoid", ON)),
    row(7, "", "Show FPS", Pick("show_fps", ON)),
    row(7, "", "Show ping", Pick("show_ping", ON)),
    row(7, "", "Show speed", Pick("show_speed", ON)),
    row(7, "", "Death messages stay (seconds)", Slide("r_tracker_time", 1.0, 15.0, 1.0)),
    row(7, "", "Death messages size", Slide("r_tracker_scale", 0.5, 3.0, 0.1)),

    row(8, "", "Messages stay (seconds)", Slide("con_notifytime", 1.0, 15.0, 1.0)),
    row(8, "", "Lines of messages", Slide("_con_notifylines", 1.0, 16.0, 1.0)),
    row(8, "", "Messages: no weapon", Pick("ignore_no_weapon", HIDDEN)),
    row(8, "", "Messages: not enough ammo", Pick("ignore_not_enough_ammo", HIDDEN)),
    row(8, "", "Console size", Slide("scr_consize", 0.2, 1.0, 0.05)),
    row(8, "", "Console opacity", Slide("scr_conalpha", 0.3, 1.0, 0.05)),
    row(8, "", "Language", Pick("language", &[("Português", "pt-BR"), ("English", "en")])),

    row(8, "", "Looks for new versions", Pick("cl_update", ON)),

    row(9, "", "Volume", Slide("volume", 0.0, 1.0, 0.05)),
    row(9, "", "Ambient sounds", Pick("cl_staticsounds", ON)),
    row(9, "", "Wind and water around you", Slide("s_ambientlevel", 0.0, 1.0, 0.05)),
    row(9, "", "Sound when unfocused", Pick("sys_inactivesound", ON)),
];

/// Whether a line of a bind ends up in this command: by itself, or through the player's own aliases.
fn leads(c: &Config, line: &str, command: &str, deep: u8) -> bool {
    line == command
        || statements(line).iter().any(|statement| {
            let words = split(statement);
            let Some(first) = words.first() else {
                return false;
            };
            let second = words.get(1).map_or("", String::as_str);
            let start = format!("{first} {second}");
            let weapon = command.strip_prefix("impulse ");
            let picks = matches!(first.as_str(), "weapon" | "+fire" | "+fire_ar");
            start.trim_end() == command
                || picks && weapon == Some(second)
                || deep > 0
                    && c.aliases
                        .get(&first.to_ascii_lowercase())
                        .is_some_and(|line| leads(c, line, command, deep - 1))
        })
}

/// The keys of a command, for being shown.
pub fn keys_for(c: &Config, command: &str) -> String {
    let own = c.binds.iter();
    let mut keys: Vec<&str> = own
        .filter(|(_, line)| leads(c, line, command, 3))
        .map(|(key, _)| key.as_str())
        .collect();
    if keys.is_empty() {
        let usual = DEFAULT_BINDS.iter();
        let usual = usual.filter(|(key, line)| *line == command && !c.binds.contains_key(*key));
        keys = usual.map(|(key, _)| *key).collect();
    }
    keys.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_of_a_setting_that_exists() {
        let c = Config::default();
        for row in ROWS {
            assert!(row.tab < TABS.len());
            let name = match row.kind {
                Pick(name, _) | Slide(name, ..) | Dye(name) | Text(name) => name,
                _ => continue,
            };
            assert!(c.get(name).is_some(), "{name}");
        }
    }

    #[test]
    fn keys_through_aliases() {
        let c = Config::parse(
            b"bind mouse1 +atk\nbind q rl\nalias +atk \"+attack\"\nalias rl \"weapon 7 3\"\n",
        );
        assert_eq!(keys_for(&c, "+attack"), "mouse1");
        assert_eq!(keys_for(&c, "impulse 7"), "q");
        assert_eq!(keys_for(&c, "+jump"), "space");
    }
}
