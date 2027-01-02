//! The elements of ezQuake's HUD and what each one starts with, after its `HUD_Register`; and the ready ones of `hud_preset`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

/// `NAME|key=value...`
#[rustfmt::skip]
pub(super) const ELEMENTS: [&str; 74] = [
    "group1|show=0|place=screen|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group2|show=0|place=screen|align_x=center|align_y=top|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group3|show=0|place=screen|align_x=right|align_y=top|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group4|show=0|place=screen|align_x=left|align_y=center|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group5|show=0|place=screen|align_x=center|align_y=center|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group6|show=0|place=screen|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group7|show=0|place=screen|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group8|show=0|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group9|show=0|place=screen|align_x=right|align_y=bottom|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "face|show=1|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1",
    "health|show=1|place=face|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3",
    "bar_health|show=0|place=health|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|height=16|width=64|direction=0|color_nohealth=128 128 128 64|color_normal=32 64 128 128|color_mega=64 96 128 128|color_twomega=128 128 255 128|color_unnatural=255 255 255 128",
    "healthdamage|show=0|place=health|align_x=left|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|duration=0.8",
    "armor|show=1|place=face|align_x=before|align_y=center|pos_x=-32|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|pent_666=1|hidezero=0|text_color_none=|text_color_ga_low=|text_color_ga_normal=|text_color_ya_low=|text_color_ya_normal=|text_color_ra_low=|text_color_ra_normal=",
    "iarmor|show=1|place=armor|align_x=before|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "bar_armor|show=0|place=armor|align_x=left|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|height=16|width=64|direction=1|color_noarmor=128 128 128 64|color_ga_over=48 160 0 128|color_ga=32 128 0 128|color_ya=192 128 0 128|color_ra=128 0 0 128|color_unnatural=255 255 255 128",
    "armordamage|show=0|place=armor|align_x=left|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|duration=0.8",
    "ammo|show=1|place=health|align_x=after|align_y=center|pos_x=32|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|show_always=0|text_color_low=|text_color_normal=",
    "ammo1|show=0|place=ibar|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "ammo2|show=0|place=ammo1|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "ammo3|show=0|place=ammo2|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "ammo4|show=0|place=ammo3|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "iammo|show=1|place=ammo|align_x=before|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|show_always=0",
    "iammo1|show=0|place=ibar|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "iammo2|show=0|place=iammo1|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "iammo3|show=0|place=iammo2|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "iammo4|show=0|place=iammo3|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "gun|show=0|place=ibar|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|wide=0|style=0|scale=1|frame_hide=0",
    "gun2|show=1|place=ibar|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun3|show=1|place=gun2|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun4|show=1|place=gun3|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun5|show=1|place=gun4|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun6|show=1|place=gun5|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun7|show=1|place=gun6|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun8|show=1|place=gun7|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|wide=0|style=0|scale=1|frame_hide=0",
    "key1|show=1|place=ibar|align_x=top|align_y=left|pos_x=0|pos_y=64|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "key2|show=1|place=key1|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "ring|show=1|place=key2|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "pent|show=1|place=ring|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "suit|show=1|place=pent|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "quad|show=1|place=suit|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil1|show=0|place=ibar|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil2|show=0|place=sigil1|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil3|show=0|place=sigil2|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil4|show=0|place=sigil3|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "clock|show=0|place=top|align_x=right|align_y=console|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=8|big=1|style=0|scale=1|blink=1|format=0|content=0",
    "gameclock|show=1|place=top|align_x=right|align_y=console|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=8|big=1|style=0|scale=1|blink=1|countdown=0|offset=0",
    "democlock|show=1|place=top|align_x=right|align_y=console|pos_x=0|pos_y=8|frame=0|frame_color=0 0 0|order=7|big=0|style=0|scale=1|blink=0",
    "fps|show=1|place=gameclock|align_x=center|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|show_min=0|style=0|title=1|scale=1|drop=70",
    "ping|show=0|place=screen|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|period=1|show_pl=1|show_min=0|show_max=0|show_dev=0|style=0|blink=1|scale=1",
    "netproblem|show=1|place=top|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1",
    "tracking|show=1|place=face|align_x=center|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|format=\u{d4}\u{f2}\u{e1}\u{e3}\u{eb}\u{e9}\u{ee}\u{e7}\u{ba} %t %n, \u{ca}\u{d5}\u{cd}\u{d0} for next|scale=1",
    "score_team|show=0|place=screen|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=4 8 32|order=0|style=0|scale=1|align=right|digits=0|colorize=0",
    "score_enemy|show=0|place=score_team|align_x=after|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=32 4 0|order=0|style=0|scale=1|align=right|digits=0|colorize=0",
    "score_difference|show=0|place=score_enemy|align_x=after|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=0|colorize=1",
    "score_position|show=0|place=score_difference|align_x=after|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=0|colorize=1",
    "score_bar|show=0|place=screen|align_x=center|align_y=console|pos_x=0|pos_y=0|frame=0.5|frame_color=0 0 0|order=0|style=0|scale=1|format_small=&c69f%T&r:%t &cf10%E&r:%e $[%D$]|format_big=%t:%e:%Z|format_reversed_big=|format_reversed_small=|frag_length=0",
    "frags|show=0|place=top|align_x=right|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|cell_width=32|cell_height=8|rows=1|cols=4|space_x=1|space_y=1|shownames=0|colors_alpha=1.0|maxname=16|scale=1|strip=1|vertical=0|showteams=0|padtext=1|fliptext=0|style=0|bignum=0|extra_spec_info=ALL|notintp=0|fixedwidth=0|showself_always=1|teamsort=0|hidefrags=0",
    "teamfrags|show=1|place=ibar|align_x=center|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|cell_width=32|cell_height=8|rows=1|cols=2|space_x=1|space_y=1|shownames=0|colors_alpha=1.0|maxname=16|scale=1|strip=1|vertical=0|padtext=1|fliptext=1|style=0|bignum=0|extra_spec_info=1",
    "teaminfo|show=0|place=|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0.2|frame_color=20 20 20|order=0|layout=%p%n $x10%l$x11 %a/%H %w|align_right=0|loc_width=5|name_width=6|low_health=25|armor_style=3|weapon_style=0|show_ammo=0|show_countdown=1|show_enemies=0|show_self=1|show_headers=1|scale=1|powerup_style=1|flag_style=1|header_spacing=1",
    "net|show=0|place=top|align_x=left|align_y=center|pos_x=0|pos_y=0|frame=0.2|frame_color=0 0 0|order=7|scale=1",
    "speed|show=0|place=top|align_x=center|align_y=bottom|pos_x=0|pos_y=-5|frame=0|frame_color=0 0 0|order=7|xyz=0|width=160|height=15|opacity=1",
    "itemsclock|show=0|place=screen|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=1|scale=1|timelimit=5|style=0|filter=|backpacks=0",
    "ownfrags|show=1|place=screen|align_x=center|align_y=top|pos_x=0|pos_y=50|frame=0.2|frame_color=0 0 100|order=1|timeout=3|scale=1.5",
    "tracker|show=0|place=screen|align_x=left|align_y=top|pos_x=0|pos_y=48|frame=0|frame_color=0 0 0|order=0|scale=1|align_right=0",
    "notify|show=0|place=top|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=8|rows=4|cols=30|scale=1|time=4",
    "frametime|show=0|place=fps|align_x=center|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|show_max=1|style=0|title=1|scale=1|spike=10",
    "scoreclock|show=1|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=-10|frame=0|frame_color=0 0 0|order=8|scale=1|format=%d-%m-%Y %H:%M:%S",
    "centerprint|show=0|place=screen|align_x=center|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1",
    "weaponstats|show=0|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1|textalign=center|format=&c990sg&r:%2 &c099ssg&r:%3 &c900rl&r:#7 &c009lg&r:%8",
    "static_text|show=0|place=screen|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1|text=|textalign=left",
    "keys|show=0|place=screen|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0.5|frame_color=20 20 20|order=1|scale=2",
    "mapvote|show=1|place=screen|align_x=right|align_y=top|pos_x=0|pos_y=50|frame=0.2|frame_color=10 10 10 160|order=0|scale=1",
    "radar|show=0|place=top|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|width=30%|height=25%|opacity=0.5",
];

/// Of all of them.
const ALWAYS: [(&str, &str); 5] = [
    ("draw", "1"),
    ("item_opacity", "1"),
    ("border", "0"),
    ("border_color", "0 0 0"),
    ("border_radius", ""),
];

/// Of the HUD as a whole. `vid_conscale` 0: as large as 432 lines need. `hud_pictures`: a folder of `textures/`, or "original".
const WHOLE: [(&str, &str); 7] = [
    ("vid_conscale", "0"),
    ("hud_pictures", "wad"),
    ("hud_digits_trim", "1"),
    ("hud_tp_need", "0"),
    ("hud_sortrules_includeself", "1"),
    ("scr_teaminfo_mega_color", "9cf"),
    ("scr_viewsize", "100"),
];

/// The name of an element, and its keys with their values.
pub(super) fn read(line: &'static str) -> (&'static str, Vec<(&'static str, &'static str)>) {
    let mut parts = line.split('|');
    let name = parts.next().unwrap_or_default();
    let own = parts.filter_map(|p| p.split_once('='));
    (name, ALWAYS.into_iter().chain(own).collect())
}

static DEFAULTS: LazyLock<BTreeMap<String, &'static str>> = LazyLock::new(|| {
    let mut all: BTreeMap<_, _> = WHOLE.map(|(k, v)| (k.to_owned(), v)).into();
    for line in ELEMENTS {
        let (name, keys) = read(line);
        for (key, value) in keys {
            all.insert(format!("hud_{name}_{key}"), value);
        }
    }
    all
});

/// Every setting of the elements, with what it is until somebody changes it.
pub fn defaults() -> &'static BTreeMap<String, &'static str> {
    &DEFAULTS
}

/// `hud_health_pos_x`, and not `hud_pictures`.
pub fn is_element_key(name: &str) -> bool {
    name.starts_with("hud_")
        && !WHOLE.iter().any(|(n, _)| *n == name)
        && defaults().contains_key(name)
}

/// Only what each one shows; places in units of a screen 432 high.
#[rustfmt::skip]
const READY: [(&str, &[&str]); 3] = [
    // Health and armour at the left, ammunition and weapons at the right: the middle stays free.
    ("corners", &[
        "health place=screen align_x=left align_y=bottom pos_x=14 pos_y=-14 scale=1.25 align=left",
        "bar_health place=screen align_x=left align_y=bottom pos_x=14 pos_y=-6 width=90 height=4",
        "armor place=screen align_x=left align_y=bottom pos_x=124 pos_y=-14 scale=1.25 align=left",
        "bar_armor place=screen align_x=left align_y=bottom pos_x=124 pos_y=-6 width=90 height=4 direction=0",
        "iarmor place=screen align_x=left align_y=bottom pos_x=218 pos_y=-14",
        "ammo place=screen align_x=right align_y=bottom pos_x=-14 pos_y=-14 scale=1.25",
        "iammo place=screen align_x=right align_y=bottom pos_x=-108 pos_y=-14",
        "gun8 place=screen align_x=right align_y=bottom pos_x=-14 pos_y=-56",
        "gun7 place=gun8 align_x=right align_y=before pos_y=-4",
        "gun6 place=gun7 align_x=right align_y=before pos_y=-4",
        "gun5 place=gun6 align_x=right align_y=before pos_y=-4",
        "gun4 place=gun5 align_x=right align_y=before pos_y=-4",
        "gun3 place=gun4 align_x=right align_y=before pos_y=-4",
        "quad place=screen align_x=left align_y=bottom pos_x=14 pos_y=-56",
        "pent place=screen align_x=left align_y=bottom pos_x=44 pos_y=-56",
        "ring place=screen align_x=left align_y=bottom pos_x=74 pos_y=-56",
        "suit place=screen align_x=left align_y=bottom pos_x=104 pos_y=-56",
        "key1 place=screen align_x=left align_y=bottom pos_x=134 pos_y=-56",
        "key2 place=screen align_x=left align_y=bottom pos_x=164 pos_y=-56",
    ]),
    // One strip at the bottom, all of it in one look.
    ("strip", &[
        "group8 place=screen align_x=center align_y=bottom pos_y=-6 width=420 height=34 frame=0.55",
        "iarmor place=group8 align_x=left align_y=center pos_x=6",
        "armor place=group8 align_x=left align_y=center pos_x=32",
        "health place=group8 align_x=center align_y=center align=center",
        "ammo place=group8 align_x=right align_y=center pos_x=-32",
        "iammo place=group8 align_x=right align_y=center pos_x=-6",
        "bar_armor place=group8 align_x=left align_y=bottom width=140 height=3",
        "bar_health place=group8 align_x=center align_y=bottom width=138 height=3",
        "gun5 place=group8 align_x=center align_y=before pos_y=-4",
        "gun4 place=gun5 align_x=before align_y=center pos_x=-6",
        "gun3 place=gun4 align_x=before align_y=center pos_x=-6",
        "gun6 place=gun5 align_x=after align_y=center pos_x=6",
        "gun7 place=gun6 align_x=after align_y=center pos_x=6",
        "gun8 place=gun7 align_x=after align_y=center pos_x=6",
        "gun2 place=gun3 align_x=before align_y=center pos_x=-6",
        "quad place=group8 align_x=after align_y=center pos_x=8",
        "pent place=group8 align_x=after align_y=center pos_x=38",
        "ring place=group8 align_x=after align_y=center pos_x=68",
        "suit place=group8 align_x=after align_y=center pos_x=98",
        "key1 place=group8 align_x=before align_y=center pos_x=-8",
        "key2 place=group8 align_x=before align_y=center pos_x=-38",
    ]),
    // The numbers beside the crosshair, for who never looks down.
    ("focus", &[
        "health place=screen align_x=center align_y=center pos_x=-84 pos_y=40 scale=0.75",
        "armor place=screen align_x=center align_y=center pos_x=-84 pos_y=62 scale=0.5",
        "ammo place=screen align_x=center align_y=center pos_x=84 pos_y=40 scale=0.75 align=left",
        "iammo place=screen align_x=center align_y=center pos_x=62 pos_y=64 scale=0.5",
        "gun7 place=screen align_x=center align_y=center pos_x=84 pos_y=64 scale=0.6",
        "gun8 place=gun7 align_x=after align_y=center pos_x=3 scale=0.6",
        "quad place=screen align_x=center align_y=center pos_x=-24 pos_y=64 scale=0.6",
        "pent place=screen align_x=center align_y=center pos_x=-8 pos_y=64 scale=0.6",
        "ring place=screen align_x=center align_y=center pos_x=8 pos_y=64 scale=0.6",
        "suit place=screen align_x=center align_y=center pos_x=24 pos_y=64 scale=0.6",
    ]),
];

/// A ready HUD: every setting that it does not leave at its default. `None`: there is no such one.
pub fn preset(name: &str) -> Option<BTreeMap<String, String>> {
    let (_, lines) = READY.iter().find(|(n, _)| *n == name)?;
    let mut out = BTreeMap::new();
    let stay = ["hud_netproblem_show", "hud_tracking_show", "hud_ownfrags_show"];
    for (key, value) in defaults() {
        let shows = is_element_key(key) && key.ends_with("_show") && *value != "0";
        if shows && !stay.contains(&key.as_str()) {
            out.insert(key.clone(), "0".to_owned());
        }
    }
    for line in *lines {
        let mut words = line.split(' ');
        let head = format!("hud_{}_", words.next().unwrap_or_default());
        out.insert(format!("{head}show"), "1".to_owned());
        for (key, value) in words.filter_map(|w| w.split_once('=')) {
            out.insert(format!("{head}{key}"), value.to_owned());
        }
    }
    // it hangs on the face, which is not there
    for (key, value) in [("place", "screen"), ("align_y", "bottom"), ("pos_y", "-70")] {
        out.insert(format!("hud_tracking_{key}"), value.to_owned());
    }
    Some(out)
}
