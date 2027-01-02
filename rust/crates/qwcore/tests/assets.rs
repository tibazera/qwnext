use qwcore::fs::{
    Vfs, any_case, client_map_checksum, inside_root, map_checksums, safe_relative_path, valid_bsp,
};
use qwcore::world::bsp::{
    WorldTexture, animated_texture, append_bsp_model, load_bsp_world, read_lit, sky_triangles,
    texture_anims,
};
use qwcore::world::lightmap::{build_lightmap_atlas, lightstyle_scale, update_lightmap_atlas};
use qwcore::world::mdl::{
    MDL_SPRITE_FLAG, drop_fullbright, load_md3, load_mdl, load_pcx_skin, load_spr_frames, mdl_pose,
    weld,
};
use std::fs;

fn build_bsp2_with_light(sky: bool) -> Vec<u8> {
    let mut buf = vec![0u8; 4 + 15 * 8];
    buf[..4].copy_from_slice(b"BSP2");
    let set_lump = |b: &mut [u8], idx: usize, ofs: u32, len: u32| {
        b[4 + idx * 8..8 + idx * 8].copy_from_slice(&ofs.to_le_bytes());
        b[8 + idx * 8..12 + idx * 8].copy_from_slice(&len.to_le_bytes());
    };
    // Lump 0: entities
    let ents = b"{\n\"classname\" \"worldspawn\"\n\"sky\" \"test_sky\"\n}\n\0";
    let e_ofs = buf.len() as u32;
    buf.extend_from_slice(ents);
    set_lump(&mut buf, 0, e_ofs, ents.len() as u32);
    // Lump 2: textures (1 miptex header, no pixels)
    let t_ofs = buf.len() as u32;
    buf.extend_from_slice(&1i32.to_le_bytes());
    buf.extend_from_slice(&8i32.to_le_bytes());
    let mut miptex = [0u8; 40];
    let tex_name = if sky { b"sky1" } else { b"wall" };
    miptex[..tex_name.len()].copy_from_slice(tex_name);
    miptex[16..20].copy_from_slice(&64u32.to_le_bytes());
    miptex[20..24].copy_from_slice(&64u32.to_le_bytes());
    buf.extend_from_slice(&miptex);
    let t_len = (buf.len() as u32) - t_ofs;
    set_lump(&mut buf, 2, t_ofs, t_len);
    // Lump 3: 4 vertices forming a 16x16 quad on z=0
    let v_ofs = buf.len() as u32;
    for p in [
        [0.0f32, 0.0, 0.0],
        [16.0, 0.0, 0.0],
        [16.0, 16.0, 0.0],
        [0.0, 16.0, 0.0],
    ] {
        for c in p {
            buf.extend_from_slice(&c.to_le_bytes());
        }
    }
    set_lump(&mut buf, 3, v_ofs, 48);
    // Lump 12: BSP2 edges (8 bytes each: u32, u32)
    let ed_ofs = buf.len() as u32;
    for [a, b] in [[0u32, 1], [1, 2], [2, 3], [3, 0]] {
        buf.extend_from_slice(&a.to_le_bytes());
        buf.extend_from_slice(&b.to_le_bytes());
    }
    set_lump(&mut buf, 12, ed_ofs, 32);
    // Lump 13: surfedges
    let se_ofs = buf.len() as u32;
    for se in [0i32, 1, 2, 3] {
        buf.extend_from_slice(&se.to_le_bytes());
    }
    set_lump(&mut buf, 13, se_ofs, 16);
    // Lump 6: texinfo
    let ti_ofs = buf.len() as u32;
    let mut ti = [0u8; 40];
    ti[0..4].copy_from_slice(&1.0f32.to_le_bytes());
    ti[20..24].copy_from_slice(&1.0f32.to_le_bytes());
    ti[32..36].copy_from_slice(&0i32.to_le_bytes());
    ti[36..40].copy_from_slice(&(if sky { 1u32 } else { 0u32 }).to_le_bytes());
    buf.extend_from_slice(&ti);
    set_lump(&mut buf, 6, ti_ofs, 40);
    // Lump 8: lighting (2x2 luxels = 4 bytes)
    let l_ofs = buf.len() as u32;
    buf.extend_from_slice(&[64, 128, 192, 255]);
    set_lump(&mut buf, 8, l_ofs, 4);
    // Lump 7: BSP2 face (28 bytes)
    let f_ofs = buf.len() as u32;
    let mut face = [0u8; 28];
    face[8..12].copy_from_slice(&0i32.to_le_bytes()); // first_edge
    face[12..16].copy_from_slice(&4i32.to_le_bytes()); // num_edges
    face[16..20].copy_from_slice(&0i32.to_le_bytes()); // texinfo
    face[20..24].copy_from_slice(&[0, 255, 255, 255]); // styles
    face[24..28].copy_from_slice(&(if sky { -1i32 } else { 0i32 }).to_le_bytes()); // lightofs
    buf.extend_from_slice(&face);
    set_lump(&mut buf, 7, f_ofs, 28);
    // Lump 14: model (64 bytes)
    let m_ofs = buf.len() as u32;
    let mut model = [0u8; 64];
    model[56..60].copy_from_slice(&0i32.to_le_bytes());
    model[60..64].copy_from_slice(&1i32.to_le_bytes());
    buf.extend_from_slice(&model);
    set_lump(&mut buf, 14, m_ofs, 64);
    buf
}

#[test]
fn bsp2_lit_lightmap_and_append_model() {
    let raw = build_bsp2_with_light(false);
    assert!(valid_bsp(&raw));
    assert!(map_checksums(&raw).is_some());
    assert_eq!(
        client_map_checksum("maps/dm6.bsp", 0x200c_8b5d),
        0x5208_da2b
    );

    let Some(mut world) = load_bsp_world(&raw) else {
        panic!("valid BSP2 failed to load");
    };
    assert_eq!(world.sky, "test_sky");
    assert_eq!(world.faces.len(), 1);
    assert_eq!(world.faces[0].lm_w, 2);
    assert_eq!(world.faces[0].lm_h, 2);

    // Reject wrong-size LIT, accept valid QLIT v1
    assert!(!read_lit(&mut world, b"QLIT\x01\x00\x00\x00"));
    let mut lit = Vec::from(&b"QLIT\x01\x00\x00\x00"[..]);
    lit.extend_from_slice(&[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]);
    assert!(read_lit(&mut world, &lit));
    assert_eq!(world.colors.len(), 12);

    // Append sky model
    let sky_raw = build_bsp2_with_light(true);
    let Some(sky_world) = load_bsp_world(&sky_raw) else {
        panic!("sky BSP2 failed to load");
    };
    assert_eq!(sky_triangles(&sky_world).len(), 2);
    let new_idx = append_bsp_model(&mut world, &sky_world);
    assert_eq!(new_idx, 1);
    assert_eq!(world.models.len(), 2);

    // Build and update lightmap atlas
    let mut scales = [1.0f32; 64];
    let mut atlas = build_lightmap_atlas(&mut world, &scales);
    assert_eq!(atlas.size, 256);
    assert_eq!(atlas.channels, 4);
    let old = scales;
    scales[0] = lightstyle_scale("a", 0.0);
    let (r0, r1) = update_lightmap_atlas(&mut atlas, &world, &scales, Some(&old));
    assert!(r0 < r1);
}

#[test]
fn texture_animations_alternate_and_switch() {
    let textures = vec![
        WorldTexture {
            name: "+0btn".into(),
            ..Default::default()
        },
        WorldTexture {
            name: "+1btn".into(),
            ..Default::default()
        },
        WorldTexture {
            name: "+abtn".into(),
            ..Default::default()
        },
        WorldTexture {
            name: "plain".into(),
            ..Default::default()
        },
    ];
    let anims = texture_anims(&textures);
    assert_eq!(animated_texture(&anims[0], 0, false, 0.0), 0);
    assert_eq!(animated_texture(&anims[0], 0, false, 0.2), 1);
    assert_eq!(animated_texture(&anims[0], 0, true, 0.0), 2);
    assert_eq!(animated_texture(&anims[3], 3, false, 1.0), 3);
}

#[test]
fn mdl_group_frame_weld_and_drop_fullbright() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"IDPO");
    buf.extend_from_slice(&6i32.to_le_bytes());
    // scale (1,1,1), translate (0,0,0)
    for v in [1.0f32, 1.0, 1.0, 0.0, 0.0, 0.0] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf.extend_from_slice(&[0u8; 16]); // radius + eye
    buf.extend_from_slice(&1i32.to_le_bytes()); // num_skins
    buf.extend_from_slice(&4i32.to_le_bytes()); // sw
    buf.extend_from_slice(&4i32.to_le_bytes()); // sh
    buf.extend_from_slice(&3i32.to_le_bytes()); // nv
    buf.extend_from_slice(&1i32.to_le_bytes()); // nt
    buf.extend_from_slice(&1i32.to_le_bytes()); // nf
    buf.extend_from_slice(&0i32.to_le_bytes()); // synctype
    buf.extend_from_slice(&8i32.to_le_bytes()); // flags = EF_ROTATE
    buf.extend_from_slice(&0i32.to_le_bytes()); // size
    // single skin (4x4, index 240 fullbright)
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&[240u8; 16]);
    // 3 st coords
    for (onseam, s, t) in [(0i32, 0i32, 0i32), (1, 1, 0), (0, 0, 2)] {
        buf.extend_from_slice(&onseam.to_le_bytes());
        buf.extend_from_slice(&s.to_le_bytes());
        buf.extend_from_slice(&t.to_le_bytes());
    }
    // 1 back-facing triangle (tests onseam shift)
    for v in [0i32, 0, 1, 2] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    // 1 group frame with 2 poses
    buf.extend_from_slice(&1i32.to_le_bytes());
    buf.extend_from_slice(&2i32.to_le_bytes());
    buf.extend_from_slice(&[0u8; 8]); // bboxmin/max
    buf.extend_from_slice(&0.5f32.to_le_bytes());
    buf.extend_from_slice(&1.0f32.to_le_bytes());
    for pose in 0..2u8 {
        buf.extend_from_slice(&[0u8; 24]); // bboxmin/max + name
        buf.extend_from_slice(&[0, 0, 0, 0, 10 + pose, 0, 0, 0, 0, 10, 0, 0]);
    }

    let Some(mut m) = load_mdl(&buf) else {
        panic!("valid MDL failed to load");
    };
    assert_eq!(m.flags, 8);
    assert_eq!(m.verts_per_pose, 3);
    assert_eq!(m.poses.len(), 6);
    // Back-face onseam vertex 1 shifted by sw/2 = 2
    assert!((m.poses[1].st[0] - 3.5).abs() < 1e-6);
    assert_eq!(mdl_pose(&m, 0, 0.2), 0);
    assert_eq!(mdl_pose(&m, 0, 0.7), 1);
    assert_eq!(mdl_pose(&m, 99, 0.1), 0);

    let mut welded = m.clone();
    weld(&mut welded);
    assert_eq!(welded.indices.len(), 3);

    drop_fullbright(&mut m);
    assert_eq!(m.verts_per_pose, 0);
}

#[test]
fn sprite_and_md3_validation() {
    let mut spr = Vec::new();
    spr.extend_from_slice(b"IDSP");
    spr.extend_from_slice(&1i32.to_le_bytes());
    spr.extend_from_slice(&[0u8; 16]); // type, radius, max w/h
    spr.extend_from_slice(&1i32.to_le_bytes()); // num_frames
    spr.extend_from_slice(&[0u8; 8]); // beam, synctype
    // single frame 2x2
    spr.extend_from_slice(&0i32.to_le_bytes());
    for v in [-1i32, 1, 2, 2] {
        spr.extend_from_slice(&v.to_le_bytes());
    }
    spr.extend_from_slice(&[1, 2, 3, 255]);
    let Some(frames) = load_spr_frames(&spr) else {
        panic!("valid sprite failed to load");
    };
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].flags, MDL_SPRITE_FLAG);
    assert_eq!(frames[0].skin, vec![1, 2, 3, 255]);

    // Truncated sprite rejected
    spr.pop();
    assert!(load_spr_frames(&spr).is_none());

    // Invalid MD3 rejected
    let mut md3 = vec![0u8; 108];
    md3[..4].copy_from_slice(b"IDP3");
    md3[4..8].copy_from_slice(&14i32.to_le_bytes()); // wrong version
    assert!(load_md3(&md3).is_none());
}

#[test]
fn pcx_stride_crop_and_pad() {
    let mut pcx = vec![0u8; 128];
    pcx[0] = 0x0a;
    pcx[2] = 1;
    pcx[3] = 8;
    pcx[65] = 1;
    pcx[8..10].copy_from_slice(&1u16.to_le_bytes()); // width = 2
    pcx[10..12].copy_from_slice(&0u16.to_le_bytes()); // height = 1
    pcx[66..68].copy_from_slice(&4u16.to_le_bytes()); // stride = 4 (2 bytes padding)
    pcx.extend_from_slice(&[0xc4, 9]);
    assert_eq!(load_pcx_skin(&pcx, 3, 2), Some(vec![9, 9, 0, 0, 0, 0]));
    // Non-8-bit rejected
    pcx[3] = 4;
    assert_eq!(load_pcx_skin(&pcx, 3, 2), None);
}

#[test]
fn vfs_containment_and_any_case() {
    let root = std::env::temp_dir().join(format!("qwnext_stage04_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let _ = fs::create_dir_all(root.join("Id1"));
    let _ = fs::write(root.join("Id1").join("FILE.TXT"), b"hello");

    assert!(safe_relative_path("maps/e1m1.bsp"));
    assert!(!safe_relative_path("..\\secret"));
    assert!(inside_root(&root, &root.join("Id1").join("FILE.TXT")));
    assert!(!inside_root(&root, &root.join("..").join("outside.txt")));
    assert_eq!(
        any_case(&root, "id1")
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase),
        Some("id1".to_string())
    );

    let vfs = Vfs::new(&root, "");
    assert!(vfs.read("../outside.txt", false, 0).is_none());
    assert!(vfs.read("invalid\0name", false, 0).is_none());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn art_release_and_legacy_paths() {
    use qwcore::fs::{ART_PACKS, utf8_path};
    let pack = &ART_PACKS[2];
    assert_eq!(
        (pack.name, pack.size),
        ("qwnext-complementos-r1.zip", 868_330_197)
    );
    assert_eq!(
        pack.sha256,
        "0fd39f453b9a7c56a793797d296fc4652ffa5bb3b9f8276a65019e8c0c41f110"
    );
    assert_eq!(utf8_path(b"caf\xc3\xa9"), std::path::Path::new("caf\u{e9}"));
    #[cfg(windows)]
    assert_eq!(utf8_path(b"caf\xe9"), std::path::Path::new("caf\u{e9}"));
    #[cfg(unix)]
    assert_eq!(
        utf8_path(b"caf\xe9").as_os_str().as_encoded_bytes(),
        b"caf\xe9"
    );
}
#[test]
fn bsp2_sight_validates_children_and_decodes_leaf_bits() {
    use qwcore::world::bsp::Sight;
    let mut b = vec![0; 124];
    b[..4].copy_from_slice(b"BSP2");
    let mut lump = |i: usize, words: &[i32]| {
        let at = b.len() as u32;
        b[4 + i * 8..8 + i * 8].copy_from_slice(&at.to_le_bytes());
        b[8 + i * 8..12 + i * 8].copy_from_slice(&(words.len() as u32 * 4).to_le_bytes());
        b.extend(words.iter().flat_map(|n| n.to_le_bytes()));
    };
    lump(1, &[0x3f800000, 0, 0, 0, 0]);
    lump(4, &[0x0201]);
    lump(5, &[0, -2, -3, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut leaves = [0; 33];
    leaves[1] = -1;
    leaves[23] = 1;
    lump(10, &leaves);
    let mut s = Sight::load(&b).unwrap();
    let (left, right, half) = ([-100., 0., 0.], [100., 0., 0.], [50.; 3]);
    assert!(s.sees(left, half));
    s.look(right);
    assert!(s.sees(right, half) && !s.sees(left, half) && s.sees(left, [150., 50., 50.]));
    s.look(left);
    assert!(!s.sees(right, half) && s.sees(left, half));
    b[144..148].fill(0);
    let mut bad = Sight::load(&b).unwrap();
    bad.look(right);
    assert!(bad.sees(left, half));
    b[145] = 1;
    let mut zeros = Sight::load(&b).unwrap();
    zeros.look(right);
    assert!(!zeros.sees(right, half));
    b[152..156].fill(0);
    assert!(Sight::load(&b).is_none());
    assert!(Sight::load(&b[..123]).is_none());
}
#[test]
fn translating_an_open_mesh_preserves_normals() {
    use qwcore::world::mdl::{MdlModel, MdlVertex};
    let normal = |z| {
        let mut m = MdlModel {
            verts_per_pose: 3,
            poses: [[0., 0., z], [1., 0., z], [0., 1., z]]
                .map(|pos| MdlVertex {
                    pos,
                    ..MdlVertex::default()
                })
                .to_vec(),
            ..MdlModel::default()
        };
        weld(&mut m);
        m.poses[0].normal
    };
    assert_eq!(normal(-12.), normal(12.));
}

/// The player may link a folder inside their own ones; a mod's folder, whose name a server sends, may not lead outside.
#[test]
fn vfs_follows_the_links_of_the_player() {
    let top = std::env::temp_dir().join(format!("qwnext_links_{}", std::process::id()));
    let _ = fs::remove_dir_all(&top);
    let link = |to: &std::path::Path, at: &std::path::Path| {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([at, to])
                .output()
                .unwrap();
            assert!(made.status.success());
        }
    };
    let (base, outside) = (top.join("game"), top.join("outside"));
    for d in ["qwnext", "mod"].map(|d| base.join(d)) {
        fs::create_dir_all(d).unwrap();
    }
    fs::create_dir_all(outside.join("deep")).unwrap();
    fs::write(outside.join("own.txt"), b"hello").unwrap();
    fs::write(outside.join("secret.txt"), b"no").unwrap();
    link(&outside, &base.join("qwnext").join("textures"));
    link(&outside, &base.join("mod").join("leak"));

    let vfs = Vfs::new(&base, "mod");
    let read = vfs.read("textures/own.txt", true, 0);
    assert_eq!(read.as_deref(), Some(&b"hello"[..]));
    assert_eq!(vfs.folders("textures", false), ["deep"]);
    assert_eq!(vfs.read("leak/secret.txt", true, 0), None);
    assert!(vfs.folders("leak", true).is_empty());
    for l in ["qwnext/textures", "mod/leak"].map(|l| base.join(l)) {
        #[cfg(unix)]
        fs::remove_file(l).unwrap();
        #[cfg(windows)]
        fs::remove_dir(l).unwrap();
    }
    let _ = fs::remove_dir_all(&top);
}
