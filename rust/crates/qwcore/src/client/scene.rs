//! Protocol snapshot to visible models, beam ends and dynamic lights.
pub use super::prediction::{newest_player_sequence, player_current};
pub use super::settings::{LAST_COLOR, bottom_of, color_pair, safe_skin_name, top_of};
use super::{
    motion::{Motion, Pose, angle_diff},
    prediction::{Solids, slot_of},
};
use crate::proto::{plain_name, protocol::MAX_CLIENTS, svc::Parser};
use crate::world::collision::{Collision, Vec3, dot};
use std::{
    array::from_fn,
    borrow::Cow,
    sync::{Arc, LazyLock},
};

pub const NOBODY: i32 = -2;
pub const RD_MAX_EDICTS: usize = 32768;
pub const OWN_BOLT: &str = "progs/bolt of ours.mdl";
pub const ART_DEFAULT: i32 = 0;
pub const ART_QUAKE: i32 = 1;
pub const ART_REMASTER: i32 = 2;
pub const ART_NEW: i32 = 3;
pub const ART_NQUAKE: i32 = 4;
pub const ART_CAMQUAKE: i32 = 5;
pub const ART_FAITHFUL: i32 = 6;
pub const ART_SKIN: i32 = 7;
pub const PLAYER_COLORS: [(&str, i32); 35] = [
    ("White", 0xababab),
    ("Brown", 0x6b531f),
    ("Lavender", 0x6b6b97),
    ("Khaki", 0x4b4b0b),
    ("Red", 0x5f0000),
    ("Light Brown", 0x835713),
    ("Peach", 0xbf772f),
    ("Light Peach", 0xa77b5f),
    ("Purple", 0x7f5b6f),
    ("Dark Purple", 0x8b4f6b),
    ("Tan", 0xa3877b),
    ("Green", 0x4f6357),
    ("Yellow", 0xbba70f),
    ("Blue", 0x2323bf),
    ("Orange", 0xe35b13),
    ("Bright Red", 0xff0000),
    ("Black", 0x141414),
    ("Lime", 0xbfff00),
    ("Neon Green", 0x39ff14),
    ("Spring Green", 0x00ff7f),
    ("Cyan", 0x00ffff),
    ("Sky Blue", 0x00bfff),
    ("Azure", 0x007fff),
    ("Violet", 0x9400d3),
    ("Magenta", 0xff00ff),
    ("Hot Pink", 0xff1493),
    ("Coral", 0xff6450),
    ("Crimson", 0xdc143c),
    ("Gold", 0xffd700),
    ("Teal", 0x008080),
    ("Mint", 0x98ff98),
    ("Light Violet", 0xc8a2ff),
    ("Navy", 0x000080),
    ("Pure White", 0xffffff),
    ("Silver", 0xc0c0c0),
];

pub fn bolt_alpha(v: f32) -> f32 {
    if v > 0. { v.clamp(0.25, 1.) } else { 1. }
}

pub fn is_body(model: &str) -> bool {
    matches!(model, "progs/player.mdl" | "progs/vwplayer.mdl")
}

fn dead(frame: i32) -> bool {
    (41..=102).contains(&frame)
}

#[derive(Clone, Debug)]
pub struct SceneEntity {
    pub model: Arc<str>,
    pub frame: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub colors: i32,
    pub number: usize,
    pub effects: u32,
    pub skinnum: i16,
    pub holder: i32,
    pub slot: i32,
    pub skin: String,
    pub in_hand: bool,
    pub art: i32,
    pub length: f32,
    pub glow: f32,
    pub alpha: f32,
    pub tint: i32,
    pub tint_mode: i32,
    pub shines: bool,
    pub shell: i32,
    pub plate: String,
    pub outline: i32,
    pub xray: i32,
    pub hang: [f32; 2],
    pub sideways: bool,
    pub turned: f32,
    pub turns: bool,
}

impl Default for SceneEntity {
    fn default() -> Self {
        Self {
            model: Default::default(),
            frame: Default::default(),
            origin: Default::default(),
            angles: Default::default(),
            colors: -1,
            number: Default::default(),
            effects: Default::default(),
            skinnum: Default::default(),
            holder: -1,
            slot: -1,
            skin: Default::default(),
            in_hand: Default::default(),
            art: Default::default(),
            length: 1.,
            glow: 1.,
            alpha: 1.,
            tint: -1,
            tint_mode: Default::default(),
            shines: Default::default(),
            shell: -1,
            plate: Default::default(),
            outline: -1,
            xray: -1,
            hang: Default::default(),
            sideways: Default::default(),
            turned: Default::default(),
            turns: Default::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SceneLight {
    pub origin: Vec3,
    pub radius: f32,
    pub color: Vec3,
    pub extra: bool,
}

impl Default for SceneLight {
    fn default() -> Self {
        Self {
            origin: Default::default(),
            radius: Default::default(),
            color: [1., 1., 1.],
            extra: Default::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ForcedLooks {
    pub team_colors: i32,
    pub enemy_colors: i32,
    pub team_skin: String,
    pub enemy_skin: String,
    pub no_skins: bool,
    pub team_by_player: i32,
    pub enemy_by_player: i32,
    pub team_power: [String; 3],
    pub enemy_power: [String; 3],
    pub team_tint: i32,
    pub enemy_tint: i32,
    pub tint_mode: i32,
    pub tint_mode_dead: i32,
}

impl Default for ForcedLooks {
    fn default() -> Self {
        Self {
            team_colors: -1,
            enemy_colors: -1,
            team_skin: Default::default(),
            enemy_skin: Default::default(),
            no_skins: Default::default(),
            team_by_player: Default::default(),
            enemy_by_player: Default::default(),
            team_power: Default::default(),
            enemy_power: Default::default(),
            team_tint: -1,
            enemy_tint: -1,
            tint_mode: Default::default(),
            tint_mode_dead: -1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProjectileColor {
    pub color: i32,
    pub shines: bool,
}

impl Default for ProjectileColor {
    fn default() -> Self {
        Self {
            color: -1,
            shines: true,
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct ProjectileColors {
    pub lightning: ProjectileColor,
    pub rocket: ProjectileColor,
    pub grenade: ProjectileColor,
    pub spike: ProjectileColor,
}

#[derive(Default, Debug, Clone)]
pub struct SceneFilter {
    pub dead_bodies: i32,
    pub gibs: bool,
    pub backpacks: bool,
    pub flames: bool,
    pub nails: bool,
    pub rockets: bool,
}

#[derive(Clone)]
pub struct SceneOptions<'a> {
    pub tracked_body: bool,
    pub motion: Option<&'a Motion>,
    pub world: Option<&'a Collision>,
    pub fake_shaft: f32,
    pub muzzle_flash: i32,
    pub powerup_glow: i32,
    pub explosion_light: f32,
    pub vwep: &'a [Arc<str>],
    pub explosion_sprite: bool,
    pub green_explosions: bool,
    pub muzzle_scale: f32,
    pub glow_scale: f32,
}

impl Default for SceneOptions<'_> {
    fn default() -> Self {
        Self {
            tracked_body: Default::default(),
            motion: Default::default(),
            world: Default::default(),
            fake_shaft: 1.,
            muzzle_flash: 1,
            powerup_glow: 1,
            explosion_light: 1.,
            vwep: &[],
            explosion_sprite: true,
            green_explosions: Default::default(),
            muzzle_scale: 1.,
            glow_scale: 1.,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub now: f64,
    pub map: Arc<str>,
    pub tracked: i32,
    pub eye: Vec3,
    pub angles: Vec3,
    pub entities: Vec<SceneEntity>,
    pub lights: Vec<SceneLight>,
    pub beam_ends: Vec<Vec3>,
    models: Vec<Arc<str>>,
    /// State of minstd_rand. Start at 1 to replay the reference sequence.
    pub roll_seed: u32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            now: 0.,
            map: Arc::default(),
            tracked: -1,
            eye: [0.; 3],
            angles: [0.; 3],
            entities: Vec::new(),
            lights: Vec::new(),
            beam_ends: Vec::new(),
            models: Vec::new(),
            roll_seed: 1,
        }
    }
}

pub fn info_str<'a>(info: &'a [u8], key: &str) -> Cow<'a, [u8]> {
    let mut fields = info.split(|&b| b == b'\\').skip(1);
    while let (Some(k), Some(v)) = (fields.next(), fields.next()) {
        if k == key.as_bytes() {
            return if key == "name" {
                Cow::Owned(plain_name(v))
            } else {
                Cow::Borrowed(v)
            };
        }
    }
    Cow::Borrowed(&[])
}

pub fn player_skin_name(info: &[u8]) -> String {
    safe_skin_name(std::str::from_utf8(&info_str(info, "skin")).unwrap_or_default())
}

pub fn player_colors(info: &[u8]) -> i32 {
    let known = |key| {
        let value = info_str(info, key);
        let mut b = value
            .iter()
            .copied()
            .skip_while(|v| v.is_ascii_whitespace() || *v == 11)
            .peekable();
        if b.peek() == Some(&b'+') {
            b.next();
        }
        let mut n = 0;
        for x in b.take_while(u8::is_ascii_digit) {
            n = n * 10 + i32::from(x - b'0');
            if n > LAST_COLOR {
                return 13;
            }
        }
        n
    };
    color_pair(known("topcolor"), known("bottomcolor"))
}

pub fn color_shade(color: i32, i: usize, palette: &[u8; 768]) -> [u8; 3] {
    let color = color.clamp(0, LAST_COLOR) as usize;
    let i = i.min(15);
    if color < 14 {
        let base = (color * 16 + if color < 8 { i } else { 15 - i }) * 3;
        from_fn(|k| palette[base + k])
    } else {
        from_fn(|k| {
            (((PLAYER_COLORS[color].1 >> (16 - 8 * k)) & 255) as usize * (i + 1) / 16) as u8
        })
    }
}

pub fn player_palette(mut palette: [u8; 768], colors: i32) -> [u8; 768] {
    if colors >= 0 {
        let own = palette;
        for (row, c) in [(1, top_of(colors)), (6, bottom_of(colors))] {
            for i in 0..16 {
                let base = (row * 16 + i) * 3;
                palette[base..base + 3].copy_from_slice(&color_shade(c, i, &own));
            }
        }
    }
    palette
}

pub fn player_present(p: &Parser, slot: usize) -> bool {
    p.userinfo.get(slot).is_some_and(|u| {
        u.info.windows(6).any(|w| w == b"\\name\\")
            && !u
                .info
                .windows(b"\\*spectator\\1".len())
                .any(|w| w == b"\\*spectator\\1")
    })
}

pub fn racing(p: &Parser) -> bool {
    p.serverinfo
        .get(b"ktxmode".as_slice())
        .is_some_and(|s| s == b"race")
}

pub fn other_racer(p: &Parser, track: i32, entity: i32) -> bool {
    (1..=32).contains(&entity) && entity - 1 != track && racing(p)
}

pub fn allowed_looks(mut f: ForcedLooks, fpd: i32) -> ForcedLooks {
    if fpd & 768 != 0 {
        f.enemy_by_player = 0;
        f.team_tint = -1;
        f.enemy_tint = -1;
    }
    if fpd & 256 != 0 {
        f.team_skin.clear();
        f.enemy_skin.clear();
        f.team_power = Default::default();
        f.enemy_power = Default::default();
    }
    if fpd & 512 != 0 {
        f.team_colors = -1;
        f.enemy_colors = -1;
    }
    f
}

fn team_of(p: &Parser, slot: i32) -> Cow<'_, [u8]> {
    p.userinfo
        .get(slot as usize)
        .map(|u| info_str(&u.info, "team"))
        .unwrap_or_default()
}

fn player_skin(p: &Parser, slot: usize, kind: i32, mate: bool, team: &[u8]) -> String {
    match kind {
        1 => {
            let name = crate::proto::readable(&info_str(&p.userinfo[slot].info, "name"));
            safe_skin_name(
                &name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') {
                            c.to_ascii_lowercase()
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>(),
            )
        }
        2 => p.userinfo[slot].id.to_string(),
        3 => {
            let n = (0..=slot)
                .filter(|&i| {
                    (player_present(p, i) || i == slot)
                        && (!team.is_empty() && team_of(p, i as i32) == team) == mate
                })
                .count();
            format!("{}{n}", if mate { "t" } else { "e" })
        }
        _ => String::new(),
    }
}

pub fn force_looks(p: &Parser, reference: i32, f: &ForcedLooks, s: &mut Scene) {
    let team = team_of(p, reference);
    for e in &mut s.entities {
        if e.slot as usize >= MAX_CLIENTS || e.art != ART_DEFAULT {
            continue;
        }
        let mate = e.slot == reference || (!team.is_empty() && team_of(p, e.slot) == team);
        let (colors, by, skin, tint, power) = if mate {
            (
                f.team_colors,
                f.team_by_player,
                &f.team_skin,
                f.team_tint,
                &f.team_power,
            )
        } else {
            (
                f.enemy_colors,
                f.enemy_by_player,
                &f.enemy_skin,
                f.enemy_tint,
                &f.enemy_power,
            )
        };
        if colors >= 0 {
            e.colors = colors;
        }
        if f.no_skins {
            e.skin.clear();
        }
        let own = player_skin(p, e.slot as usize, by, mate && !team.is_empty(), &team);
        if !own.is_empty() {
            e.skin = own;
        }
        if !skin.is_empty() {
            e.skin.clone_from(skin);
        }
        if is_body(&e.model) {
            e.tint = tint;
            e.tint_mode = if dead(e.frame) && f.tint_mode_dead >= 0 {
                f.tint_mode_dead
            } else {
                f.tint_mode
            };
        }
        let index = ((e.effects >> 6) & 3) as usize;
        if index != 0 && !power[index - 1].is_empty() {
            e.skin.clone_from(&power[index - 1]);
        }
    }
}

fn owner(e: &SceneEntity) -> i32 {
    if e.slot >= 0 { e.slot } else { e.holder }
}

fn shirt(colors: i32) -> i32 {
    PLAYER_COLORS[top_of(colors).min(LAST_COLOR) as usize].1
}

pub fn outline_models(
    p: &Parser,
    reference: i32,
    color: i32,
    team: i32,
    enemy: i32,
    shirts: bool,
    s: &mut Scene,
) {
    let mut worn = [-1; MAX_CLIENTS];
    if shirts {
        for e in &s.entities {
            if e.colors >= 0
                && let Some(c) = worn.get_mut(e.slot as usize)
            {
                *c = shirt(e.colors);
            }
        }
    }
    let mine = team_of(p, reference);
    for e in &mut s.entities {
        let m = &e.model;
        if !(m.ends_with(".mdl") || m.ends_with(".bsp"))
            || m.as_ref() == "progs/eyes.mdl"
            || m.starts_with("progs/flame")
            || m.starts_with("progs/bolt")
        {
            continue;
        }
        let slot = owner(e);
        let mate = (slot as usize) < MAX_CLIENTS
            && (slot == reference || (!mine.is_empty() && team_of(p, slot) == mine));
        let c = worn.get(slot as usize).copied().unwrap_or(-1);
        let own = if slot < 0 || c >= 0 {
            c
        } else if mate {
            team
        } else {
            enemy
        };
        e.outline = if own >= 0 { own } else { color };
    }
}

pub fn powerup_shells(s: &mut Scene) {
    let mut of = [-1; MAX_CLIENTS];
    for e in &s.entities {
        if let Some(c) = of.get_mut(e.slot as usize) {
            match e.effects & 192 {
                64 => *c = 0x3070ff,
                128 => *c = 0xff2818,
                192 => *c = 0xd040ff,
                _ => {}
            }
        }
    }
    for e in &mut s.entities {
        if let Some(&c) = of.get(owner(e) as usize)
            && e.model.ends_with(".mdl")
            && e.model.as_ref() != "progs/eyes.mdl"
        {
            e.shell = c;
        }
    }
}

fn distance2(a: Vec3, b: Vec3) -> f32 {
    let d = from_fn(|k| a[k] - b[k]);
    dot(&d, &d)
}

pub fn xray_players(s: &mut Scene, eye: Vec3, reach: f32) {
    for e in &mut s.entities {
        if e.slot < 0
            || !is_body(&e.model)
            || dead(e.frame)
            || reach > 0. && distance2(e.origin, eye) > reach * reach
        {
            continue;
        }
        e.xray = if e.colors >= 0 {
            shirt(e.colors)
        } else {
            0xffffff
        };
    }
}

pub fn shadows_of(s: &Scene, which: i32, eye: Vec3) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    if which <= 0 {
        return out;
    }
    for e in &s.entities {
        let body = is_body(&e.model) && !e.in_hand;
        if !body
            && (which < 2
                || e.holder >= 0
                || ![
                    "progs/g_",
                    "progs/armor",
                    "progs/backpack",
                    "progs/quaddama",
                    "progs/invulner",
                    "progs/invisibl",
                    "progs/suit",
                    "progs/w_",
                    "progs/b_",
                ]
                .iter()
                .any(|&k| e.model.starts_with(k)))
        {
            continue;
        }
        let [x, y, z] = e.origin;
        out.push([x, y, z, if body { 22. } else { 18. }]);
    }
    let far = |a: &[f32; 4]| distance2([a[0], a[1], a[2]], eye);
    out.sort_unstable_by(|a, b| far(a).total_cmp(&far(b)));
    out.truncate(32);
    out
}

pub fn flame_kind(e: &SceneEntity) -> i32 {
    if e.number < RD_MAX_EDICTS {
        return 0;
    }
    match e.model.as_ref() {
        "progs/flame.mdl" => 1,
        "progs/flame2.mdl" => 2 + i32::from(e.frame == 1),
        _ => 0,
    }
}

fn nail(m: &str) -> bool {
    matches!(m, "progs/spike.mdl" | "progs/s_spike.mdl")
}

pub fn filter_scene(f: &SceneFilter, s: &mut Scene) {
    s.entities.retain(|e| {
        if e.in_hand {
            return true;
        }
        let m = e.model.as_ref();
        if is_body(m) || e.holder >= 0 {
            return match f.dead_bodies {
                2.. => !dead(e.frame),
                1 => !matches!(e.frame, 49 | 60 | 69 | 84 | 93 | 102),
                _ => true,
            };
        }
        !(f.gibs
            && matches!(
                m,
                "progs/h_player.mdl" | "progs/gib1.mdl" | "progs/gib2.mdl" | "progs/gib3.mdl"
            )
            || f.backpacks && m == "progs/backpack.mdl"
            || f.nails && nail(m)
            || f.rockets && m == "progs/missile.mdl"
            || f.flames && flame_kind(e) != 0)
    });
}

pub fn leave_out_around(camera: Vec3, s: &mut Scene) {
    s.entities.retain(|e| {
        let Some(n) = e.model.strip_prefix("progs/") else {
            return true;
        };
        let mark = is_body(&e.model) && e.slot < 0 && !dead(e.frame);
        let item = n.starts_with("g_")
            || n.ends_with("_key.mdl")
            || matches!(
                n,
                "armor.mdl"
                    | "backpack.mdl"
                    | "quaddama.mdl"
                    | "invulner.mdl"
                    | "invisibl.mdl"
                    | "suit.mdl"
            );
        let up = camera[2] - e.origin[2];
        let (lo, hi) = if mark { (-30., 40.) } else { (-12., 60.) };
        e.in_hand
            || !(mark || item)
            || !((camera[0] - e.origin[0]).hypot(camera[1] - e.origin[1]) < 26.
                && up > lo
                && up < hi)
    });
}
// libstdc++ scales all three components before squaring.
fn hypot3(d: Vec3) -> f32 {
    let max = d.iter().fold(0f32, |m, v| m.max(v.abs()));
    if max == 0. {
        return 0.;
    }
    let scaled = d.map(|v| v / max);
    max * dot(&scaled, &scaled).sqrt()
}

pub fn hide_tracked_eyes(s: &mut Scene) {
    if s.tracked >= 0 {
        s.entities.retain(|e| {
            e.model.as_ref() != "progs/eyes.mdl"
                || hypot3(from_fn(|k| e.origin[k] - s.eye[k])) >= 40.
        });
    }
}

pub fn color_projectiles(c: &ProjectileColors, s: &mut Scene) {
    for e in &mut s.entities {
        let p = match e.model.as_ref() {
            m if m.starts_with("progs/bolt") => &c.lightning,
            "progs/missile.mdl" => &c.rocket,
            "progs/grenade.mdl" => &c.grenade,
            m if nail(m) => &c.spike,
            _ => continue,
        };
        if p.color >= 0 {
            e.tint = p.color;
            e.tint_mode = 0;
            e.shines = p.shines;
        }
    }
}

pub fn rockets_as_grenades(s: &mut Scene) {
    static GRENADE: LazyLock<Arc<str>> = LazyLock::new(|| "progs/grenade.mdl".into());
    for e in &mut s.entities {
        if e.model.as_ref() == "progs/missile.mdl" {
            e.model = GRENADE.clone();
        }
    }
}

fn effect_light(effects: u32, origin: Vec3, scale: f32, lights: &mut Vec<SceneLight>) {
    let (radius, color) = if effects & 4 != 0 {
        (400., [1.; 3])
    } else {
        match effects & 192 {
            192 => (200., [1.25, 0.55, 1.5]),
            64 => (200., [0.5, 0.75, 1.7]),
            128 => (200., [1.6, 0.5, 0.4]),
            _ if effects & 8 != 0 => (200., [1.; 3]),
            _ => return,
        }
    };
    lights.push(SceneLight {
        origin,
        radius,
        color: color.map(|x| x * scale),
        extra: false,
    });
}

fn aim_bolt(
    world: &Collision,
    solids: &Solids,
    from: Vec3,
    angles: Vec3,
    share: f32,
    end: Vec3,
) -> Vec3 {
    let rad = std::f32::consts::PI / 180.;
    let [x, y, z]: Vec3 = from_fn(|k| end[k] - from[k]);
    let pitch = -z.atan2((x * x + y * y).sqrt()) / rad;
    let yaw = y.atan2(x) / rad;
    let a = (pitch + angle_diff(angles[0], pitch) * share) * rad;
    let b = (yaw + angle_diff(angles[1], yaw) * share) * rad;
    let to = [
        from[0] + 600. * a.cos() * b.cos(),
        from[1] + 600. * a.cos() * b.sin(),
        from[2] - 600. * a.sin(),
    ];
    world.trace_line(&solids.ents, &from, &to).endpos
}

fn pose(p: &Parser, m: Option<&Motion>, slot: usize) -> Pose {
    let s = &p.players[slot];
    m.map_or(
        Pose {
            origin: s.origin,
            angles: s.angles,
            ..Pose::default()
        },
        |m| m.player(slot, s),
    )
}

fn beams(p: &Parser, s: &mut Scene, o: &SceneOptions<'_>, current: &[bool; MAX_CLIENTS]) {
    static BOLTS: LazyLock<[Arc<str>; 3]> =
        LazyLock::new(|| ["progs/bolt.mdl", "progs/bolt2.mdl", "progs/bolt3.mdl"].map(Arc::from));
    let mut solids = None;
    s.beam_ends.clear();
    for (i, b) in p.beams.iter().enumerate() {
        s.beam_ends.push(b.end);
        if b.end_time < s.now || !(1..=3).contains(&b.kind) {
            continue;
        }
        let mut start = b.start;
        let mut end = b.end;
        if (1..=32).contains(&b.entity) && current[b.entity as usize - 1] {
            let slot = b.entity - 1;
            if let Some(m) = o.motion {
                let at = pose(p, Some(m), slot as usize);
                start = at.origin;
                start[2] += 16.;
                if let Some(world) = o.world
                    && o.fake_shaft > 0.
                {
                    end = aim_bolt(
                        world,
                        solids.get_or_insert_with(|| Solids::of(p)),
                        start,
                        at.angles,
                        o.fake_shaft,
                        end,
                    );
                    s.beam_ends[i] = end;
                }
            }
            if slot == s.tracked {
                start = s.eye;
                start[2] -= 22.;
            }
        }
        s.lights.push(SceneLight {
            origin: end,
            radius: 180.,
            color: [0.6, 0.85, 1.6],
            extra: true,
        });
        let dist = from_fn(|k| end[k] - start[k]);
        let [x, y, z] = dist;
        let positive = |a: f32| if a < 0. { a + 360. } else { a };
        let (pitch, yaw) = if x == 0. && y == 0. {
            (if z > 0. { 90. } else { 270. }, 0.)
        } else {
            (
                positive(z.atan2((x * x + y * y).sqrt()) * 57.29578),
                positive(y.atan2(x) * 57.29578),
            )
        };
        let mut d = dot(&dist, &dist).sqrt();
        if d <= 0. {
            continue;
        }
        let step = dist.map(|v| v / d * 30.);
        let mut roll = i * 59;
        if o.motion.is_some() {
            s.roll_seed = ((u64::from(s.roll_seed.max(1)) * 48271) % 2147483647) as u32;
            roll += (s.roll_seed % 360) as usize;
        }
        for seg in 0..128 {
            if d <= 0. {
                break;
            }
            s.entities.push(SceneEntity {
                model: BOLTS[b.kind as usize - 1].clone(),
                origin: start,
                angles: [pitch, yaw, ((seg * 137 + roll) % 360) as f32],
                ..SceneEntity::default()
            });
            for k in 0..3 {
                start[k] += step[k];
            }
            d -= 30.;
        }
    }
}

fn body(e: &mut SceneEntity, p: &Parser, slot: usize) {
    if let Some(u) = p.userinfo.get(slot) {
        e.slot = slot as i32;
        e.colors = player_colors(&u.info);
        e.skin = player_skin_name(&u.info);
    }
}

fn model(models: &[Arc<str>], index: usize) -> Arc<str> {
    if index == 0 {
        return Arc::default();
    }
    models.get(index).cloned().unwrap_or_default()
}

/// Refill a scene, keeping its buffers. Track -1 picks the first current player, NOBODY keeps a free camera.
pub fn build_scene(p: &Parser, track: i32, s: &mut Scene, o: &SceneOptions<'_>) {
    s.entities.clear();
    s.lights.clear();
    s.models.resize_with(p.models.len(), Arc::default);
    for (name, raw) in s.models.iter_mut().zip(&p.models) {
        if name.as_bytes() != raw {
            *name = String::from_utf8_lossy(raw).as_ref().into();
        }
    }
    s.map = model(&s.models, 1);
    let now = o.motion.map_or(p.now, Motion::now);
    s.now = now;
    let newest = newest_player_sequence(p);
    let current: [bool; MAX_CLIENTS] = from_fn(|j| super::prediction::current_at(p, j, newest));
    s.tracked = if track == NOBODY {
        -1
    } else if current.get(track as usize) == Some(&true) {
        track
    } else {
        current.iter().position(|&c| c).map_or(-1, |j| j as i32)
    };
    let track = s.tracked as usize;
    s.eye = [0.; 3];
    s.angles = [0.; 3];
    if track < MAX_CLIENTS {
        let at = pose(p, o.motion, track);
        s.eye = at.origin;
        s.eye[2] += 22.;
        s.angles = at.angles;
    }
    let mut add = |number: usize,
                   index: usize,
                   frame: u16,
                   skin: i16,
                   colormap: u8,
                   effects: u32,
                   origin: Vec3,
                   angles: Vec3| {
        let mut e = SceneEntity {
            number,
            model: model(&s.models, index),
            frame: i32::from(frame),
            skinnum: skin,
            origin,
            angles,
            ..SceneEntity::default()
        };
        if number < RD_MAX_EDICTS {
            if p.player_model != 0 && index == p.player_model && colormap != 0 {
                body(&mut e, p, usize::from(colormap) - 1);
            }
            if let Some(m) = o.motion {
                let at = m.entity(number, &origin, &angles);
                e.origin = at.origin;
                e.angles = at.angles;
            }
        }
        effect_light(effects, e.origin, 1., &mut s.lights);
        if !e.model.is_empty() {
            s.entities.push(e);
        }
    };
    if p.valid_sequence != 0 {
        for e in &p.frames[slot_of(p.valid_sequence)].entities {
            add(
                e.number,
                e.model as usize,
                e.frame,
                e.skin,
                e.colormap,
                e.effects,
                e.origin,
                e.angles,
            );
        }
    }
    if p.replacement.valid {
        for e in &p.replacement.entities {
            if e.number > MAX_CLIENTS {
                add(
                    e.number,
                    e.model as usize,
                    e.frame,
                    e.skin,
                    e.colormap,
                    e.effects,
                    e.origin,
                    e.angles,
                );
            }
        }
    }
    for (i, e) in p.statics.iter().enumerate() {
        add(
            RD_MAX_EDICTS + i,
            e.model as usize,
            e.frame,
            e.skin,
            0,
            e.effects,
            e.origin,
            e.angles,
        );
    }
    for (j, &visible) in current.iter().enumerate() {
        if !visible {
            continue;
        }
        let at = pose(p, o.motion, j);
        if o.powerup_glow == 1 || o.powerup_glow == 2 && j != track {
            effect_light(p.players[j].effects, at.origin, o.glow_scale, &mut s.lights);
        }
        let flash = p.muzzle_flash[j];
        if o.muzzle_flash != 0
            && !(o.muzzle_flash == 2 && j == track)
            && flash >= 0.
            && now >= flash
            && now - flash < 0.1
        {
            let yaw = at.angles[1] / 57.29578;
            let pitch = at.angles[0] / 57.29578;
            let [x, y, z] = at.origin;
            let origin = [
                x + 18. * (pitch.cos() * yaw.cos()),
                y + 18. * (pitch.cos() * yaw.sin()),
                z + 16. + 18. * -pitch.sin(),
            ];
            s.lights.push(SceneLight {
                origin,
                radius: 200.,
                color: [1.25, 0.98, 0.65].map(|v| v * o.muzzle_scale),
                extra: false,
            });
        }
    }
    static EXPLOSION: LazyLock<Arc<str>> = LazyLock::new(|| "progs/s_explod.spr".into());
    for &(origin, start) in &p.explosions {
        let age = now - start;
        if start < 0. || !(0. ..1.).contains(&age) {
            continue;
        }
        if age < 0.5 && o.explosion_light > 0. {
            let radius = (f64::from(150. + 200. * o.explosion_light.min(1.)) - 300. * age) as f32;
            let color = if o.green_explosions {
                [0.48, 1.35, 0.48]
            } else {
                [1.35, 0.88, 0.48]
            };
            s.lights.push(SceneLight {
                origin,
                radius,
                color,
                extra: false,
            });
        }
        if o.explosion_sprite {
            s.entities.push(SceneEntity {
                model: EXPLOSION.clone(),
                frame: (age * 10.) as i32,
                origin,
                ..SceneEntity::default()
            });
        }
    }
    beams(p, s, o, &current);
    for (j, &visible) in current.iter().enumerate() {
        if !visible || j == track && !o.tracked_body {
            continue;
        }
        let player = &p.players[j];
        let at = pose(p, o.motion, j);
        let mut e = SceneEntity {
            model: model(&s.models, player.model),
            frame: player.frame.into(),
            origin: at.origin,
            angles: [-at.angles[0] / 3., at.angles[1], 0.],
            skinnum: player.skin,
            ..SceneEntity::default()
        };
        if player.model == p.player_model && p.player_model != 0 {
            body(&mut e, p, j);
            e.effects = player.effects;
            if let Some(base) = o.vwep.first().filter(|b| !b.is_empty()) {
                let mut held = usize::from(player.weapon);
                if p.mvd {
                    let view = model(&s.models, p.player_stats[j][2] as usize);
                    let names = [
                        "progs/v_axe.mdl",
                        "progs/v_shot.mdl",
                        "progs/v_shot2.mdl",
                        "progs/v_nail.mdl",
                        "progs/v_nail2.mdl",
                        "progs/v_rock.mdl",
                        "progs/v_rock2.mdl",
                        "progs/v_light.mdl",
                    ];
                    if let Some(i) = names.iter().position(|&n| view.as_ref() == n) {
                        held = i + 1;
                    }
                }
                if held > 0
                    && let Some(w) = o.vwep.get(held).filter(|w| !w.is_empty())
                {
                    e.model = if base.as_ref() == "-" {
                        Arc::default()
                    } else {
                        base.clone()
                    };
                    if w.as_ref() != "-" {
                        s.entities.push(SceneEntity {
                            model: w.clone(),
                            frame: e.frame,
                            origin: e.origin,
                            angles: e.angles,
                            holder: j as i32,
                            ..SceneEntity::default()
                        });
                    }
                }
            }
        }
        if !e.model.is_empty() {
            s.entities.push(e);
        }
    }
    if s.tracked >= 0 && racing(p) {
        s.entities.retain_mut(|e| {
            if e.slot < 0 && e.holder < 0 || e.slot == s.tracked || e.holder == s.tracked {
                return true;
            }
            let [x, y, z] = e.origin;
            let d = [x - s.eye[0], y - s.eye[1], z + 22. - s.eye[2]];
            let away = hypot3(d);
            e.alpha = away.min(256.) / 512.;
            away >= 24.
        });
    }
}
