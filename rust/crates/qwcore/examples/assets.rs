//! Synthetic asset corpus runner matching `tools/compat/assets.cpp` for differential checks.

use qwcore::fs::{client_map_checksum, map_checksums, safe_relative_path, valid_bsp};
use qwcore::world::bsp::load_bsp_world;
use qwcore::world::lightmap::{build_lightmap_atlas, lightstyle_scale};
use qwcore::world::mdl::{load_mdl, load_pcx_skin, load_spr_frames};

fn make_bsp2() -> Vec<u8> {
    let mut b = vec![0u8; 4 + 15 * 8];
    b[..4].copy_from_slice(b"BSP2");
    let set_lump = |buf: &mut [u8], idx: usize, ofs: u32, len: u32| {
        buf[4 + idx * 8..8 + idx * 8].copy_from_slice(&ofs.to_le_bytes());
        buf[8 + idx * 8..12 + idx * 8].copy_from_slice(&len.to_le_bytes());
    };
    let ents = b"{\n\"classname\" \"worldspawn\"\n\"sky\" \"test_sky\"\n}\n\0";
    let e_ofs = b.len() as u32;
    b.extend_from_slice(ents);
    set_lump(&mut b, 0, e_ofs, ents.len() as u32);

    let t_ofs = b.len() as u32;
    b.extend_from_slice(&1i32.to_le_bytes());
    b.extend_from_slice(&8i32.to_le_bytes());
    let mut mt = [0u8; 40];
    mt[..4].copy_from_slice(b"wall");
    mt[16] = 64;
    mt[20] = 64;
    b.extend_from_slice(&mt);
    let t_len = b.len() as u32 - t_ofs;
    set_lump(&mut b, 2, t_ofs, t_len);

    let v_ofs = b.len() as u32;
    for p in [
        [0.0f32, 0.0, 0.0],
        [16.0, 0.0, 0.0],
        [16.0, 16.0, 0.0],
        [0.0, 16.0, 0.0],
    ] {
        for c in p {
            b.extend_from_slice(&c.to_le_bytes());
        }
    }
    set_lump(&mut b, 3, v_ofs, 48);

    let ed_ofs = b.len() as u32;
    for [a, c] in [[0u32, 1], [1, 2], [2, 3], [3, 0]] {
        b.extend_from_slice(&a.to_le_bytes());
        b.extend_from_slice(&c.to_le_bytes());
    }
    set_lump(&mut b, 12, ed_ofs, 32);

    let se_ofs = b.len() as u32;
    for i in 0i32..4 {
        b.extend_from_slice(&i.to_le_bytes());
    }
    set_lump(&mut b, 13, se_ofs, 16);

    let ti_ofs = b.len() as u32;
    let mut ti = [0u8; 40];
    ti[0..4].copy_from_slice(&1.0f32.to_le_bytes());
    ti[20..24].copy_from_slice(&1.0f32.to_le_bytes());
    b.extend_from_slice(&ti);
    set_lump(&mut b, 6, ti_ofs, 40);

    let l_ofs = b.len() as u32;
    b.extend_from_slice(&[64, 128, 192, 255]);
    set_lump(&mut b, 8, l_ofs, 4);

    let f_ofs = b.len() as u32;
    let mut f = [0u8; 28];
    f[12..16].copy_from_slice(&4i32.to_le_bytes());
    f[20..24].copy_from_slice(&[0, 255, 255, 255]);
    b.extend_from_slice(&f);
    set_lump(&mut b, 7, f_ofs, 28);

    let m_ofs = b.len() as u32;
    let mut m = [0u8; 64];
    m[60..64].copy_from_slice(&1i32.to_le_bytes());
    b.extend_from_slice(&m);
    set_lump(&mut b, 14, m_ofs, 64);
    b
}

fn make_mdl() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"IDPO");
    b.extend_from_slice(&6i32.to_le_bytes());
    for v in [1.0f32, 1.0, 1.0, 0.0, 0.0, 0.0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&[0u8; 16]);
    for v in [1i32, 4, 4, 3, 1, 1, 0, 8, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&0i32.to_le_bytes());
    b.extend_from_slice(&[12u8; 16]);
    for st in [[0i32, 0, 0], [1, 1, 0], [0, 0, 2]] {
        for v in st {
            b.extend_from_slice(&v.to_le_bytes());
        }
    }
    for v in [0i32, 0, 1, 2] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&0i32.to_le_bytes());
    b.extend_from_slice(&[0u8; 24]);
    b.extend_from_slice(&[0, 0, 0, 0, 10, 0, 0, 0, 0, 10, 0, 0]);
    b
}

fn main() {
    let paths = [
        "maps/dm6.bsp",
        "id1/pak0.pak",
        "",
        "/etc/passwd",
        "a\\b",
        "C:/maps/dm6.bsp",
        "../dm6.bsp",
        "maps/../dm6.bsp",
        "./dm6.bsp",
        "maps//dm6.bsp",
    ];
    for p in paths {
        println!(
            "safe_path\t{}\t{}",
            if p.is_empty() { "-" } else { p },
            u8::from(safe_relative_path(p))
        );
    }

    let bsp = make_bsp2();
    println!("valid_bsp\tbsp2\t{}", u8::from(valid_bsp(&bsp)));
    let cs = map_checksums(&bsp).unwrap_or_default();
    println!("map_checksums\tbsp2\t{}\t{}", cs.checksum, cs.checksum2);
    println!(
        "client_checksum\tdm6_gpl\t{}",
        client_map_checksum("maps/dm6.bsp", 0x200c_8b5d)
    );
    println!(
        "client_checksum\tdm3_custom\t{}",
        client_map_checksum("maps/dm3.bsp", 42)
    );

    if let Some(mut w) = load_bsp_world(&bsp) {
        println!(
            "bsp_load\tbsp2\t1\t{}\t{}\t{}\t{}\t{}",
            w.models.len(),
            w.faces.len(),
            w.vertices.len(),
            w.indices.len(),
            w.sky
        );
        let scales = [1.0f32; 64];
        let atlas = build_lightmap_atlas(&mut w, &scales);
        println!(
            "lightmap\tbsp2\t{}\t{}\t{}\t{}",
            atlas.size, atlas.channels, atlas.pixels[0], atlas.pixels[1]
        );
    } else {
        println!("bsp_load\tbsp2\t0\t0\t0\t0\t0\t-");
    }

    let mut bsp30 = vec![0u8; 4 + 15 * 8 + 64];
    bsp30[0] = 30;
    println!(
        "bsp_load\tbsp30\t{}",
        u8::from(load_bsp_world(&bsp30).is_some())
    );

    if let Some(mdl) = load_mdl(&make_mdl()) {
        println!(
            "mdl_load\tbasic\t1\t{}\t{}\t{}",
            mdl.flags,
            mdl.verts_per_pose,
            mdl.poses.len()
        );
        println!(
            "mdl_st1\tbasic\t{:.2}\t{:.2}",
            mdl.poses[1].st[0], mdl.poses[1].st[1]
        );
    } else {
        println!("mdl_load\tbasic\t0\t0\t0\t0");
    }

    let mut spr = Vec::new();
    spr.extend_from_slice(b"IDSP");
    spr.extend_from_slice(&1i32.to_le_bytes());
    spr.extend_from_slice(&[0u8; 16]);
    spr.extend_from_slice(&1i32.to_le_bytes());
    spr.extend_from_slice(&[0u8; 8]);
    for v in [0i32, -1, 1, 2, 2] {
        spr.extend_from_slice(&v.to_le_bytes());
    }
    spr.extend_from_slice(&[1, 2, 3, 255]);
    if let Some(sp) = load_spr_frames(&spr) {
        println!("spr_load\tbasic\t{}\t{}", sp.len(), sp[0].flags);
    } else {
        println!("spr_load\tbasic\t0\t0");
    }

    let mut pcx = vec![0u8; 128];
    pcx[0] = 0x0a;
    pcx[2] = 1;
    pcx[3] = 8;
    pcx[65] = 1;
    pcx[8] = 1;
    pcx[10] = 0;
    pcx[66] = 4;
    pcx.extend_from_slice(&[0xc4, 9]);
    if let Some(skin) = load_pcx_skin(&pcx, 3, 2) {
        print!("pcx_load\tstride\t1");
        for c in skin {
            print!("\t{c}");
        }
        println!();
    } else {
        println!("pcx_load\tstride\t0");
    }

    println!("lightstyle\tm\t{:.4}", lightstyle_scale("m", 0.0));
    println!("lightstyle\ta\t{:.4}", lightstyle_scale("a", 0.0));
    println!("lightstyle\tam\t{:.4}", lightstyle_scale("am", 0.1));
}
