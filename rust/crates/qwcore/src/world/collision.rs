//! The world's clipping hulls and the lines traced through them, matching the `Collision` of `src/world/pmove.cpp`.

use std::error::Error;
use std::fmt;

pub type Vec3 = [f32; 3];

pub const CONTENTS_EMPTY: i32 = -1;
pub const CONTENTS_SOLID: i32 = -2;
pub const CONTENTS_WATER: i32 = -3;
pub const CONTENTS_SLIME: i32 = -4;
pub const CONTENTS_LAVA: i32 = -5;

/// [`Physent::model`] of another player: the box of `PM_HullForBox`.
pub const PLAYER_BOX: i32 = -2;
pub const PLAYER_MINS: Vec3 = [-16.0, -16.0, -24.0];
pub const PLAYER_MAXS: Vec3 = [16.0, 16.0, 32.0];

const DIST_EPSILON: f32 = 0.03125;
const REACH: f32 = 34.0; // no player touches a model from farther than this
const MAX_DEPTH: u32 = 2048;
const MAX_LEAVES: u32 = 1 << 16; // no real map gets near; one made to hang the client does

/// Why a map has no usable hulls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionError {
    /// Not a BSP29, BSP2 or 2PSB file.
    Format,
    /// A lump lies outside the file, or one that must have something is empty.
    Lump,
    /// A node leads to a plane, a child or a leaf that does not exist.
    Index,
    /// The nodes form a loop, or go deeper than any real map.
    Endless,
}

impl fmt::Display for CollisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Format => "not a BSP29, BSP2 or 2PSB map",
            Self::Lump => "a lump of the map is missing or outside the file",
            Self::Index => "a node of the map leads nowhere",
            Self::Endless => "the nodes of the map never end",
        })
    }
}

impl Error for CollisionError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub allsolid: bool,
    pub startsolid: bool,
    pub fraction: f32,
    pub endpos: Vec3,
    pub normal: Vec3,
    pub plane_dist: f32,
    pub inopen: bool,
    pub inwater: bool,
    /// Index of the physent that stopped the move.
    pub ent: Option<usize>,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            allsolid: false,
            startsolid: false,
            fraction: 1.0,
            endpos: [0.0; 3],
            normal: [0.0; 3],
            plane_dist: 0.,
            inopen: false,
            inwater: false,
            ent: None,
        }
    }
}

/// One brush model in the world at an offset: model 0 is the world, doors and lifts move theirs.
/// A model the map does not have stops nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Physent {
    pub model: i32,
    pub origin: Vec3,
    /// The mins and maxs of a [`PLAYER_BOX`] that is not the size of a player: only a server knows them.
    pub size: Option<(Vec3, Vec3)>,
}

#[derive(Clone, Copy, Debug)]
struct Plane {
    normal: Vec3,
    dist: f32,
    axis: usize, // 3: none of them
}

impl Plane {
    fn distance(&self, p: &Vec3) -> f32 {
        let along = match p.get(self.axis) {
            Some(v) => *v,
            None => dot(&self.normal, p),
        };
        along - self.dist
    }
}

#[derive(Clone, Copy, Debug)]
struct Node {
    plane: usize,
    child: [i32; 2], // negative: contents
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Empty,
    Solid,
    Blocked,
}

#[derive(Default)]
struct Walk {
    trace: Trace,
    leaves: u32,
}

/// Hull 0 (points, built from the nodes and leafs) and hulls 1 and 2 (player and large monster) of each model of a map.
/// Every index was checked by [`Collision::load`], so the walks below index freely.
#[derive(Clone, Debug)]
pub struct Collision {
    planes: Vec<Plane>,
    hull0: Vec<Node>,
    clip: Vec<Node>,
    ambient: Vec<[[u8; 4]; 2]>, // of the leaves of each node of hull0
    heads0: Vec<i32>,
    heads1: Vec<i32>,
    heads2: Vec<i32>,
    bounds: Vec<(Vec3, Vec3)>,
    box_head: i32,
}

pub(crate) fn dot(a: &Vec3, b: &Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn i32_at(b: &[u8], at: usize) -> Result<i32, CollisionError> {
    b.get(at..)
        .and_then(|rest| rest.first_chunk())
        .map(|v| i32::from_le_bytes(*v))
        .ok_or(CollisionError::Lump)
}

fn f32_at(b: &[u8], at: usize) -> Result<f32, CollisionError> {
    i32_at(b, at).map(|v| f32::from_bits(v.cast_unsigned()))
}

/// The entries of a lump, without a last one that is cut short.
fn lump(b: &[u8], index: usize, size: usize) -> Result<Vec<&[u8]>, CollisionError> {
    let field = |at| i32_at(b, at).map(|v| v.cast_unsigned() as usize);
    let (start, len) = (field(4 + index * 8)?, field(8 + index * 8)?);
    let end = start.checked_add(len).ok_or(CollisionError::Lump)?;
    let bytes = b.get(start..end).ok_or(CollisionError::Lump)?;
    Ok(bytes.chunks_exact(size).collect())
}

/// Whether every walk down from any node ends soon: a map can come from any server.
fn ends(nodes: &[Node]) -> bool {
    let children = |n: &Node| n.child.into_iter().filter_map(|c| usize::try_from(c).ok());
    let mut parents = vec![0u32; nodes.len()];
    let mut depth = vec![0u32; nodes.len()];
    for c in nodes.iter().flat_map(children) {
        parents[c] += 1;
    }
    let mut open: Vec<usize> = (0..nodes.len()).filter(|i| parents[*i] == 0).collect();
    let mut next = 0;
    while let Some(&at) = open.get(next) {
        next += 1;
        for c in children(&nodes[at]) {
            depth[c] = depth[c].max(depth[at] + 1);
            parents[c] -= 1;
            if parents[c] == 0 {
                open.push(c);
            }
        }
    }
    open.len() == nodes.len() && depth.iter().all(|d| *d < MAX_DEPTH)
}

impl Collision {
    /// Reads the hulls of a BSP29, BSP2 or 2PSB map.
    pub fn load(b: &[u8]) -> Result<Self, CollisionError> {
        if b.len() < 4 + 15 * 8 {
            return Err(CollisionError::Format);
        }
        let (node_size, clip_size, leaf_size) = match &b[..4] {
            b"BSP2" => (44, 12, 44),
            b"2PSB" => (32, 12, 32),
            [29, 0, 0, 0] => (24, 8, 28),
            _ => return Err(CollisionError::Format),
        };
        let wide = clip_size == 12;
        let plane_lump = lump(b, 1, 20)?;
        let node_lump = lump(b, 5, node_size)?;
        let clip_lump = lump(b, 9, clip_size)?;
        let leaf_lump = lump(b, 10, leaf_size)?;
        let model_lump = lump(b, 14, 64)?;
        if model_lump.is_empty() || node_lump.is_empty() || leaf_lump.is_empty() {
            return Err(CollisionError::Lump);
        }
        let mut planes = Vec::with_capacity(plane_lump.len() + 6);
        for p in plane_lump {
            planes.push(Plane {
                normal: [f32_at(p, 0)?, f32_at(p, 4)?, f32_at(p, 8)?],
                dist: f32_at(p, 12)?,
                axis: usize::try_from(i32_at(p, 16)?).map_or(3, |axis| axis.min(3)),
            });
        }
        let node = |n: &[u8], count: usize| -> Result<Node, CollisionError> {
            let child = if wide {
                [i32_at(n, 4)?, i32_at(n, 8)?]
            } else {
                // Up to 65535 nodes fit: a number past the last one is a negative.
                let narrow = |lo: u8, hi: u8| {
                    let c = u16::from_le_bytes([lo, hi]);
                    i32::from(c) - if usize::from(c) >= count { 65536 } else { 0 }
                };
                [narrow(n[4], n[5]), narrow(n[6], n[7])]
            };
            let plane = usize::try_from(i32_at(n, 0)?).unwrap_or(usize::MAX);
            if plane >= planes.len() {
                return Err(CollisionError::Index);
            }
            Ok(Node { plane, child })
        };
        let inside = |c: i32, count: usize| usize::try_from(c).is_ok_and(|c| c < count);

        // Hull 0 (Mod_MakeHull0): the nodes, with the leaves replaced by their contents.
        let mut hull0 = Vec::with_capacity(node_lump.len());
        let mut ambient = Vec::with_capacity(node_lump.len());
        for n in &node_lump {
            let mut nd = node(n, node_lump.len())?;
            let mut loud = [[0; 4]; 2];
            for (c, loud) in nd.child.iter_mut().zip(&mut loud) {
                if *c >= 0 {
                    if !inside(*c, node_lump.len()) {
                        return Err(CollisionError::Index);
                    }
                    continue;
                }
                let leaf = leaf_lump
                    .get((-1 - *c) as usize)
                    .ok_or(CollisionError::Index)?;
                *loud = *leaf.last_chunk().ok_or(CollisionError::Lump)?;
                *c = i32_at(leaf, 0)?;
                if !(-14..0).contains(c) {
                    return Err(CollisionError::Index);
                }
            }
            hull0.push(nd);
            ambient.push(loud);
        }
        let mut clip = Vec::with_capacity(clip_lump.len() + 6);
        for n in &clip_lump {
            let nd = node(n, clip_lump.len())?;
            if nd
                .child
                .iter()
                .any(|c| !(-14..0).contains(c) && !inside(*c, clip_lump.len()))
            {
                return Err(CollisionError::Index);
            }
            clip.push(nd);
        }
        let mut heads2 = Vec::new();
        let (mut heads0, mut heads1, mut bounds) = (Vec::new(), Vec::new(), Vec::new());
        for (i, m) in model_lump.iter().enumerate() {
            bounds.push((
                [f32_at(m, 0)?, f32_at(m, 4)?, f32_at(m, 8)?],
                [f32_at(m, 12)?, f32_at(m, 16)?, f32_at(m, 20)?],
            ));
            let (h0, h1) = (i32_at(m, 36)?, i32_at(m, 40)?);
            if i == 0 && !inside(h0, hull0.len()) {
                return Err(CollisionError::Index);
            }
            // An empty hull is a model that lets everything through, like an empty leaf.
            let head = |h, count| if inside(h, count) { h } else { CONTENTS_EMPTY };
            heads0.push(head(h0, hull0.len()));
            heads1.push(head(h1, clip.len()));
            heads2.push(head(i32_at(m, 44)?, clip.len()));
        }
        if !ends(&hull0) || !ends(&clip) {
            return Err(CollisionError::Endless);
        }
        // PM_InitBoxHull: a player's box, grown by the size of the player who runs into it.
        let box_head = i32::try_from(clip.len()).map_err(|_| CollisionError::Lump)?;
        for side in 0..6usize {
            let (axis, far) = (side / 2, side % 2);
            let size = PLAYER_MAXS[axis] - PLAYER_MINS[axis];
            let mut normal = [0.0; 3];
            normal[axis] = 1.0;
            let mut child = [CONTENTS_EMPTY; 2];
            child[1 - far] = if side < 5 {
                box_head + side as i32 + 1
            } else {
                CONTENTS_SOLID
            };
            clip.push(Node {
                plane: planes.len(),
                child,
            });
            planes.push(Plane {
                normal,
                dist: if far == 1 { -size } else { size },
                axis,
            });
        }
        Ok(Self {
            planes,
            hull0,
            clip,
            ambient,
            heads0,
            heads1,
            heads2,
            bounds,
            box_head,
        })
    }

    /// How many brush models the map has, the world included.
    pub fn models(&self) -> usize {
        self.heads1.len()
    }

    /// The box of a model, as the map gives it.
    pub fn bounds(&self, model: usize) -> Option<(Vec3, Vec3)> {
        self.bounds.get(model).map(|(mins, maxs)| {
            (
                mins.map(|v| (v - REACH) + REACH),
                maxs.map(|v| (v + REACH) - REACH),
            )
        })
    }

    fn contents(&self, nodes: &[Node], mut num: i32, p: &Vec3) -> i32 {
        while num >= 0 {
            let n = &nodes[num as usize];
            num = n.child[usize::from(self.planes[n.plane].distance(p) < 0.0)];
        }
        num
    }

    /// How loud water, wind, slime and lava are here (`s_ambientlevel`), as the map says.
    pub fn ambient(&self, p: &Vec3) -> [u8; 4] {
        let mut num = self.heads0[0] as usize;
        loop {
            let n = &self.hull0[num];
            let plane = &self.planes[n.plane];
            let side = usize::from(dot(p, &plane.normal) < plane.dist);
            match usize::try_from(n.child[side]) {
                Ok(child) => num = child,
                Err(_) => return self.ambient[num][side],
            }
        }
    }

    /// What a point of the world is in.
    pub fn point_contents(&self, p: &Vec3) -> i32 {
        self.contents(&self.hull0, self.heads0[0], p)
    }

    /// What a point is in, of every brush model.
    pub fn point_contents_of(&self, ents: &[Physent], p: &Vec3) -> i32 {
        let mut found = CONTENTS_EMPTY;
        for ent in ents {
            let Some(head) = of_model(&self.heads0, ent.model) else {
                continue;
            };
            let is = self.contents(&self.hull0, head, &sub(p, &ent.origin));
            if is == CONTENTS_SOLID {
                return is;
            }
            if found == CONTENTS_EMPTY {
                found = is;
            }
        }
        found
    }

    /// Whether the box of this model, and a unit around it, is out of reach of a player with the middle at `p`.
    pub fn away(&self, ent: &Physent, p: &Vec3) -> bool {
        usize::try_from(ent.model)
            .ok()
            .and_then(|m| self.bounds.get(m))
            .is_some_and(|(mins, maxs)| {
                (0..3).any(|k| {
                    p[k] - 1.0 + PLAYER_MINS[k] > ent.origin[k] + maxs[k]
                        || p[k] + 1.0 + PLAYER_MAXS[k] < ent.origin[k] + mins[k]
                })
            })
    }

    /// Whether a player with the middle at `p` is inside this one.
    pub fn inside(&self, ent: &Physent, p: &Vec3) -> bool {
        let p = sub(p, &ent.origin);
        match ent.size {
            Some((mins, maxs)) => {
                let (lo, hi) = (sub(&mins, &PLAYER_MAXS), sub(&maxs, &PLAYER_MINS));
                (0..3).all(|i| p[i] - hi[i] < 0.0 && p[i] - lo[i] >= 0.0)
            }
            None => self.hull1_solid(ent.model, &p),
        }
    }

    /// Whether a player with the middle at `p` (from the origin of the model) is inside it.
    pub fn hull1_solid(&self, model: i32, p: &Vec3) -> bool {
        let head = if model == PLAYER_BOX {
            Some(self.box_head)
        } else {
            of_model(&self.heads1, model)
        };
        head.is_some_and(|head| self.contents(&self.clip, head, p) == CONTENTS_SOLID)
    }

    /// The way of a player's box (`PM_PlayerTrace`): the nearest stop over all physents.
    pub fn trace(&self, ents: &[Physent], start: &Vec3, end: &Vec3) -> Trace {
        self.sweep(&self.clip, &self.heads1, self.box_head, ents, start, end)
    }

    /// The way of a point. Players do not stop it.
    pub fn trace_line(&self, ents: &[Physent], start: &Vec3, end: &Vec3) -> Trace {
        self.sweep(&self.hull0, &self.heads0, CONTENTS_EMPTY, ents, start, end)
    }

    // RecursiveHullTrace (cmodel.c): the first way from open space into solid. As deep as the nodes: MAX_DEPTH at most.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        planes: &[Plane],
        nodes: &[Node],
        mut num: i32,
        p1f: f32,
        p2f: f32,
        p1: &Vec3,
        p2: &Vec3,
        w: &mut Walk,
    ) -> Hit {
        let (node, t1, t2) = loop {
            if num < 0 {
                w.leaves += 1;
                if w.leaves > MAX_LEAVES {
                    return Hit::Blocked;
                }
                if num != CONTENTS_SOLID {
                    w.trace.inopen |= num == CONTENTS_EMPTY;
                    w.trace.inwater |= num != CONTENTS_EMPTY;
                    return Hit::Empty;
                }
                if w.leaves == 1 {
                    w.trace.startsolid = true;
                }
                return Hit::Solid;
            }
            let node = &nodes[num as usize];
            let plane = &planes[node.plane];
            let (t1, t2) = (plane.distance(p1), plane.distance(p2));
            if (t1 < 0.0) != (t2 < 0.0) {
                break (node, t1, t2);
            }
            num = node.child[usize::from(t1 < 0.0)];
        };
        let between = |frac: f32| {
            let frac = frac.clamp(0.0, 1.0);
            let mid: Vec3 = std::array::from_fn(|i| p1[i] + frac * (p2[i] - p1[i]));
            (p1f + (p2f - p1f) * frac, mid)
        };
        let (midf, mid) = between(t1 / (t1 - t2));
        let near = usize::from(t1 < t2);
        let before = Self::walk(planes, nodes, node.child[near], p1f, midf, p1, &mid, w);
        if before == Hit::Blocked || (before == Hit::Solid && (w.trace.inopen || w.trace.inwater)) {
            return before; // started in solid: allowed out
        }
        let after = Self::walk(planes, nodes, node.child[1 - near], midf, p2f, &mid, p2, w);
        if after != Hit::Solid || before != Hit::Empty {
            return after;
        }
        // Open here, solid there: the impact, a bit on the near side.
        let plane = planes[node.plane];
        let normal = plane.normal;
        w.trace.plane_dist = if near == 1 { -plane.dist } else { plane.dist };
        let short = if near == 1 {
            w.trace.normal = normal.map(|v| -v);
            t1 + DIST_EPSILON
        } else {
            w.trace.normal = normal;
            t1 - DIST_EPSILON
        };
        (w.trace.fraction, w.trace.endpos) = between(short / (t1 - t2));
        Hit::Blocked
    }

    fn hull_trace(planes: &[Plane], nodes: &[Node], head: i32, from: Vec3, to: Vec3) -> Trace {
        let mut w = Walk::default();
        w.trace.endpos = to;
        if Self::walk(planes, nodes, head, 0., 1., &from, &to, &mut w) == Hit::Solid {
            w.trace.startsolid = true;
            w.trace.allsolid = true;
            w.trace.endpos = from;
        }
        w.trace
    }

    /// ezquakesv keeps the fraction even when the start is solid.
    pub fn trace_model(
        &self,
        model: usize,
        origin: Vec3,
        mins: Vec3,
        maxs: Vec3,
        start: Vec3,
        end: Vec3,
    ) -> Option<Trace> {
        let width = maxs[0] - mins[0];
        let (nodes, head, base) = if width < 3. {
            (&self.hull0, *self.heads0.get(model)?, [0.; 3])
        } else if width <= 32. {
            (&self.clip, *self.heads1.get(model)?, PLAYER_MINS)
        } else {
            (&self.clip, *self.heads2.get(model)?, [-32., -32., -24.])
        };
        let offset = std::array::from_fn(|i| base[i] - mins[i] + origin[i]);
        let mut t = Self::hull_trace(
            &self.planes,
            nodes,
            head,
            sub(&start, &offset),
            sub(&end, &offset),
        );
        t.endpos = std::array::from_fn(|i| t.endpos[i] + offset[i]);
        Some(t)
    }

    /// Trace in local coordinates against a box already expanded by the mover.
    pub fn trace_box(mins: Vec3, maxs: Vec3, start: Vec3, end: Vec3) -> Trace {
        let planes: [Plane; 6] = std::array::from_fn(|i| {
            let axis = i / 2;
            let mut normal = [0.; 3];
            normal[axis] = 1.;
            Plane {
                axis,
                normal,
                dist: if i % 2 == 0 { maxs[axis] } else { mins[axis] },
            }
        });
        let nodes: [Node; 6] = std::array::from_fn(|i| {
            let mut child = [CONTENTS_EMPTY; 2];
            child[1 - i % 2] = if i == 5 { CONTENTS_SOLID } else { i as i32 + 1 };
            Node { plane: i, child }
        });
        Self::hull_trace(&planes, &nodes, 0, start, end)
    }

    fn sweep(
        &self,
        nodes: &[Node],
        heads: &[i32],
        box_head: i32,
        ents: &[Physent],
        start: &Vec3,
        end: &Vec3,
    ) -> Trace {
        let mut total = Trace {
            endpos: *end,
            ..Trace::default()
        };
        for (i, ent) in ents.iter().enumerate() {
            let head = if ent.model == PLAYER_BOX {
                box_head
            } else if let Some(head) = of_model(heads, ent.model) {
                head
            } else {
                continue;
            };
            if ent.model > 0 {
                // Far from the way: a hub has dozens of doors and lifts.
                let (mins, maxs) = &self.bounds[ent.model as usize];
                let away = (0..3).any(|k| {
                    start[k].max(end[k]) - ent.origin[k] < mins[k] - REACH
                        || start[k].min(end[k]) - ent.origin[k] > maxs[k] + REACH
                });
                if away {
                    continue;
                }
            }
            let (from, to) = (sub(start, &ent.origin), sub(end, &ent.origin));
            let mut trace = match ent.size {
                Some((mins, maxs)) => {
                    Self::trace_box(sub(&mins, &PLAYER_MAXS), sub(&maxs, &PLAYER_MINS), from, to)
                }
                None => Self::hull_trace(&self.planes, nodes, head, from, to),
            };
            if trace.startsolid {
                trace.fraction = 0.;
            }
            if trace.fraction < total.fraction {
                total = trace; // it clipped the move
                for (to, by) in total.endpos.iter_mut().zip(ent.origin) {
                    *to += by;
                }
                total.ent = Some(i);
            }
        }
        total
    }
}

fn sub(a: &Vec3, b: &Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn of_model(heads: &[i32], model: i32) -> Option<i32> {
    heads.get(usize::try_from(model).ok()?).copied()
}
