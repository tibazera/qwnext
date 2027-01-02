use qwcore::{
    client::{
        arsenal::find_skins,
        art::*,
        looks::*,
        texcache::{Source, pack_bc7},
    },
    fs::Vfs,
    world::{Picture, mdl::MdlModel, textures::open_picture},
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(14695981039346656037, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(1099511628211)
    })
}
fn words(v: &[u32]) -> u64 {
    hash(v.iter().flat_map(|x| x.to_le_bytes()))
}
fn floats(v: &[f32]) -> u64 {
    hash(v.iter().flat_map(|x| x.to_le_bytes()))
}
fn pic(p: &Picture) {
    print!(" pic {} {} {}", p.w, p.h, hash(p.rgba.iter().copied()))
}
fn model(m: &MdlModel) {
    let poses = m
        .poses
        .iter()
        .flat_map(|v| v.pos.into_iter().chain(v.st).chain(v.normal))
        .flat_map(f32::to_le_bytes);
    print!(
        " mdl {} {} {} {} {} {} {} {} {}",
        m.flags,
        m.skin_width,
        m.skin_height,
        m.verts_per_pose,
        hash(m.skin.iter().copied()),
        words(&m.indices),
        hash(poses),
        words(&m.frame_first_pose),
        words(&m.frame_num_poses)
    );
    for s in &m.more_skins {
        print!(" {}", hash(s.iter().copied()));
    }
    for times in &m.frame_times {
        if !times.is_empty() {
            print!(" {}", floats(times));
        }
    }
}
fn main() -> Result<(), String> {
    let vfs = &Vfs::new(std::env::args_os().nth(1).ok_or("missing base")?, "");
    let palette = &vfs
        .read("gfx/palette.lmp", false, 0)
        .ok_or("palette")?
        .try_into()
        .map_err(|_| "palette size")?;
    let mut settings = NewArt {
        world: 1,
        items: 1,
        weapons: 1,
        ..Default::default()
    };
    settings.skins.insert("rl".into(), "gold".into());
    let skins = &SkinLists::new();
    for s in find_skins(vfs).into_iter().chain(own_bodies(vfs)) {
        println!("{} {} {} {} {}", s.weapon, s.id, s.name, s.author, s.frags);
    }
    for glow in [true, false] {
        settings.lumas = glow;
        let a = Art {
            vfs,
            palette,
            settings: &settings,
            skins,
            cache: None,
        };
        for key in [
            "progs/v_rock2.mdl",
            "progs/armor.mdl",
            "progs/armor.mdl|1",
            "progs/armor.mdl|3",
            "progs/armor.mdl|4",
            "progs/armor.mdl|5",
            "progs/armor.mdl|6",
            "progs/backpack.mdl",
            "progs/eyes.mdl",
            "progs/bad.mdl",
            "maps/b_new.bsp",
            OWN_BOLT,
        ] {
            let l = a.read_model(key);
            print!("{key}");
            if let Some(m) = l.mdl {
                model(&m)
            }
            for p in l.skins {
                pic(&p.unwrap_or_default())
            }
            println!();
        }
    }
    settings.lumas = true;
    let a = Art {
        vfs,
        palette,
        settings: &settings,
        skins,
        cache: None,
    };
    let md = a.read_model("progs/player.mdl").mdl.ok_or("player")?;
    println!("pcx {}", hash(dressed(vfs, &md, "shirt")));
    settings.body = "nova".into();
    let a = Art {
        vfs,
        palette,
        settings: &settings,
        skins,
        cache: None,
    };
    let loaded = a.read_art("progs/player.mdl");
    let [base, shirt, pants] = loaded.skins.as_slice() else {
        return Err("body layers".into());
    };
    let body = Body {
        base: base.as_ref(),
        shirt: shirt.as_ref(),
        pants: pants.as_ref(),
    };
    let colors = color_pair(8, 31);
    print!("body");
    model(&loaded.mdl.ok_or("body")?);
    pic(&dress_body(
        base.clone().ok_or("base")?,
        body.shirt,
        body.pants,
        colors,
        palette,
    ));
    for s in ["flat", "red", "shirt"] {
        pic(&a.skin_picture(s, Some(body)).unwrap_or_default())
    }
    println!();
    for mode in 0..=4 {
        print!("tint {mode}");
        pic(&a
            .tinted_skin(&md, "shirt", colors, 0x40c0ff, mode, None)
            .ok_or("tint")?);
        println!();
    }
    for ours in 0..4 {
        let s = a.simple("maps/b_box.bsp", 0, 12., ours).ok_or("simple")?;
        print!("simple {}", floats(&s.center));
        model(&s.model);
        pic(&s.picture);
        println!();
    }
    let b = crate_box(vfs, "maps/b_box.bsp");
    print!("box {}", floats(&b.bounds));
    model(&b.hull);
    println!();
    let source = Source {
        file: vfs.read("skins/red.tga", false, 0).ok_or("red")?,
        luma: vfs.read("skins/red_luma.tga", false, 0),
        limit: 8192,
    };
    let picture =
        open_picture(&source.file, source.luma.as_deref(), source.limit).ok_or("picture")?;
    println!("bc7 {} {}", source.key(), hash(pack_bc7(&picture, None)));
    for look in [0, 1, 2, 6] {
        settings.world = look;
        settings.color_light = look != 0;
        settings.texture_pack = if look == 2 {
            "textures/packs/all/test"
        } else {
            ""
        }
        .into();
        let a = Art {
            vfs,
            palette,
            settings: &settings,
            skins,
            cache: None,
        };
        let count = AtomicUsize::new(0);
        let p = a
            .prepare(
                "maps/test.bsp",
                &[
                    "maps/b_box.bsp".into(),
                    "maps/b_box.bsp".into(),
                    "maps/b_new.bsp".into(),
                ],
                &AtomicBool::new(false),
                |_, _| {
                    count.fetch_add(1, Ordering::Relaxed);
                },
            )?
            .ok_or("cancelled")?;
        print!(
            "map {} {} {} {} {} {} {} {} {}",
            count.into_inner(),
            p.item_brushes.len(),
            p.atlas.size,
            p.atlas.channels,
            hash(p.atlas.pixels),
            hash(
                p.atlas
                    .face_pos
                    .iter()
                    .flatten()
                    .flat_map(|x| x.to_le_bytes())
            ),
            floats(p.sky.as_flattened()),
            p.lamps.len(),
            p.world.creases.len()
        );
        for f in p.world.faces {
            print!(" {}", u8::from(f.wet))
        }
        for t in p.world.textures {
            pic(&t.picture)
        }
        println!();
    }
    Ok(())
}
