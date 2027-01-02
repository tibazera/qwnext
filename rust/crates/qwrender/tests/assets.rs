//! Loading under the validation layers. Without Vulkan these pass without testing, unless `QWNEXT_REQUIRE_GPU` is set.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]

use qwcore::client::art::NewArt;
use qwcore::client::looks::color_pair;
use qwcore::client::scene::{Scene, SceneEntity};
use qwcore::fs::Vfs;
use qwgpu::{Gpu, GpuOptions, has_layer};
use qwrender::{Assets, Files, Options, Renderer};

fn start(basedir: &str, palette: [u8; 768]) -> Option<(Gpu, Renderer, Assets)> {
    let required = std::env::var_os("QWNEXT_REQUIRE_GPU").is_some();
    let gpu = Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation"),
        device: None,
        instance_extensions: Vec::new(),
    });
    let gpu = match gpu {
        Ok(gpu) => gpu,
        Err(e) => {
            assert!(!required, "{e}");
            println!("skipped: {e}");
            return None;
        }
    };
    let files = Files {
        vfs: Vfs::new(basedir, "qw"),
        palette,
        skins: Default::default(),
        cache: None,
    };
    let assets = Assets::new(&gpu, files, NewArt::default());
    Some((gpu.clone(), Renderer::new(&gpu).unwrap(), assets))
}

fn thing(model: &str, number: usize) -> SceneEntity {
    SceneEntity {
        model: model.into(),
        number,
        ..SceneEntity::default()
    }
}

#[test]
fn a_map_that_is_not_there_is_told() {
    let Some((gpu, mut r, mut a)) = start("no such folder", [0; 768]) else {
        return;
    };
    let names = ["progs/none.mdl".to_owned(), "progs/none.spr".to_owned()];
    for _ in 0..3 {
        let map = "maps/none.bsp";
        a.begin(&mut r, map, &names, NewArt::default()).unwrap();
        assert!(a.loading());
    }
    let mut told = Vec::new();
    while a.busy() {
        told.extend(a.step(&mut r, true).err());
    }
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("maps/none.bsp"));
    assert!(a.map().is_empty() && !r.has_world());
    let mut scene = Scene::default();
    scene.entities.push(thing("progs/none.mdl", 1));
    assert!(a.resolve(&mut r, &scene, 0.0).is_empty());
    drop((r, a));
    gpu.settle().unwrap();
    assert_eq!(gpu.validation_messages(), 0);
}

/// `QWNEXT_GAME=folder cargo test -p qwrender -- --ignored`: with the PAKs of the game.
#[test]
#[ignore = "needs the files of the game"]
fn changes_maps_clothes_and_light() {
    let basedir = std::env::var("QWNEXT_GAME").unwrap();
    let palette = Vfs::new(&basedir, "qw").read("gfx/palette.lmp", false, 0);
    let palette = palette.unwrap()[..768].try_into().unwrap();
    let Some((gpu, mut r, mut a)) = start(&basedir, palette) else {
        return;
    };
    let names = ["progs/player.mdl", "progs/armor.mdl", "maps/b_bh25.bsp"].map(str::to_owned);
    for map in ["dm3", "dm6", "dm2", "e1m2", "dm3"] {
        let map = format!("maps/{map}.bsp");
        a.begin(&mut r, &map, &names, NewArt::default()).unwrap();
        for _ in 0..20 {
            a.step(&mut r, false).unwrap(); // left half way
        }
    }
    a.step(&mut r, true).unwrap();
    assert_eq!(a.map(), "maps/dm3.bsp");
    assert!(!a.loading() && a.world().is_some());

    let mut scene = Scene::default();
    scene.entities = vec![
        thing("progs/player.mdl", 1),
        SceneEntity {
            skinnum: 1,
            ..thing("progs/armor.mdl", 40)
        },
        thing("maps/b_bh25.bsp", 41),
        thing("progs/v_rock2.mdl", 0), // no map names it
        thing("progs/s_explod.spr", 42),
        thing("progs/not there.mdl", 43),
    ];
    scene.entities[0].slot = 0;
    a.resolve(&mut r, &scene, 1.0);
    a.step(&mut r, true).unwrap();
    for c in 0..20 {
        scene.entities[0].colors = color_pair(c, 1);
        let out = a.resolve(&mut r, &scene, 1.0);
        assert_eq!(out.len(), 5);
        assert!(out[0].skin.is_some() && out[1].skin.is_some());
    }
    assert_eq!(a.take_problems().len(), 1);

    // another set for the weapons alone, and back
    let mut other = NewArt::default();
    other.models.insert("v_rock2".into(), 1);
    assert!(a.wear(&other));
    assert_eq!(
        a.resolve(&mut r, &scene, 1.1).len(),
        5,
        "never an empty hand"
    );
    a.step(&mut r, true).unwrap();
    assert!(a.wear(&NewArt::default()));
    assert_eq!(a.resolve(&mut r, &scene, 1.2).len(), 5);
    assert!(!a.wear(&NewArt {
        world: 1,
        ..NewArt::default()
    }));

    let mut styles: [Vec<u8>; 64] = std::array::from_fn(|_| b"m".to_vec());
    a.animate(&styles, 1.0, false);
    assert!(a.relight().is_none(), "normal light");
    styles[0] = b"a".to_vec();
    a.animate(&styles, 1.0, false);
    assert!(a.relight().is_some() && a.relight().is_none());
    a.animate(&styles, 1.0, true);
    assert!(a.relight().unwrap().atlas.pixels.iter().all(|&p| p == 128));

    a.options = Options {
        simple_items: 16.0,
        ..a.options
    };
    a.resolve(&mut r, &scene, 2.0);
    a.step(&mut r, true).unwrap();
    a.resolve(&mut r, &scene, 2.0);
    // the same map again keeps its models
    let map = "maps/dm3.bsp";
    a.begin(&mut r, map, &names, NewArt::default()).unwrap();
    a.step(&mut r, true).unwrap();
    assert!(!a.loading() && a.take_problems().is_empty());
    drop((r, a));
    gpu.settle().unwrap();
    assert_eq!(gpu.waiting_to_go(), 0);
    assert_eq!(gpu.validation_messages(), 0);
}
