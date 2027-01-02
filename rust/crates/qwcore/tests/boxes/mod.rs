//! The map of boxes of `tests/test_main.cpp`.

/// Floor at z 0, a 16-unit step at x 128, a wall at x 512. Model 1 is a lift: 160 wide, its top at its origin.
pub fn box_map(magic: &[u8; 4]) -> Vec<u8> {
    let (wide, node_rest, leaf_rest) = match magic {
        b"BSP2" => (true, 32, 40),
        b"2PSB" => (true, 20, 28),
        _ => (false, 16, 24),
    };
    let mut planes: Vec<u8> = Vec::new();
    let mut branch = |axis: usize, dist: f32, front: i32, back: i32, rest: usize| {
        let number = (planes.len() / 20) as i32;
        for k in 0..3 {
            planes.extend(f32::from(u8::from(k == axis)).to_le_bytes());
        }
        planes.extend(dist.to_le_bytes());
        planes.extend((axis as i32).to_le_bytes());
        let mut b = number.to_le_bytes().to_vec();
        for child in [front, back] {
            if wide {
                b.extend(child.to_le_bytes());
            } else {
                b.extend((child as i16).to_le_bytes());
            }
        }
        b.resize(b.len() + rest, 0);
        b
    };
    let mut nodes = Vec::new();
    for (axis, dist, front, back) in [
        (0, 512.0, -1, 1),
        (0, 128.0, 2, 3),
        (2, 16.0, -2, -1),
        (2, 0.0, -2, -1),
    ] {
        nodes.extend(branch(axis, dist, front, back, node_rest));
    }
    let mut clips = Vec::new();
    for (axis, dist, front, back) in [
        (0, 496.0, -2, 1),
        (0, 112.0, 2, 3),
        (2, 40.0, -1, -2),
        (2, 24.0, -1, -2),
    ] {
        clips.extend(branch(axis, dist, front, back, 0));
    }
    let (lo, hi) = ([-80.0f32, -80.0, -8.0], [80.0f32, 80.0, 0.0]);
    for k in 0..3 {
        let at = k as i32 * 2;
        let (down, up) = ([16.0, 16.0, 32.0][k], [16.0, 16.0, 24.0][k]);
        nodes.extend(branch(k, hi[k], -2, 5 + at, node_rest));
        nodes.extend(branch(
            k,
            lo[k],
            if k < 2 { 6 + at } else { -1 },
            -2,
            node_rest,
        ));
        clips.extend(branch(k, hi[k] + up, -1, 5 + at, 0));
        clips.extend(branch(
            k,
            lo[k] - down,
            if k < 2 { 6 + at } else { -2 },
            -1,
            0,
        ));
    }
    let mut leaves = (-2i32).to_le_bytes().to_vec(); // leaf 0 (child -1) solid, leaf 1 (child -2) empty
    leaves.resize(leaves.len() + leaf_rest, 0);
    leaves.extend((-1i32).to_le_bytes());
    leaves.resize(leaves.len() + leaf_rest - 4, 0);
    leaves.extend([10, 20, 30, 40]);
    let mut models = Vec::new();
    for (head, mins, maxs) in [(0i32, [0.0; 3], [0.0; 3]), (4, lo, hi)] {
        for v in mins.into_iter().chain(maxs).chain([0.0; 3]) {
            models.extend(v.to_le_bytes());
        }
        for v in [head, head, -1, -1, 0, 0, 0] {
            models.extend(v.to_le_bytes());
        }
    }
    let mut lumps = vec![Vec::new(); 15];
    (lumps[1], lumps[5], lumps[9], lumps[10], lumps[14]) = (planes, nodes, clips, leaves, models);
    let mut out = magic.to_vec();
    let mut at = 124;
    for l in &lumps {
        out.extend((at as i32).to_le_bytes());
        out.extend((l.len() as i32).to_le_bytes());
        at += l.len();
    }
    out.extend(lumps.concat());
    out
}
