//! Weapon skins, progression and rulesets.
use super::number::integer_prefix;
use crate::{
    fs::Vfs,
    world::mdl::{MdlModel, MdlVertex},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

pub struct WeaponSet {
    pub id: &'static str,
    pub name: &'static str,
    pub models: &'static [&'static str],
}
pub const WEAPONS: [WeaponSet; 8] = [
    WeaponSet {
        id: "axe",
        name: "Axe",
        models: &["v_axe"],
    },
    WeaponSet {
        id: "sg",
        name: "Shotgun",
        models: &["v_shot"],
    },
    WeaponSet {
        id: "ssg",
        name: "Super shotgun",
        models: &["v_shot2", "g_shot"],
    },
    WeaponSet {
        id: "ng",
        name: "Nailgun",
        models: &["v_nail", "g_nail", "spike"],
    },
    WeaponSet {
        id: "sng",
        name: "Super nailgun",
        models: &["v_nail2", "g_nail2", "s_spike"],
    },
    WeaponSet {
        id: "gl",
        name: "Grenade launcher",
        models: &["v_rock", "g_rock", "grenade"],
    },
    WeaponSet {
        id: "rl",
        name: "Rocket launcher",
        models: &["v_rock2", "g_rock2", "missile"],
    },
    WeaponSet {
        id: "lg",
        name: "Lightning gun",
        models: &["v_light", "g_light"],
    },
];
pub fn weapon_of(model: &str) -> &'static str {
    let name = model.rsplit('/').next().unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |p| p.0);
    WEAPONS
        .iter()
        .find(|w| w.models.contains(&stem))
        .map_or("", |w| w.id)
}
pub fn skin_id(s: &str) -> bool {
    (1..=24).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}
pub fn level_frags(level: i32) -> i32 {
    25i32
        .wrapping_mul(level)
        .wrapping_mul(level.wrapping_sub(1))
}
pub fn player_level(frags: i32) -> i32 {
    (1..100).find(|l| frags < level_frags(l + 1)).unwrap_or(100)
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WeaponSkin {
    pub weapon: String,
    pub id: String,
    pub name: String,
    pub author: String,
    pub frags: i32,
}
pub fn parse_skin(weapon: &str, id: &str, text: &str) -> WeaponSkin {
    let mut skin = WeaponSkin {
        weapon: weapon.into(),
        id: id.into(),
        name: id.into(),
        ..Default::default()
    };
    for line in text.split('\n') {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        let mut value = value[..value.floor_char_boundary(40)].to_owned();
        value.retain(|c| c >= ' ');
        if value.is_empty() {
            continue;
        }
        let num = integer_prefix(value.trim_ascii_start());
        let n = num.parse::<i32>().unwrap_or_else(|e| {
            if *e.kind() == std::num::IntErrorKind::PosOverflow {
                i32::MAX
            } else {
                0
            }
        });
        match key {
            "name" => skin.name = value,
            "author" => skin.author = value,
            "frags" => skin.frags = n.clamp(0, 1000000),
            "level" => skin.frags = level_frags(n.clamp(1, 100)),
            _ => {}
        }
    }
    skin
}
pub fn find_skins(vfs: &Vfs) -> Vec<WeaponSkin> {
    let mut out = vec![];
    for w in WEAPONS {
        let dir = format!("arsenal/{}", w.id);
        let start = out.len();
        for id in vfs.folders(&dir, false) {
            if skin_id(&id)
                && id != "moderno-ouro"
                && let Some(data) = vfs.read(&format!("{dir}/{id}/skin.txt"), false, 0)
            {
                out.push(parse_skin(w.id, &id, &String::from_utf8_lossy(&data)));
            }
        }
        out[start..].sort_by(|a, b| (a.frags, &a.id).cmp(&(b.frags, &b.id)));
    }
    out
}

fn frame(m: &MdlModel, f: usize) -> Option<&[MdlVertex]> {
    let n = m.verts_per_pose as usize;
    let at = (*m.frame_first_pose.get(f)? as usize).checked_mul(n)?;
    m.poses
        .get(at..at.checked_add(n)?)
        .filter(|s| !s.is_empty())
}
struct Bounds {
    lo: [f32; 3],
    hi: [f32; 3],
}
impl Bounds {
    fn of(vertices: &[MdlVertex]) -> Self {
        let mut b = Self {
            lo: [1e9; 3],
            hi: [-1e9; 3],
        };
        for v in vertices {
            for k in 0..3 {
                b.lo[k] = b.lo[k].min(v.pos[k]);
                b.hi[k] = b.hi[k].max(v.pos[k]);
            }
        }
        b
    }
    fn size(&self, k: usize) -> f32 {
        self.hi[k] - self.lo[k]
    }
    fn mid(&self, k: usize) -> f32 {
        (self.hi[k] + self.lo[k]) / 2.
    }
    fn most(&self) -> f32 {
        (0..3).map(|k| self.size(k)).fold(0.01, f32::max)
    }
}

pub fn fit_model(original: &MdlModel, m: &mut MdlModel) -> bool {
    let frames = original.frame_num_poses.len();
    let still = m.frame_num_poses.len() != frames;
    if still
        && (m.frame_num_poses.len() != 1 || frames > (1 << 24) / (m.verts_per_pose as usize).max(1))
    {
        return false;
    }
    let (Some(first), Some(replacement)) = (frame(original, 0), frame(m, 0)) else {
        return false;
    };
    let want = Bounds::of(first);
    let have = Bounds::of(replacement);
    let most = want.most();
    let ratio = have.most() / most;
    let made = ratio > 0.4
        && (0..3).all(|k| {
            have.lo[k] > want.lo[k] - 0.05 * most && have.hi[k] < want.hi[k] + 0.05 * most
        });
    let mut scale = if !made && !(0.8..=1.25).contains(&ratio) {
        1. / ratio
    } else {
        1.
    };
    let mut shift = [0.; 3];
    if !made {
        for k in 0..3 {
            let room = 1.5 * want.size(k).max(0.25 * most);
            if have.size(k) * scale > room {
                scale = room / have.size(k)
            }
        }
        for (k, d) in shift.iter_mut().enumerate() {
            let off = want.mid(k) - have.mid(k) * scale;
            if scale != 1. || off.abs() > 0.15 * most {
                *d = off
            }
        }
    }
    for v in &mut m.poses {
        for (x, d) in v.pos.iter_mut().zip(shift) {
            *x = *x * scale + d
        }
    }
    if !still {
        return true;
    }
    // A single pose follows the centre of each original frame.
    let middle = |vs: &[MdlVertex], k: usize| {
        (vs.iter().map(|v| v.pos[k] as f64).sum::<f64>() / vs.len() as f64) as f32
    };
    let pose = std::mem::take(&mut m.poses);
    m.frame_first_pose = (0..frames as u32).collect();
    m.frame_num_poses = vec![1; frames];
    m.frame_times = vec![vec![]; frames];
    for f in 0..frames {
        let Some(vs) = frame(original, f) else {
            return false;
        };
        let by: [f32; 3] = std::array::from_fn(|k| middle(vs, k) - middle(first, k));
        for mut v in pose.iter().take(m.verts_per_pose as usize).copied() {
            for (x, d) in v.pos.iter_mut().zip(by) {
                *x += d
            }
            m.poses.push(v);
        }
    }
    true
}
pub type Frags = BTreeMap<String, i32>;
pub fn load_frags(path: &Path) -> io::Result<Frags> {
    let mut out = Frags::new();
    let data = fs::read_to_string(path)?;
    let mut words = data.split_ascii_whitespace();
    while let (Some(w), Some(s)) = (words.next(), words.next()) {
        let Ok(n) = integer_prefix(s).parse::<i32>() else {
            break;
        };
        if n > 0 && WEAPONS.iter().any(|set| set.id == w) {
            out.insert(w.into(), n);
        }
    }
    Ok(out)
}
pub fn save_frags(path: &Path, frags: &Frags) -> io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".tmp");
    let mut f = fs::File::create(&part)?;
    for (w, n) in frags {
        writeln!(f, "{w} {n}")?;
    }
    f.flush()?;
    drop(f);
    fs::rename(part, path)
}
pub fn frags_for(frags: &Frags, weapon: &str) -> i32 {
    if weapon == "player" {
        frags
            .values()
            .map(|&v| i64::from(v))
            .sum::<i64>()
            .min(1000000000) as i32
    } else {
        frags.get(weapon).copied().unwrap_or_default()
    }
}
pub const RULESET_NAMES: [&str; 6] = [
    "default",
    "smackdown",
    "smackdrive",
    "thunderdome",
    "qcon",
    "mtfl",
];
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ruleset {
    pub classic_particles: bool,
    pub own_pack: bool,
    pub own_player: bool,
    pub no_draw_flat: bool,
    pub no_triggers: bool,
    pub no_outline: bool,
}
pub fn ruleset_of(name: &str) -> Ruleset {
    let strict = matches!(name, "smackdown" | "smackdrive" | "qcon");
    Ruleset {
        classic_particles: strict,
        own_pack: strict,
        own_player: name == "qcon",
        no_draw_flat: name == "mtfl",
        no_triggers: strict || name == "thunderdome",
        no_outline: name == "qcon",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progression() {
        assert_eq!(player_level(49), 1);
        assert_eq!(player_level(50), 2);
        assert_eq!(
            parse_skin("rl", "a", "frags 42\nlevel 101foo").frags,
            247500
        );
        assert_eq!(weapon_of("progs/missile.mdl"), "rl");
        assert!(ruleset_of("qcon").own_player);
    }
}
