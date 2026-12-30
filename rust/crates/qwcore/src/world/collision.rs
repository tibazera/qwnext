//! The clipping hulls of a map: hull 0 for points, made of the nodes and leafs, and hull 1 for the player's box.
//! Follows MVDSV's `cmodel.c` and `pmovetst.c` (id Software, with ZQuake's changes, GPLv2+).

use super::lumps::*;
use super::{BadMap, Vec3, dot, least, most};

pub const EMPTY: i32 = -1;
pub const SOLID: i32 = -2;
pub const WATER: i32 = -3;
pub const SLIME: i32 = -4;
pub const LAVA: i32 = -5;
/// The last of the contents that a compiler writes (the currents).
const LAST_CONTENTS: i32 = -14;

pub const PLAYER_MINS: Vec3 = [-16.0, -16.0, -24.0];
pub const PLAYER_MAXS: Vec3 = [16.0, 16.0, 32.0];

const DIST_EPSILON: f32 = 0.03125;
/// No player touches a model from farther than this.
const REACH: f32 = 34.0;
/// How deep a tree may be; each step of the way down may take a call.
const MAX_DEPTH: usize = 2048;
/// No real map gets near this many leaves in one trace; one made to hang the client does.
const MAX_LEAVES: u32 = 1 << 16;

#[derive(Clone, Copy, Debug)]
struct Plane {
    normal: Vec3,
    dist: f32,
    /// The normal is this axis.
    axis: Option<usize>,
}

impl Plane {
    fn distance(&self, p: Vec3) -> f32 {
        self.axis.map_or_else(|| dot(self.normal, p), |k| p[k]) - self.dist
    }
}

#[derive(Clone, Copy, Debug)]
struct Node {
    plane: usize,
    /// In front of the plane and behind it: a node, or below 0 contents.
    children: [i32; 2],
}

#[derive(Clone, Debug)]
struct Hull {
    nodes: Vec<Node>,
    /// Of each model; contents when the model has no hull.
    heads: Vec<i32>,
    /// Of another player.
    player: i32,
}

/// What a move may run into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A model of the map; 0 is the world. Doors and lifts are the others.
    Model(usize),
    /// Another player. Stops players, not lines.
    Player,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Physent {
    pub shape: Shape,
    pub origin: Vec3,
}

impl Physent {
    pub const WORLD: Physent = Physent {
        shape: Shape::Model(0),
        origin: [0.0; 3],
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub allsolid: bool,
    pub startsolid: bool,
    /// How much of the way was free.
    pub fraction: f32,
    pub endpos: Vec3,
    pub normal: Vec3,
    /// Which of the physents stopped the move.
    pub ent: Option<usize>,
}

impl Default for Trace {
    fn default() -> Self {
        Trace {
            allsolid: false,
            startsolid: false,
            fraction: 1.0,
            endpos: [0.0; 3],
            normal: [0.0; 3],
            ent: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Collision {
    planes: Vec<Plane>,
    points: Hull,
    boxes: Hull,
    /// Of the leafs behind each node of `points`.
    ambient: Vec<[[u8; 4]; 2]>,
    /// Of each model, grown by [`REACH`].
    bounds: Vec<[Vec3; 2]>,
}

#[derive(PartialEq, Eq)]
enum Hit {
    Empty,
    Solid,
    /// The way from open space into solid was found.
    Blocked,
}

struct Walk<'a> {
    planes: &'a [Plane],
    nodes: &'a [Node],
    trace: Trace,
    leaves: u32,
    /// Some of the line was out of solid.
    open: bool,
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A child of a node: up to 65535 nodes fit in 16 bits, so a number past the last one is a negative.
fn child(record: &[u8], side: usize, wide: bool, count: usize) -> i32 {
    if wide {
        return i32_at(record, 4 + side * 4);
    }
    let n = u16_at(record, 4 + side * 2);
    if usize::from(n) >= count {
        i32::from(n) - 0x10000
    } else {
        n.into()
    }
}

fn read_node(record: &[u8], wide: bool, count: usize, planes: &[Plane]) -> Result<Node, BadMap> {
    let plane = usize::try_from(i32_at(record, 0)).ok();
    let node = Node {
        plane: plane
            .filter(|&p| p < planes.len())
            .ok_or(BadMap::OutOfRange("plane"))?,
        children: [0, 1].map(|side| child(record, side, wide, count)),
    };
    let inside = |c: i32| usize::try_from(c).is_ok_and(|c| c < count);
    if node.children.iter().any(|&c| c >= 0 && !inside(c)) {
        return Err(BadMap::OutOfRange("node"));
    }
    Ok(node)
}

/// Whether every way down from any node ends, and soon.
fn ends(nodes: &[Node]) -> bool {
    let children = |i: usize| {
        let sides = nodes[i].children;
        sides.into_iter().filter_map(|c| usize::try_from(c).ok())
    };
    let mut parents = vec![0_u32; nodes.len()];
    (0..nodes.len())
        .flat_map(children)
        .for_each(|c| parents[c] += 1);
    let mut depth = vec![0_usize; nodes.len()];
    let mut open: Vec<usize> = (0..nodes.len()).filter(|&i| parents[i] == 0).collect();
    let mut done = 0;
    while let Some(&node) = open.get(done) {
        done += 1;
        for c in children(node) {
            depth[c] = depth[c].max(depth[node] + 1);
            parents[c] -= 1;
            if parents[c] == 0 {
                open.push(c);
            }
        }
    }
    done == nodes.len() && depth.iter().all(|&d| d < MAX_DEPTH)
}

impl Collision {
    pub fn load(file: &[u8]) -> Result<Collision, BadMap> {
        let lumps = Lumps::open(file)?;
        let wide = lumps.wide();
        let (node_size, leaf_size) = match lumps.format {
            Format::Quake => (24, 28),
            Format::Psb => (32, 32),
            Format::Bsp2 => (44, 44),
        };
        let nodes = lumps.records(NODES, node_size)?;
        let clips = lumps.records(CLIPNODES, if wide { 12 } else { 8 })?;
        let leafs = lumps.records(LEAFS, leaf_size)?;
        let models = lumps.records(MODELS, 64)?;
        for (what, records) in [("nodes", nodes), ("leafs", leafs), ("models", models)] {
            if records.len() == 0 {
                return Err(BadMap::Missing(what));
            }
        }
        let mut planes: Vec<Plane> = lumps
            .records(PLANES, 20)?
            .iter()
            .map(|p| Plane {
                normal: vec3_at(p, 0),
                dist: f32_at(p, 12),
                axis: usize::try_from(i32_at(p, 16)).ok().filter(|&k| k < 3),
            })
            .collect();

        // Mod_MakeHull0: the nodes, with the leafs replaced by their contents
        let mut points = Vec::with_capacity(nodes.len());
        let mut ambient = Vec::with_capacity(nodes.len());
        for record in nodes.iter() {
            let mut node = read_node(record, wide, nodes.len(), &planes)?;
            let mut loud = [[0; 4]; 2];
            for (child, loud) in node.children.iter_mut().zip(&mut loud) {
                if *child >= 0 {
                    continue;
                }
                let leaf = leafs
                    .get(!*child as usize)
                    .ok_or(BadMap::OutOfRange("leaf"))?;
                *loud = leaf.last_chunk().copied().unwrap_or_default();
                *child = contents(i32_at(leaf, 0))?;
            }
            points.push(node);
            ambient.push(loud);
        }
        let mut boxes = Vec::with_capacity(clips.len() + 6);
        for record in clips.iter() {
            let node = read_node(record, wide, clips.len(), &planes)?;
            for c in node.children.into_iter().filter(|&c| c < 0) {
                contents(c)?;
            }
            boxes.push(node);
        }

        let head = |record: &[u8], at: usize, nodes: &[Node]| {
            let n = i32_at(record, at);
            // a model without the hull lets everything through, like an empty leaf
            if usize::try_from(n).is_ok_and(|n| n < nodes.len()) {
                n
            } else {
                EMPTY
            }
        };
        let point_heads: Vec<i32> = models.iter().map(|m| head(m, 36, &points)).collect();
        if point_heads.first() == Some(&EMPTY) {
            return Err(BadMap::Missing("hull of the world"));
        }
        let box_heads = models.iter().map(|m| head(m, 40, &boxes)).collect();
        let bounds = models
            .iter()
            .map(|m| {
                [
                    vec3_at(m, 0).map(|v| v - REACH),
                    vec3_at(m, 12).map(|v| v + REACH),
                ]
            })
            .collect();
        if !ends(&points) || !ends(&boxes) {
            return Err(BadMap::Endless);
        }
        let player = add_player_box(&mut planes, &mut boxes);
        Ok(Collision {
            planes,
            points: Hull {
                nodes: points,
                heads: point_heads,
                player: EMPTY,
            },
            boxes: Hull {
                nodes: boxes,
                heads: box_heads,
                player,
            },
            ambient,
            bounds,
        })
    }

    pub fn models(&self) -> usize {
        self.bounds.len()
    }

    /// Mins and maxs of a model, as the map has them.
    pub fn bounds(&self, model: usize) -> Option<[Vec3; 2]> {
        let [mins, maxs] = self.bounds.get(model)?;
        Some([mins.map(|v| v + REACH), maxs.map(|v| v - REACH)])
    }

    fn contents(&self, nodes: &[Node], mut num: i32, p: Vec3) -> i32 {
        while let Ok(i) = usize::try_from(num) {
            let node = &nodes[i];
            num = node.children[usize::from(self.planes[node.plane].distance(p) < 0.0)];
        }
        num
    }

    /// What is at a point of the world itself.
    pub fn world_contents(&self, p: Vec3) -> i32 {
        self.contents(&self.points.nodes, self.points.heads[0], p)
    }

    /// What is at a point, of all the models: solid if any is, else the first that is not empty.
    pub fn point_contents(&self, ents: &[Physent], p: Vec3) -> i32 {
        let mut found = EMPTY;
        for ent in ents {
            let Shape::Model(model) = ent.shape else {
                continue;
            };
            let Some(&head) = self.points.heads.get(model) else {
                continue;
            };
            let is = self.contents(&self.points.nodes, head, minus(p, ent.origin));
            if is == SOLID {
                return is;
            }
            if found == EMPTY {
                found = is;
            }
        }
        found
    }

    /// How loud water, wind, slime and lava are at a point, as the map says.
    pub fn ambient(&self, p: Vec3) -> [u8; 4] {
        let mut num = self.points.heads[0] as usize; // load refuses a world without the hull
        loop {
            let node = &self.points.nodes[num];
            let plane = &self.planes[node.plane];
            let side = usize::from(dot(p, plane.normal) < plane.dist);
            match usize::try_from(node.children[side]) {
                Ok(next) => num = next,
                Err(_) => return self.ambient[num][side],
            }
        }
    }

    /// Whether a player at `p` is in none of them.
    pub fn fits(&self, ents: &[Physent], p: Vec3) -> bool {
        ents.iter().all(|ent| {
            let Some(head) = self.boxes.head(ent.shape) else {
                return true;
            };
            self.contents(&self.boxes.nodes, head, minus(p, ent.origin)) != SOLID
        })
    }

    /// Moves a player's box: `PM_PlayerTrace`.
    pub fn trace(&self, ents: &[Physent], start: Vec3, end: Vec3) -> Trace {
        self.sweep(&self.boxes, ents, start, end)
    }

    /// Moves a point. Players do not stop it.
    pub fn trace_line(&self, ents: &[Physent], start: Vec3, end: Vec3) -> Trace {
        self.sweep(&self.points, ents, start, end)
    }

    /// Far from the way: a hub has dozens of doors and lifts.
    fn away(&self, model: usize, origin: Vec3, start: Vec3, end: Vec3) -> bool {
        let [mins, maxs] = &self.bounds[model];
        (0..3).any(|k| {
            most(start[k], end[k]) - origin[k] < mins[k]
                || least(start[k], end[k]) - origin[k] > maxs[k]
        })
    }

    /// The nearest stop of all the physents.
    fn sweep(&self, hull: &Hull, ents: &[Physent], start: Vec3, end: Vec3) -> Trace {
        let mut total = Trace {
            endpos: end,
            ..Default::default()
        };
        for (i, ent) in ents.iter().enumerate() {
            let Some(head) = hull.head(ent.shape) else {
                continue;
            };
            if let Shape::Model(model @ 1..) = ent.shape
                && self.away(model, ent.origin, start, end)
            {
                continue;
            }
            let (from, to) = (minus(start, ent.origin), minus(end, ent.origin));
            let mut walk = Walk {
                planes: &self.planes,
                nodes: &hull.nodes,
                trace: Trace {
                    endpos: to,
                    ..Default::default()
                },
                leaves: 0,
                open: false,
            };
            let hit = walk.run(head, [0.0, 1.0], from, to);
            let mut t = walk.trace;
            if hit == Hit::Solid {
                t.startsolid = true;
                t.allsolid = true;
                t.endpos = from;
            }
            if t.startsolid {
                t.fraction = 0.0;
            }
            if t.fraction < total.fraction {
                for (v, at) in t.endpos.iter_mut().zip(ent.origin) {
                    *v += at;
                }
                total = Trace { ent: Some(i), ..t };
            }
        }
        total
    }
}

impl Hull {
    /// `None` = there is no such model.
    fn head(&self, shape: Shape) -> Option<i32> {
        match shape {
            Shape::Model(model) => self.heads.get(model).copied(),
            Shape::Player => Some(self.player),
        }
    }
}

fn contents(value: i32) -> Result<i32, BadMap> {
    if (LAST_CONTENTS..0).contains(&value) {
        return Ok(value);
    }
    Err(BadMap::Invalid("contents of a leaf"))
}

/// `PM_InitBoxHull`: a player's box, grown by the size of the player who runs into it. Returns its head.
fn add_player_box(planes: &mut Vec<Plane>, nodes: &mut Vec<Node>) -> i32 {
    let head = nodes.len() as i32;
    for i in 0..6 {
        let (axis, low) = (i / 2, i % 2);
        let size = PLAYER_MAXS[axis] - PLAYER_MINS[axis];
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        let mut children = [EMPTY; 2];
        children[1 - low] = if i < 5 { head + i as i32 + 1 } else { SOLID };
        nodes.push(Node {
            plane: planes.len(),
            children,
        });
        planes.push(Plane {
            normal,
            dist: if low == 1 { -size } else { size },
            axis: Some(axis),
        });
    }
    head
}

impl Walk<'_> {
    /// `RecursiveHullTrace`: the first way from open space into solid. `part`: which of the whole line this is.
    fn run(&mut self, mut num: i32, part: [f32; 2], p1: Vec3, p2: Vec3) -> Hit {
        let (node, t1, t2) = loop {
            let Ok(i) = usize::try_from(num) else {
                return self.leaf(num);
            };
            let node = self.nodes[i];
            let plane = &self.planes[node.plane];
            let (t1, t2) = (plane.distance(p1), plane.distance(p2));
            if (t1 < 0.0) != (t2 < 0.0) {
                break (node, t1, t2);
            }
            num = node.children[usize::from(t1 < 0.0)];
        };
        let between = |fraction: f32| {
            let f = fraction.clamp(0.0, 1.0);
            let at = [0, 1, 2].map(|k| p1[k] + f * (p2[k] - p1[k]));
            (part[0] + (part[1] - part[0]) * f, at)
        };
        let (middle, at) = between(t1 / (t1 - t2));
        let near = usize::from(t1 < t2);
        let before = self.run(node.children[near], [part[0], middle], p1, at);
        if before == Hit::Blocked || (before == Hit::Solid && self.open) {
            return before; // started in solid: allowed out
        }
        let after = self.run(node.children[1 - near], [middle, part[1]], at, p2);
        if after != Hit::Solid || before != Hit::Empty {
            return after;
        }
        // open here, solid there: the impact, a bit on the near side
        let normal = self.planes[node.plane].normal;
        let (bit, normal) = if near == 1 {
            (t1 + DIST_EPSILON, normal.map(|v| -v))
        } else {
            (t1 - DIST_EPSILON, normal)
        };
        self.trace.normal = normal;
        (self.trace.fraction, self.trace.endpos) = between(bit / (t1 - t2));
        Hit::Blocked
    }

    fn leaf(&mut self, contents: i32) -> Hit {
        self.leaves += 1;
        if self.leaves > MAX_LEAVES {
            return Hit::Blocked;
        }
        if contents != SOLID {
            self.open = true;
            return Hit::Empty;
        }
        if self.leaves == 1 {
            self.trace.startsolid = true;
        }
        Hit::Solid
    }
}

#[cfg(test)]
pub(super) mod tests;
