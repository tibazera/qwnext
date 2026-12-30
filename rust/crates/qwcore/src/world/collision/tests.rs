use super::*;

/// A room with its floor at 0, a step 16 high from x 128 on and a wall at x 512. Model 1 is a slab 160 wide and 8 high,
/// its top at 0. `format`: the first bytes of the file.
pub(crate) fn box_map(format: &[u8; 4]) -> Vec<u8> {
    let wide = format[0] != 29;
    let node_extra = match format {
        b"BSP2" => 32,
        b"2PSB" => 20,
        _ => 16,
    };
    let mut planes = Vec::new();
    let mut count = 0_i32;
    let mut node = |out: &mut Vec<u8>, axis: usize, dist: f32, children: [i32; 2], extra| {
        let normal = [0, 1, 2].map(|k| if k == axis { 1.0_f32 } else { 0.0 });
        planes.extend(normal.iter().chain([&dist]).flat_map(|v| v.to_le_bytes()));
        planes.extend((axis as i32).to_le_bytes());
        out.extend(count.to_le_bytes());
        count += 1;
        for c in children {
            let bytes = c.to_le_bytes();
            out.extend(&bytes[..if wide { 4 } else { 2 }]);
        }
        out.resize(out.len() + extra, 0);
    };
    let (mut nodes, mut clips) = (Vec::new(), Vec::new());
    // leaf 0 (child -1) is solid, leaf 1 (child -2) empty
    for (axis, dist, children) in [
        (0, 512.0, [-1, 1]),
        (0, 128.0, [2, 3]),
        (2, 16.0, [-2, -1]),
        (2, 0.0, [-2, -1]),
    ] {
        node(&mut nodes, axis, dist, children, node_extra);
    }
    // the player's box is 16 wide each way, 24 down and 32 up
    for (axis, dist, children) in [
        (0, 496.0, [-2, 1]),
        (0, 112.0, [2, 3]),
        (2, 40.0, [-1, -2]),
        (2, 24.0, [-1, -2]),
    ] {
        node(&mut clips, axis, dist, children, 0);
    }
    let (low, high) = ([-80.0, -80.0, -8.0_f32], [80.0, 80.0, 0.0_f32]);
    for k in 0..3 {
        let next = 4 + k as i32 * 2;
        let last = k == 2;
        node(&mut nodes, k, high[k], [-2, next + 1], node_extra);
        node(
            &mut nodes,
            k,
            low[k],
            [if last { -1 } else { next + 2 }, -2],
            node_extra,
        );
        node(&mut clips, k, high[k] - PLAYER_MINS[k], [-1, next + 1], 0);
        node(
            &mut clips,
            k,
            low[k] - PLAYER_MAXS[k],
            [if last { -2 } else { next + 2 }, -1],
            0,
        );
    }
    let leaf = if wide { node_extra + 12 } else { 28 };
    let mut leafs = vec![0; leaf * 2];
    leafs[..4].copy_from_slice(&SOLID.to_le_bytes());
    leafs[leaf..leaf + 4].copy_from_slice(&EMPTY.to_le_bytes());
    leafs[leaf * 2 - 4..].copy_from_slice(&[10, 20, 30, 40]);
    let mut models = Vec::new();
    for (head, box_) in [(0, [[0.0; 3]; 2]), (4, [low, high])] {
        models.extend(box_.as_flattened().iter().flat_map(|v| v.to_le_bytes()));
        models.resize(models.len() + 12, 0);
        models.extend(
            [head, head, -1, -1, 0, 0, 0_i32]
                .iter()
                .flat_map(|v| v.to_le_bytes()),
        );
    }
    let mut lumps = [const { Vec::new() }; LUMPS];
    lumps[PLANES] = planes;
    lumps[NODES] = nodes;
    lumps[CLIPNODES] = clips;
    lumps[LEAFS] = leafs;
    lumps[MODELS] = models;
    let mut file = format.to_vec();
    let mut at = 4 + LUMPS as u32 * 8;
    for lump in &lumps {
        file.extend([at, lump.len() as u32].iter().flat_map(|v| v.to_le_bytes()));
        at += lump.len() as u32;
    }
    file.extend(lumps.concat());
    file
}

const QUAKE: &[u8; 4] = &[29, 0, 0, 0];

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.1
}

#[test]
fn boxes_and_lines_in_every_format() {
    for format in [QUAKE, b"BSP2", b"2PSB"] {
        let map = Collision::load(&box_map(format)).unwrap();
        assert_eq!(map.models(), 2);
        assert_eq!(
            map.bounds(1),
            Some([[-80.0, -80.0, -8.0], [80.0, 80.0, 0.0]])
        );
        let (top, bottom) = ([0.0, 0.0, 200.0], [0.0, 0.0, -200.0]);
        assert_eq!(map.ambient(top), [10, 20, 30, 40]);
        assert_eq!(map.ambient(bottom), [0; 4]);
        let world = [Physent::WORLD];
        assert!(close(map.trace_line(&world, top, bottom).endpos[2], 0.0));
        assert!(close(map.trace(&world, top, bottom).endpos[2], 24.0));

        let lift = [
            Physent::WORLD,
            Physent {
                shape: Shape::Model(1),
                origin: [0.0, 0.0, 64.0],
            },
        ];
        let line = map.trace_line(&lift, top, bottom);
        assert!(close(line.endpos[2], 64.0) && line.ent == Some(1));
        assert!(close(map.trace(&lift, top, bottom).endpos[2], 88.0));
        assert_eq!(map.point_contents(&lift, [0.0, 0.0, 60.0]), SOLID);
        assert_eq!(map.world_contents([0.0, 0.0, 60.0]), EMPTY);
    }
}

#[test]
fn players_stop_players_and_not_lines() {
    let map = Collision::load(&box_map(QUAKE)).unwrap();
    let player = [
        Physent::WORLD,
        Physent {
            shape: Shape::Player,
            origin: [100.0, 0.0, 24.5],
        },
    ];
    let (left, right) = ([0.0, 0.0, 24.5], [105.0, 0.0, 24.5]);
    let t = map.trace(&player, left, right); // two boxes 32 wide touch 32 apart
    assert!(close(t.endpos[0], 68.0) && t.ent == Some(1));
    assert_eq!(map.trace_line(&player, left, right).fraction, 1.0);
    assert!(map.fits(&player, left) && !map.fits(&player, right));
}

fn lump_at(file: &[u8], lump: usize) -> usize {
    u32_at(file, 4 + lump * 8) as usize
}

#[test]
fn a_tree_without_end_is_refused() {
    let mut file = box_map(QUAKE);
    let clips = lump_at(&file, CLIPNODES);
    file[clips + 4..clips + 6].fill(0); // leads to itself
    assert_eq!(Collision::load(&file).unwrap_err(), BadMap::Endless);
}

#[test]
fn an_axis_that_is_none_is_not_an_index() {
    let mut file = box_map(QUAKE);
    let planes = lump_at(&file, PLANES);
    for i in 0..4 {
        let at = planes + i * 20 + 16;
        file[at..at + 4].copy_from_slice(&(-100_000_000_i32).to_le_bytes());
    }
    let map = Collision::load(&file).unwrap();
    let t = map.trace_line(&[Physent::WORLD], [0.0, 0.0, 200.0], [0.0, 0.0, -200.0]);
    assert!(close(t.endpos[2], 0.0));
}

#[test]
fn cut_and_changed_maps() {
    let file = box_map(QUAKE);
    for end in 0..file.len() {
        assert!(Collision::load(&file[..end]).is_err());
    }
    for at in 0..file.len() {
        for value in [0x7f, 0x80, 0xff] {
            let mut file = file.clone();
            file[at] = value;
            if let Ok(map) = Collision::load(&file) {
                map.trace(&[Physent::WORLD], [0.0, 0.0, 200.0], [600.0, 9.0, -200.0]);
            }
        }
    }
}
