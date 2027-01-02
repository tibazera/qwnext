//! The rows of the settings, for `tools/compat/check_screens.py`: the cases of a file, printed as `tools/compat/screens.cpp` does.
use qwcore::{
    client::{arsenal::WeaponSkin, settings::Settings},
    ui::words::Words,
    world::textures::TexturePack,
};
use qwui::screens::{Display, Kit, Maker, Mode};
use std::{
    fs,
    io::{self, Write},
};

fn skin(weapon: &str, id: &str, name: &str, author: &str, frags: i32) -> WeaponSkin {
    WeaponSkin {
        weapon: weapon.into(),
        id: id.into(),
        name: name.into(),
        author: author.into(),
        frags,
    }
}
fn pack(map: &str, name: &str) -> TexturePack {
    TexturePack {
        map: map.into(),
        name: name.into(),
        pictures: vec![],
    }
}
fn full(tab: &str) -> Kit {
    let list = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let mode = |w, h, hz| Mode { w, h, hz };
    let sizes = [(2560, 1440), (1920, 1080), (1280, 720)];
    Kit {
        display: Display {
            now: mode(2560, 1440, 359.98),
            modes: sizes
                .iter()
                .flat_map(|&(w, h)| [359.98, 240., 59.94].map(|hz| mode(w, h, hz)))
                .collect(),
            screens: list(&["", "A monitor with a long name"]),
            cards: list(&["NVIDIA GeForce RTX 4090", "AMD Radeon(TM) Graphics"]),
            mouse_hz: 3994,
            dlss: true,
            tear_free: true,
        },
        map: "Dm3".into(),
        capture: if tab == "assistir" {
            "broadcast track next"
        } else {
            "+jump"
        }
        .into(),
        skins: vec![
            ("blue".into(), "game:skins/blue.png".into()),
            ("red & co".into(), "game:skins/red & co.tga".into()),
        ],
        crosshairs: (0..70)
            .map(|i| (format!("c{i}"), format!("game:crosshairs/c{i}.png")))
            .collect(),
        skies: list(&["night", "stars"]),
        packs: vec![
            pack("all", "qwnext_complete"),
            pack("dm3", "rock"),
            pack("dm2", "rock"),
            pack("dm2", "ice"),
        ],
        charsets: list(&["off", "original", "21", "povo"]),
        hud_pictures: list(&["wad", "original", "hud_remaster", "hud_wad_qwgfx14_3f36e7"]),
        bodies: vec![
            skin("player", "rune", "Rune", "", 0),
            skin("player", "forge", "Forge", "", 1_000_000),
        ],
        arsenal: vec![
            skin("rl", "gold", "Gold", "somebody", 10),
            skin("rl", "iron", "Iron", "", 5000),
            skin("axe", "bone", "Bone", "somebody", 0),
        ],
        frags: [("rl".into(), 120), ("lg".into(), 30)].into(),
        museum: true,
        camquake: true,
        competitive: true,
        faithful: true,
        plates: true,
        art: "busy".into(),
        art_percent: 41,
        share: 1,
        ..Kit::default()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (ui, cases) = args.next().zip(args.next()).ok_or("screens UI CASES")?;
    let portuguese = Words::parse(&fs::read_to_string(format!("{ui}/lang/pt-BR.txt"))?);
    let mut fonts = Kit::default().fonts;
    let mut files: Vec<_> = fs::read_dir(format!("{ui}/fonts/text"))?
        .filter_map(|f| f.ok()?.file_name().into_string().ok())
        .filter(|f| f.ends_with(".ttf") || f.ends_with(".otf"))
        .collect();
    files.sort();
    for file in files {
        let stem = &file[..file.len() - 4];
        let family = stem.split('-').next().unwrap_or(stem).to_owned();
        if !fonts.contains(&family) {
            fonts.push(family);
        }
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for case in fs::read_to_string(cases)?.split_terminator("end\n") {
        let (head, text) = case.split_once('\n').ok_or("a case without a line")?;
        let mut head = head.splitn(4, ' ').skip(1);
        let [tab, kit, query] = [(); 3].map(|()| head.next().unwrap_or(""));
        let s = Settings::parse(text);
        let words = |t: &str| {
            let word = portuguese.0.get(t).filter(|_| s.language == "pt-BR");
            word.cloned().unwrap_or_else(|| t.to_owned())
        };
        let kit_here = Kit {
            fonts: fonts.clone(),
            ..if kit == "full" {
                full(tab)
            } else {
                Kit::default()
            }
        };
        writeln!(out, "== {tab} {kit} {query}")?;
        for o in Maker::new(&s, &kit_here, &words).page(tab, query) {
            let rml = o.rml(&|_, n| format!(" n=\"{n}\"")).replace('\n', " ");
            writeln!(out, "{rml}\n  dec {}\n  inc {}", o.dec, o.inc)?;
            for w in &o.swatches {
                writeln!(out, "  {}", w.cmd)?;
            }
        }
    }
    Ok(())
}
