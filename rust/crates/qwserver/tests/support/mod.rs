#[path = "../../../qwcore/tests/boxes/mod.rs"]
mod boxes;

fn put(b: &mut [u8], at: usize, n: i32) {
    b[at..at + 4].copy_from_slice(&n.to_le_bytes())
}
pub fn program() -> Vec<u8> {
    let mut b = vec![0; 60];
    put(&mut b, 0, 6);
    let mut text = vec![0];
    let mut name = |s: &str| {
        let i = text.len() as i32;
        text.extend(s.as_bytes());
        text.push(0);
        i
    };
    let mut gl = vec![0; 512];
    put(&mut gl, 4 * 90, 2);
    put(&mut gl, 4 * 91, name("progs/player.mdl"));
    let mut code = vec![0; 8];
    for op in [[31u16, 91, 4, 0], [52, 90, 0, 0], [0; 4]] {
        for x in op {
            code.extend(x.to_le_bytes())
        }
    }
    // PutClientInServer sets the physics fields and calls setsize and setorigin.
    for (j, (field, value)) in [(3, 3f32), (4, 3.), (2, 3.), (45, 100.)]
        .into_iter()
        .enumerate()
    {
        let at = 92 + j * 2;
        put(&mut gl, 4 * at, field);
        put(&mut gl, 4 * (at + 1), value.to_bits() as i32);
        for op in [[30u16, 31, at as u16, 110], [37, at as u16 + 1, 110, 0]] {
            for x in op {
                code.extend(x.to_le_bytes())
            }
        }
    }
    for (j, x) in [-16f32, -16., -24., 16., 16., 32., 0., 0., 24.]
        .into_iter()
        .enumerate()
    {
        put(&mut gl, 4 * (100 + j), x.to_bits() as i32)
    }
    put(&mut gl, 4 * 111, 8);
    put(&mut gl, 4 * 112, 4);
    for op in [
        [31u16, 31, 4, 0],
        [32, 100, 7, 0],
        [32, 103, 10, 0],
        [54, 111, 0, 0],
        [32, 106, 7, 0],
        [53, 112, 0, 0],
        [0; 4],
    ] {
        for x in op {
            code.extend(x.to_le_bytes())
        }
    }
    let callback = (code.len() / 8) as i32;
    for op in [[31u16, 31, 113, 0], [31, 32, 114, 0], [0; 4]] {
        for x in op {
            code.extend(x.to_le_bytes())
        }
    }
    let mut funcs = vec![0; 36];
    for (s, pc) in [
        ("worldspawn", 1),
        ("precache_model", -20),
        ("test", 3),
        ("setorigin", -2),
        ("traceline", -16),
        ("lightstyle", -35),
        ("PutClientInServer", 4),
        ("setsize", -4),
        ("record", callback),
    ] {
        let mut f = [0; 36];
        put(&mut f, 0, pc);
        put(&mut f, 16, name(s));
        funcs.extend(f)
    }
    let mut defs = |keys: &str, mut n: i32| {
        let mut d = vec![];
        for key in keys.split_whitespace() {
            let (t, s) = key.split_at(1);
            let ty = match t {
                "s" => 1,
                "v" => 3,
                "e" => 4,
                "n" => 6,
                _ => 2,
            };
            d.extend([ty, 0, n as u8, 0]);
            d.extend(name(s).to_le_bytes());
            n += if ty == 3 { 3 } else { 1 }
        }
        d
    };
    let gd = defs(
        "smapname ftime fframetime eself eother ev_trace etrace_ent vtrace_endpos ftrace_fraction vtrace_plane_normal ftrace_allsolid ftrace_startsolid ftrace_inopen ftrace_inwater ftrace_plane_dist",
        28,
    );
    let fd = defs(
        "sclassname smodel fmodelindex fsolid fmovetype vorigin vangles fframe fskin feffects fcolormap fspawnflags vmins vmaxs vsize vvelocity vavelocity fflags fnextthink nthink ntouch egroundentity eowner fltime vabsmin vabsmax fgravity fhealth vview_ofs vv_angle fbutton0 fbutton2 fimpulse fwaterlevel fwatertype snetname",
        0,
    );
    put(&mut b, 56, 96);
    for (i, (data, width)) in [(code, 8), (gd, 8), (fd, 8), (funcs, 36), (text, 1), (gl, 4)]
        .into_iter()
        .enumerate()
    {
        let off = b.len() as i32;
        put(&mut b, 8 + i * 8, off);
        put(&mut b, 12 + i * 8, data.len() as i32 / width);
        b.extend(data)
    }
    b
}
pub fn map() -> Vec<u8> {
    let mut b = boxes::box_map(b"BSP2");
    let s = br#"{"classname" "worldspawn"} {"classname" "test" "origin" "16 0 64" "angle" "90"}"#;
    let off = b.len() as i32;
    put(&mut b, 4, off);
    put(&mut b, 8, s.len() as i32);
    b.extend(s);
    b
}
