//! World loader for Quake BSP29, BSP2, and 2PSB matching `src/world/bsp.cpp`.

use std::collections::BTreeMap;

use crate::world::Picture;

const LUMP_ENTITIES: usize = 0;
const LUMP_PLANES: usize = 1;
const LUMP_TEXTURES: usize = 2;
const LUMP_VERTEXES: usize = 3;
const LUMP_TEXINFO: usize = 6;
const LUMP_FACES: usize = 7;
const LUMP_LIGHTING: usize = 8;
const LUMP_EDGES: usize = 12;
const LUMP_SURFEDGES: usize = 13;
const LUMP_MODELS: usize = 14;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldVertex {
    pub pos: [f32; 3],
    pub st: [f32; 2],
    pub lm: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldFace {
    pub first_index: u32,
    pub index_count: u32,
    pub texture: i32,
    pub lm_w: u16,
    pub lm_h: u16,
    pub lightofs: i32,
    pub styles: [u8; 4],
    pub wet: bool,
    pub tex_flags: u32,
}

impl Default for WorldFace {
    fn default() -> Self {
        Self {
            first_index: 0,
            index_count: 0,
            texture: -1,
            lm_w: 0,
            lm_h: 0,
            lightofs: -1,
            styles: [255; 4],
            wet: false,
            tex_flags: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub item: u32,
    pub look: i32,
    pub picture: Picture,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextureAnim {
    pub own: Vec<i32>,
    pub other: Vec<i32>,
}

pub type SkyTriangle = [f32; 9];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lamp {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub size: f32,
    pub rgb: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BspModel {
    pub first_face: u32,
    pub num_faces: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BspSpawn {
    pub origin: [f32; 3],
    pub yaw: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BspWorld {
    pub vertices: Vec<WorldVertex>,
    pub indices: Vec<u32>,
    pub faces: Vec<WorldFace>,
    pub textures: Vec<WorldTexture>,
    pub lighting: Vec<u8>,
    pub colors: Vec<u8>,
    pub models: Vec<BspModel>,
    pub creases: Vec<Vec<[f32; 6]>>,
    pub spawn: Option<BspSpawn>,
    pub sky: String,
}

struct Reader<'a> {
    d: &'a [u8],
    ok: bool,
}

impl<'a> Reader<'a> {
    fn new(d: &'a [u8]) -> Self {
        Self { d, ok: true }
    }

    fn u32(&mut self, o: usize) -> u32 {
        match o.checked_add(4).and_then(|e| self.d.get(o..e)) {
            Some(s) => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            None => {
                self.ok = false;
                0
            }
        }
    }

    fn i32(&mut self, o: usize) -> i32 {
        self.u32(o) as i32
    }

    fn u16(&mut self, o: usize) -> u16 {
        match o.checked_add(2).and_then(|e| self.d.get(o..e)) {
            Some(s) => u16::from_le_bytes([s[0], s[1]]),
            None => {
                self.ok = false;
                0
            }
        }
    }

    fn f32(&mut self, o: usize) -> f32 {
        f32::from_bits(self.u32(o))
    }
}

fn cstr_lossy(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn lump(r: &mut Reader<'_>, i: usize) -> Option<(usize, usize)> {
    let ofs = r.u32(4 + i * 8) as usize;
    let len = r.u32(8 + i * 8) as usize;
    if ofs > r.d.len() || len > r.d.len() - ofs {
        return None;
    }
    Some((ofs, len))
}

#[derive(Default)]
pub struct Sight {
    nodes: Vec<SightNode>,
    lists: Vec<i32>,
    vis: Vec<u8>,
    seen: Vec<bool>,
    from: Option<usize>,
    /// On a plane is behind it, as ezquakesv has it; the client takes it for the front.
    behind: bool,
    /// Who hears whom, a bit for each leaf but the solid one; nothing when the map is too large for it.
    heard: Vec<u64>,
    /// Leaves that count there: those of doors come after them.
    rooms: usize,
}
struct SightNode {
    normal: [f32; 3],
    dist: f32,
    kids: [i32; 2],
}
impl Sight {
    /// Use the default (everything visible) for maps without valid BSP2 visibility.
    pub fn load(bsp: &[u8]) -> Option<Self> {
        if !bsp.starts_with(b"BSP2") {
            return None;
        }
        Some(Self {
            behind: false,
            ..Self::load_map(bsp)?
        })
    }
    /// Server visibility also accepts the short children of BSP29 and 2PSB's short bounds.
    pub fn load_map(bsp: &[u8]) -> Option<Self> {
        let (node_size, leaf_size) = match bsp.get(..4)? {
            b"BSP2" => (44, 44),
            b"2PSB" => (32, 32),
            [29, 0, 0, 0] => (24, 28),
            _ => return None,
        };
        let mut r = Reader::new(bsp);
        let mut lumps = [(0, 0); 15];
        for (i, l) in lumps.iter_mut().enumerate() {
            *l = lump(&mut r, i)?;
        }
        let (planes, len) = lumps[1];
        let (vis, size) = lumps[4];
        let nodes = lumps[5].1 / node_size;
        let leaves = lumps[10].1 / leaf_size;
        if nodes == 0 || leaves == 0 {
            return None;
        }
        let mut all = Vec::with_capacity(nodes);
        for i in 0..nodes {
            let n = lumps[5].0 + i * node_size;
            let plane = r.u32(n) as usize;
            if plane >= len / 20 {
                return None;
            }
            let p = planes + plane * 20;
            let kids = if node_size == 24 {
                [
                    i32::from(r.u16(n + 4) as i16),
                    i32::from(r.u16(n + 6) as i16),
                ]
            } else {
                [r.i32(n + 4), r.i32(n + 8)]
            };
            for kid in kids {
                if kid < 0 {
                    if (-1 - kid) as usize >= leaves {
                        return None;
                    }
                } else if kid as usize <= i || kid as usize >= nodes {
                    return None;
                }
            }
            all.push(SightNode {
                normal: [r.f32(p), r.f32(p + 4), r.f32(p + 8)],
                dist: r.f32(p + 12),
                kids,
            });
        }
        let mut sight = Self {
            nodes: all,
            lists: (0..leaves)
                .map(|i| r.i32(lumps[10].0 + i * leaf_size + 4))
                .collect(),
            vis: bsp[vis..vis + size].to_vec(),
            behind: true,
            ..Self::default()
        };
        // ezquakesv makes this table only for maps where it stays under a megabyte.
        let (model, size) = lumps[14];
        let rooms = if size < 64 {
            0
        } else {
            r.u32(model + 52) as usize
        };
        sight.rooms = rooms.min(leaves - 1);
        if rooms < leaves && rooms.div_ceil(32) * 4 * rooms < 0x100000 {
            sight.listen(rooms)
        }
        Some(sight)
    }
    /// Heard from a leaf: all that is seen from what it sees.
    fn listen(&mut self, rooms: usize) {
        let width = rooms.div_ceil(64);
        let mut seen = vec![0u64; rooms * width];
        for (leaf, row) in seen.chunks_exact_mut(width.max(1)).enumerate() {
            self.look_from(leaf + 1);
            for to in 0..rooms {
                if self.seen.get(to + 1).copied().unwrap_or(true) {
                    row[to / 64] |= 1 << (to % 64)
                }
            }
        }
        let mut heard = seen.clone();
        for (leaf, row) in heard.chunks_exact_mut(width.max(1)).enumerate() {
            for to in 0..rooms {
                if seen[leaf * width + to / 64] >> (to % 64) & 1 != 0 {
                    for (a, b) in row.iter_mut().zip(&seen[to * width..]) {
                        *a |= b
                    }
                }
            }
        }
        self.heard = heard;
        self.from = None
    }
    /// What may be heard from a point instead of seen, until the next `look`.
    pub fn hear(&mut self, p: [f32; 3]) {
        self.from = None;
        self.seen.clear();
        let Some(leaf) = self.leaf(p).filter(|&leaf| leaf != 0) else {
            return;
        };
        let (rooms, width) = (self.rooms, self.rooms.div_ceil(64));
        if leaf <= rooms && !self.heard.is_empty() {
            let row = &self.heard[(leaf - 1) * width..leaf * width];
            self.seen = (0..self.lists.len())
                .map(|to| to != 0 && to <= rooms && row[(to - 1) / 64] >> ((to - 1) % 64) & 1 != 0)
                .collect()
        }
    }
    /// As `look`, from everywhere within 8 units: what a player is told of.
    pub fn look_around(&mut self, eye: [f32; 3]) {
        let mut all = vec![false; self.lists.len()];
        let mut open = vec![0i32];
        let mut visited = vec![false; self.nodes.len()];
        while let Some(n) = open.pop() {
            if n < 0 {
                let leaf = (-1 - n) as usize;
                if leaf != 0 {
                    self.look_from(leaf);
                    if self.seen.is_empty() {
                        self.from = None;
                        return;
                    }
                    for (a, b) in all.iter_mut().zip(&self.seen) {
                        *a |= b
                    }
                }
                continue;
            }
            let n = n as usize;
            if n >= visited.len() || std::mem::replace(&mut visited[n], true) {
                continue;
            }
            let node = &self.nodes[n];
            let [x, y, z] = node.normal;
            let d = eye[0] * x + eye[1] * y + eye[2] * z - node.dist;
            if d >= -8. {
                open.push(node.kids[0])
            }
            if d <= 8. {
                open.push(node.kids[1])
            }
        }
        self.from = None;
        self.seen = all
    }
    /// Whether the box reaches a leaf of the last look. One that is in more than 16 always does, as in ezquakesv.
    pub fn touches(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        if self.nodes.is_empty() {
            return true;
        }
        let (mut count, mut seen) = (0, false);
        let mut open = vec![0i32];
        let mut visited = vec![false; self.nodes.len()];
        while let Some(n) = open.pop() {
            if n == -1 {
                continue;
            }
            if n < 0 {
                seen |= self.seen.get((-1 - n) as usize).copied().unwrap_or(true);
                count += 1;
                if count > 16 {
                    return true;
                }
                continue;
            }
            let n = n as usize;
            if std::mem::replace(&mut visited[n], true) {
                continue;
            }
            let node = &self.nodes[n];
            let far = |one: [f32; 3], two: [f32; 3]| -> f32 {
                let of =
                    |i: usize| node.normal[i] * if node.normal[i] < 0. { two[i] } else { one[i] };
                of(0) + of(1) + of(2)
            };
            let axial = node.normal.contains(&1.);
            let (most, least) = (far(max, min), far(min, max));
            let back = if axial {
                node.dist >= most && node.dist > least
            } else {
                most < node.dist
            };
            if least < node.dist {
                open.push(node.kids[1])
            }
            if !back {
                open.push(node.kids[0])
            }
        }
        seen
    }
    /// The leaf a point is in; 0 is solid.
    pub fn leaf(&self, p: [f32; 3]) -> Option<usize> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut n = 0;
        while n >= 0 {
            let node = &self.nodes[n as usize];
            let [x, y, z] = node.normal;
            let d = p[0] * x + p[1] * y + p[2] * z;
            n = node.kids[usize::from(d < node.dist || (self.behind && d == node.dist))];
        }
        Some((-1 - n) as usize)
    }
    /// Whether the point is in a leaf of the last look; `inside` for one in the walls.
    pub fn sees_point(&self, p: [f32; 3], inside: bool) -> bool {
        self.leaf(p).is_none_or(|l| {
            if l == 0 {
                inside
            } else {
                self.seen.get(l).copied().unwrap_or(true)
            }
        })
    }
    pub fn look(&mut self, eye: [f32; 3]) {
        if let Some(leaf) = self.leaf(eye) {
            self.look_from(leaf)
        }
    }
    fn look_from(&mut self, leaf: usize) {
        if self.from == Some(leaf) {
            return;
        }
        self.from = Some(leaf);
        self.seen.clear();
        let offset = self.lists[leaf];
        if leaf == 0 || offset < 0 || offset as usize >= self.vis.len() {
            return;
        }
        let mut bytes = self.vis[offset as usize..].iter();
        let mut seen = vec![false; self.lists.len()];
        let mut at = 1;
        // The rows of ezquakesv end with the last leaf that counts.
        let end = if self.behind {
            self.rooms + 1
        } else {
            seen.len()
        };
        while at < end {
            match bytes.next() {
                None => return,
                Some(0) => match bytes.next() {
                    None | Some(0) => return,
                    Some(&run) => at += usize::from(run) * 8,
                },
                Some(&bits) => {
                    for bit in 0..8 {
                        if at < seen.len() {
                            seen[at] = bits >> bit & 1 != 0;
                        }
                        at += 1;
                    }
                }
            }
        }
        self.seen = seen;
    }
    pub fn sees(&self, middle: [f32; 3], half: [f32; 3]) -> bool {
        if self.seen.is_empty() {
            return true;
        }
        let mut open = vec![0i32];
        // Shared children in a malformed tree must not multiply the work.
        let mut visited = vec![false; self.nodes.len()];
        while let Some(n) = open.pop() {
            if n < 0 {
                if self.seen[(-1 - n) as usize] {
                    return true;
                }
                continue;
            }
            let i = n as usize;
            if visited[i] {
                continue;
            }
            visited[i] = true;
            let node = &self.nodes[i];
            let mut d = -node.dist;
            let mut reach = 0.;
            for a in 0..3 {
                d += middle[a] * node.normal[a];
                reach += half[a] * node.normal[a].abs();
            }
            if d >= -reach {
                open.push(node.kids[0]);
            }
            if d <= reach {
                open.push(node.kids[1]);
            }
        }
        false
    }
}

/// Loads a BSP29, BSP2, or 2PSB buffer into a GPU-agnostic [`BspWorld`].
/// Half-Life BSP30 and malformed buffers return `None`.
pub fn load_bsp_world(bsp: &[u8]) -> Option<BspWorld> {
    if bsp.len() < 4 + 15 * 8 {
        return None;
    }
    let mut r = Reader::new(bsp);
    let wide = &bsp[..4] == b"BSP2" || &bsp[..4] == b"2PSB";
    let version = r.u32(0);
    if !wide && version != 29 {
        return None;
    }

    let lv = lump(&mut r, LUMP_VERTEXES)?;
    let le = lump(&mut r, LUMP_EDGES)?;
    let lse = lump(&mut r, LUMP_SURFEDGES)?;
    let lf = lump(&mut r, LUMP_FACES)?;
    let lti = lump(&mut r, LUMP_TEXINFO)?;
    let lt = lump(&mut r, LUMP_TEXTURES)?;
    let ll = lump(&mut r, LUMP_LIGHTING)?;
    let lm = lump(&mut r, LUMP_MODELS)?;
    let lp = lump(&mut r, LUMP_PLANES);

    let face_size = if wide { 28usize } else { 20usize };
    let edge_size = if wide { 8usize } else { 4usize };
    let n_verts = lv.1 / 12;
    let n_edges = le.1 / edge_size;
    let n_surf = lse.1 / 4;
    let n_faces = lf.1 / face_size;
    let n_texinfo = lti.1 / 40;
    if lm.1 < 64 {
        return None;
    }

    let mut w = BspWorld {
        lighting: bsp[ll.0..ll.0 + ll.1].to_vec(),
        ..BspWorld::default()
    };

    // BSPX extra lumps (e.g. RGBLIGHTING)
    let mut end = 0usize;
    for i in 0..15 {
        if let Some((ofs, len)) = lump(&mut r, i) {
            end = end.max(ofs + len);
        }
    }
    end = (end + 3) & !3usize;
    if !w.lighting.is_empty()
        && end <= bsp.len()
        && bsp.len() - end >= 8
        && &bsp[end..end + 4] == b"BSPX"
    {
        let count = (r.u32(end + 4) as usize).min((bsp.len() - end - 8) / 32);
        for i in 0..count {
            let at = end + 8 + i * 32;
            let ofs = r.u32(at + 24) as usize;
            let len = r.u32(at + 28) as usize;
            let name = cstr_lossy(&bsp[at..at + 24]);
            if name == "RGBLIGHTING"
                && len == w.lighting.len().saturating_mul(3)
                && ofs <= bsp.len()
                && len <= bsp.len() - ofs
            {
                w.colors = bsp[ofs..ofs + len].to_vec();
            }
        }
    }

    // Textures
    if lt.1 >= 4 {
        let n = r.i32(lt.0);
        if n < 0 || (n as usize) > (lt.1 - 4) / 4 {
            return None;
        }
        w.textures.resize_with(n as usize, WorldTexture::default);
        for (i, t) in w.textures.iter_mut().enumerate().take(n as usize) {
            let mo = r.i32(lt.0 + 4 + i * 4);
            if mo < 0 {
                continue;
            }
            let mo_u = mo as usize;
            if mo_u.checked_add(40).is_none_or(|e| e > lt.1) {
                return None;
            }
            let m = lt.0 + mo_u;
            t.name = cstr_lossy(&bsp[m..m + 16]);
            t.width = r.u32(m + 16);
            t.height = r.u32(m + 20);
            let p0 = r.u32(m + 24) as usize;
            if t.width > 4096 || t.height > 4096 {
                return None;
            }
            let px = (t.width as usize).saturating_mul(t.height as usize);
            if p0 != 0 && px != 0 && p0 <= lt.1 - mo_u && px <= lt.1 - mo_u - p0 {
                t.pixels = bsp[m + p0..m + p0 + px].to_vec();
            }
        }
    }

    let n_models = lm.1 / 64;
    for mi in 0..n_models {
        let first = r.i32(lm.0 + mi * 64 + 56);
        let count = r.i32(lm.0 + mi * 64 + 60);
        if first < 0 || count < 0 || (first as usize).saturating_add(count as usize) > n_faces {
            return None;
        }
        if w.faces.len().saturating_add(count as usize) > n_faces {
            return None;
        }
        w.models.push(BspModel {
            first_face: w.faces.len() as u32,
            num_faces: count as u32,
        });
        for fi in (first as usize)..(first as usize + count as usize) {
            let f = lf.0 + fi * face_size;
            let (first_edge, num_edges, texinfo, st) = if wide {
                (r.i32(f + 8), r.i32(f + 12), r.i32(f + 16), f + 20)
            } else {
                (
                    r.i32(f + 4),
                    i32::from(r.u16(f + 8)),
                    i32::from(r.u16(f + 10)),
                    f + 12,
                )
            };
            let lightofs = r.i32(st + 4);
            if !r.ok {
                return None;
            }
            if num_edges < 3
                || first_edge < 0
                || (first_edge as usize).saturating_add(num_edges as usize) > n_surf
                || texinfo < 0
                || (texinfo as usize) >= n_texinfo
            {
                return None;
            }

            let ti = lti.0 + (texinfo as usize) * 40;
            let mut vecs = [[0.0f32; 4]; 2];
            for (a, row) in vecs.iter_mut().enumerate() {
                for (b, slot) in row.iter_mut().enumerate() {
                    *slot = r.f32(ti + (a * 4 + b) * 4);
                }
            }
            let miptex = r.i32(ti + 32);
            let flags = r.u32(ti + 36);

            let mut face = WorldFace {
                texture: if miptex >= 0 && (miptex as usize) < w.textures.len() {
                    miptex
                } else {
                    -1
                },
                tex_flags: flags,
                styles: [bsp[st], bsp[st + 1], bsp[st + 2], bsp[st + 3]],
                first_index: w.indices.len() as u32,
                ..WorldFace::default()
            };

            let base = w.vertices.len();
            let mut mins = [1e30f32; 2];
            let mut maxs = [-1e30f32; 2];
            for e in 0..num_edges {
                let se = r.i32(lse.0 + ((first_edge + e) as usize) * 4);
                let ei = se.unsigned_abs() as usize;
                if ei >= n_edges {
                    return None;
                }
                let eo = le.0 + ei * edge_size;
                let v = if wide {
                    r.u32(eo + if se < 0 { 4 } else { 0 }) as usize
                } else {
                    usize::from(r.u16(eo + if se < 0 { 2 } else { 0 }))
                };
                if v >= n_verts {
                    return None;
                }
                let pos = [
                    r.f32(lv.0 + v * 12),
                    r.f32(lv.0 + v * 12 + 4),
                    r.f32(lv.0 + v * 12 + 8),
                ];
                if !pos.iter().all(|c| c.abs() <= 65536.0) {
                    return None;
                }
                let mut st_coord = [0.0f32; 2];
                for a in 0..2 {
                    let s = f64::from(pos[0]) * f64::from(vecs[a][0])
                        + f64::from(pos[1]) * f64::from(vecs[a][1])
                        + f64::from(pos[2]) * f64::from(vecs[a][2])
                        + f64::from(vecs[a][3]);
                    st_coord[a] = s as f32;
                    mins[a] = mins[a].min(st_coord[a]);
                    maxs[a] = maxs[a].max(st_coord[a]);
                }
                w.vertices.push(WorldVertex {
                    pos,
                    st: st_coord,
                    lm: [0.0, 0.0],
                });
            }

            if (flags & 1) == 0 && lightofs >= 0 {
                let mut bmin = [0i32; 2];
                let mut ext = [0i32; 2];
                for a in 0..2 {
                    if !(mins[a].abs() < 1e9 && maxs[a].abs() < 1e9) {
                        return None;
                    }
                    bmin[a] = (mins[a] / 16.0).floor() as i32;
                    ext[a] = (maxs[a] / 16.0).ceil() as i32 - bmin[a] + 1;
                }
                let nstyles = face.styles.iter().take_while(|&&s| s != 255).count();
                if ext[0] <= 0 || ext[1] <= 0 || ext[0] > 1024 || ext[1] > 1024 {
                    return None;
                }
                let need = (ext[0] as usize)
                    .checked_mul(ext[1] as usize)?
                    .checked_mul(nstyles)?;
                let lo = lightofs as usize;
                if lo > w.lighting.len() || need > w.lighting.len() - lo {
                    return None;
                }
                face.lm_w = ext[0] as u16;
                face.lm_h = ext[1] as u16;
                face.lightofs = lightofs;
                for vtx in &mut w.vertices[base..] {
                    for a in 0..2 {
                        vtx.lm[a] = vtx.st[a] / 16.0 - bmin[a] as f32 + 0.5;
                    }
                }
            } else if (flags & 1) == 0 && !w.lighting.is_empty() {
                face.lm_w = 1;
                face.lm_h = 1;
                for vtx in &mut w.vertices[base..] {
                    vtx.lm = [0.5, 0.5];
                }
            }

            // Ensure consistent winding from the plane normal
            let plane = if wide {
                r.i32(f) as i64
            } else {
                i64::from(r.u16(f))
            };
            let back = if wide {
                r.i32(f + 4) != 0
            } else {
                r.u16(f + 2) != 0
            };
            if let Some((p_ofs, p_len)) = lp
                && plane >= 0
                && (plane as usize) < p_len / 20
            {
                let p_at = p_ofs + (plane as usize) * 20;
                let pn = [
                    f64::from(r.f32(p_at)),
                    f64::from(r.f32(p_at + 4)),
                    f64::from(r.f32(p_at + 8)),
                ];
                let mut area = 0.0f64;
                let ne = num_edges as usize;
                for e in 0..ne {
                    let a = w.vertices[base + e].pos;
                    let b = w.vertices[base + (e + 1) % ne].pos;
                    for (k, &pnk) in pn.iter().enumerate() {
                        let i = (k + 1) % 3;
                        let j = (k + 2) % 3;
                        area += pnk
                            * (f64::from(a[i]) * f64::from(b[j])
                                - f64::from(a[j]) * f64::from(b[i]));
                    }
                }
                if if back { area < 0.0 } else { area > 0.0 } {
                    w.vertices[base..].reverse();
                }
            }

            for k in 1..(num_edges as u32 - 1) {
                w.indices.push(base as u32);
                w.indices.push(base as u32 + k);
                w.indices.push(base as u32 + k + 1);
            }
            face.index_count = (w.indices.len() as u32) - face.first_index;
            w.faces.push(face);
        }
    }

    if !r.ok {
        return None;
    }
    if let Some((e_ofs, e_len)) = lump(&mut r, LUMP_ENTITIES) {
        let text = cstr_lossy(&bsp[e_ofs..e_ofs + e_len]);
        w.spawn = find_spawn(&text);
        w.sky = map_sky(&text);
    }
    Some(w)
}

/// Loads coloured light data from a `MAP.lit` (`QLIT` version 1) buffer into `world.colors`.
pub fn read_lit(world: &mut BspWorld, lit: &[u8]) -> bool {
    const HEAD: &[u8; 8] = b"QLIT\x01\x00\x00\x00";
    if world.lighting.is_empty()
        || lit.len() != 8 + world.lighting.len().saturating_mul(3)
        || &lit[..8] != HEAD
    {
        return false;
    }
    world.colors = lit[8..].to_vec();
    true
}

/// Appends model 0 of `item` (e.g. a pickup BSP) to `world`, returning its new model index.
pub fn append_bsp_model(world: &mut BspWorld, item: &BspWorld) -> u32 {
    let v_base = world.vertices.len() as u32;
    let i_base = world.indices.len() as u32;
    let t_base = world.textures.len() as i32;
    let l_base = world.lighting.len() as i32;
    let f_base = world.faces.len() as u32;
    let model_index = world.models.len() as u32;

    world.vertices.extend_from_slice(&item.vertices);
    world
        .indices
        .extend(item.indices.iter().map(|&i| i + v_base));
    world.textures.extend(item.textures.iter().cloned());
    for t in &mut world.textures[t_base as usize..] {
        t.item = model_index;
    }
    if !world.colors.is_empty() {
        for (i, &grey) in item.lighting.iter().enumerate() {
            for k in 0..3 {
                let c = if item.colors.is_empty() {
                    grey
                } else {
                    item.colors[i * 3 + k]
                };
                world.colors.push(c);
            }
        }
    }
    world.lighting.extend_from_slice(&item.lighting);
    let m0 = item.models.first().copied().unwrap_or(BspModel {
        first_face: 0,
        num_faces: item.faces.len() as u32,
    });
    for f0 in &item.faces {
        let mut f = *f0;
        f.first_index += i_base;
        if f.texture >= 0 {
            f.texture += t_base;
        }
        if f.lightofs >= 0 {
            f.lightofs += l_base;
        }
        world.faces.push(f);
    }
    world.models.push(BspModel {
        first_face: f_base + m0.first_face,
        num_faces: m0.num_faces,
    });
    model_index
}

/// Computes GLQuake-style `+0..+9` / `+a..+j` texture animation tables.
pub fn texture_anims(textures: &[WorldTexture]) -> Vec<TextureAnim> {
    let mut sets: BTreeMap<(u32, String), [BTreeMap<char, i32>; 2]> = BTreeMap::new();
    let key_of = |t: &WorldTexture| -> Option<(u32, String, char, bool)> {
        let rest = t.name.strip_prefix('+')?;
        let mut chars = rest.chars();
        let ch = chars.next()?.to_ascii_lowercase();
        let is_digit = ch.is_ascii_digit();
        let is_letter = ('a'..='j').contains(&ch);
        if !is_digit && !is_letter {
            return None;
        }
        let tail: String = chars.map(|c| c.to_ascii_lowercase()).collect();
        if tail.is_empty() {
            return None;
        }
        Some((t.item, tail, ch, is_letter))
    };
    for (i, t) in textures.iter().enumerate() {
        if let Some((item, tail, ch, letter)) = key_of(t) {
            let group = usize::from(letter);
            sets.entry((item, tail)).or_default()[group]
                .entry(ch)
                .or_insert(i as i32);
        }
    }
    let mut out = vec![TextureAnim::default(); textures.len()];
    for (i, t) in textures.iter().enumerate() {
        if let Some((item, tail, _, letter)) = key_of(t)
            && let Some(pair) = sets.get(&(item, tail))
        {
            let group = usize::from(letter);
            out[i].own = pair[group].values().copied().collect();
            out[i].other = pair[1 - group].values().copied().collect();
        }
    }
    out
}

pub fn animated_texture(a: &TextureAnim, self_tex: i32, pressed: bool, time: f64) -> i32 {
    let f = if pressed && !a.other.is_empty() {
        &a.other
    } else {
        &a.own
    };
    if f.is_empty() {
        self_tex
    } else {
        let idx = (time.max(0.0) * 5.0) as usize % f.len();
        f[idx]
    }
}

/// Extracts `sky` / `skyname` / `_sky` / `_skyname` from the `worldspawn` entity block.
pub fn map_sky(ents: &str) -> String {
    let first = ents.split('}').next().unwrap_or(ents);
    for key in ["\"sky\"", "\"skyname\"", "\"_sky\"", "\"_skyname\""] {
        if let Some(at) = first.find(key) {
            let after = &first[at + key.len()..];
            if let Some(a) = after.find('"')
                && let Some(z) = after[a + 1..].find('"')
            {
                return after[a + 1..a + 1 + z].to_string();
            }
        }
    }
    String::new()
}

/// Finds the first `info_player_start` (or else first `info_player_deathmatch`) in an entity lump.
pub fn find_spawn(ents: &str) -> Option<BspSpawn> {
    let mut start = None;
    let mut dm = None;
    let mut at = 0usize;
    while let Some(open) = ents[at..].find('{') {
        let block_start = at + open + 1;
        let Some(close) = ents[block_start..].find('}') else {
            break;
        };
        let block = &ents[block_start..block_start + close];
        at = block_start + close + 1;

        let mut cls = "";
        let mut origin = "";
        let mut angle = "";
        let mut p = 0usize;

        let quoted = |cursor: &mut usize| -> Option<&str> {
            let a = block[*cursor..].find('"')?;
            let vs = *cursor + a + 1;
            let z = block[vs..].find('"')?;
            *cursor = vs + z + 1;
            Some(&block[vs..vs + z])
        };

        while let (Some(k), Some(v)) = (quoted(&mut p), quoted(&mut p)) {
            match k {
                "classname" => cls = v,
                "origin" => origin = v,
                "angle" => angle = v,
                _ => {}
            }
        }
        if cls != "info_player_start" && cls != "info_player_deathmatch" {
            continue;
        }
        let mut nums = origin.split_whitespace();
        let (Some(x), Some(y), Some(z)) = (nums.next(), nums.next(), nums.next()) else {
            continue;
        };
        let (Ok(x), Ok(y), Ok(z)) = (x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>()) else {
            continue;
        };
        let yaw = if angle.is_empty() {
            0.0
        } else {
            angle.parse::<f32>().unwrap_or(0.0)
        };
        let s = BspSpawn {
            origin: [x, y, z],
            yaw,
        };
        if cls == "info_player_start" && start.is_none() {
            start = Some(s);
        } else if cls == "info_player_deathmatch" && dm.is_none() {
            dm = Some(s);
        }
    }
    start.or(dm)
}

/// Returns triangles belonging to sky surfaces of model 0.
pub fn sky_triangles(w: &BspWorld) -> Vec<SkyTriangle> {
    let mut out = Vec::new();
    let Some(m0) = w.models.first() else {
        return out;
    };
    for fi in m0.first_face..m0.first_face + m0.num_faces {
        let f = &w.faces[fi as usize];
        if f.texture < 0 {
            continue;
        }
        let name = &w.textures[f.texture as usize].name;
        if !name.starts_with("sky") && !name.starts_with("SKY") {
            continue;
        }
        let mut i = 0u32;
        while i + 2 < f.index_count {
            let mut tri = [0.0f32; 9];
            for (k, slot) in tri.iter_mut().enumerate() {
                let vi = w.indices[(f.first_index + i + (k as u32) / 3) as usize] as usize;
                *slot = w.vertices[vi].pos[k % 3];
            }
            out.push(tri);
            i += 3;
        }
    }
    out
}

/// Edges where two faces of `m` meet at an angle, as `[from_x, from_y, from_z, to_x, to_y, to_z]`.
/// Liquids (`*...`) and sky faces are skipped.
pub fn world_creases(w: &BspWorld, m: &BspModel) -> Vec<[f32; 6]> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    struct Part {
        from: f64,
        to: f64,
        normal: [f64; 3],
    }
    struct Line {
        dir: [f64; 3],
        base: [f64; 3],
        parts: Vec<Part>,
    }
    let mut lines: BTreeMap<[i64; 6], Line> = BTreeMap::new();
    let end_face = (m.first_face + m.num_faces).min(w.faces.len() as u32);
    for fi in m.first_face..end_face {
        let f = &w.faces[fi as usize];
        if f.index_count < 3 {
            continue;
        }
        if f.texture >= 0 && (f.texture as usize) < w.textures.len() {
            let t = &w.textures[f.texture as usize].name;
            if t.is_empty() || t.starts_with('*') || t.starts_with("sky") || t.starts_with("SKY") {
                continue;
            }
        }
        let first = w.indices[f.first_index as usize] as usize;
        let count = (f.index_count / 3 + 2) as usize;
        let at = |i: usize| -> [f64; 3] {
            let p = w.vertices[first + i % count].pos;
            [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
        };
        let mut n = [0.0f64; 3];
        for i in 0..count {
            let a = at(i);
            let b = at(i + 1);
            for (k, slot) in n.iter_mut().enumerate() {
                let i1 = (k + 1) % 3;
                let i2 = (k + 2) % 3;
                *slot += (a[i1] - b[i1]) * (a[i2] + b[i2]);
            }
        }
        let nl = dot(n, n).sqrt();
        if !nl.is_finite() || nl <= 0.0 {
            continue;
        }
        for slot in &mut n {
            *slot /= nl;
        }
        for i in 0..count {
            let a = at(i);
            let b = at(i + 1);
            let mut d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let len = dot(d, d).sqrt();
            if !len.is_finite() || len <= 0.1 {
                continue;
            }
            let big = if d[0].abs() > 0.01 * len {
                d[0]
            } else if d[1].abs() > 0.01 * len {
                d[1]
            } else {
                d[2]
            };
            let denom = if big < 0.0 { -len } else { len };
            for slot in &mut d {
                *slot /= denom;
            }
            let along = dot(a, d);
            let base = [
                a[0] - d[0] * along,
                a[1] - d[1] * along,
                a[2] - d[2] * along,
            ];
            let key = [
                (d[0] * 512.0).round() as i64,
                (d[1] * 512.0).round() as i64,
                (d[2] * 512.0).round() as i64,
                (base[0] * 2.0).round() as i64,
                (base[1] * 2.0).round() as i64,
                (base[2] * 2.0).round() as i64,
            ];
            let line = lines.entry(key).or_insert_with(|| Line {
                dir: d,
                base,
                parts: Vec::new(),
            });
            let end = dot(b, d);
            line.parts.push(Part {
                from: along.min(end),
                to: along.max(end),
                normal: n,
            });
        }
    }

    let mut out = Vec::new();
    for line in lines.values() {
        let mut stops = Vec::with_capacity(line.parts.len() * 2);
        for p in &line.parts {
            stops.push(p.from);
            stops.push(p.to);
        }
        stops.sort_by(f64::total_cmp);
        let mut from = 0.0f64;
        let mut to = -1.0f64;
        let mut put = |from: f64, to: f64| {
            if to - from < 0.5 {
                return;
            }
            let mut e = [0.0f32; 6];
            for k in 0..3 {
                e[k] = (line.base[k] + line.dir[k] * from) as f32;
                e[k + 3] = (line.base[k] + line.dir[k] * to) as f32;
            }
            out.push(e);
        };
        for pair in stops.windows(2) {
            let s0 = pair[0];
            let s1 = pair[1];
            if s1 - s0 < 0.05 {
                continue;
            }
            let middle = (s0 + s1) / 2.0;
            let mut one: Option<&Part> = None;
            let mut sharp = false;
            for p in &line.parts {
                if p.from < middle && p.to > middle {
                    if let Some(prev) = one {
                        sharp |= dot(prev.normal, p.normal) < 0.99;
                    } else {
                        one = Some(p);
                    }
                }
            }
            if !sharp {
                continue;
            }
            if s0 - to > 0.1 {
                put(from, to);
                from = s0;
            }
            to = s1;
        }
        put(from, to);
    }
    out
}

fn bright_color(t: &WorldTexture, palette: &[u8], from: f32, to: f32) -> u32 {
    let own = !t.picture.rgba.is_empty();
    let wide = if own {
        t.picture.w as usize
    } else {
        t.width as usize
    };
    let high = if own {
        t.picture.h as usize
    } else {
        t.height as usize
    };
    let all = if own {
        t.picture.rgba.len() / 4
    } else {
        t.pixels.len()
    };
    let end = all.min((to * high as f32) as usize * wide);
    let step = (wide * high / 16384).max(1) | 1;
    let mut sum = [0.0f32; 3];
    let mut seen = 0usize;
    let mut lit = 0usize;
    let mut i = (from * high as f32) as usize * wide;
    while i < end {
        let (r, g, b, shine) = if own {
            let off = i * 4;
            (
                t.picture.rgba[off],
                t.picture.rgba[off + 1],
                t.picture.rgba[off + 2],
                f32::from(t.picture.rgba[off + 3]) / 255.0,
            )
        } else {
            let idx = t.pixels[i];
            let p_off = usize::from(idx) * 3;
            let (r, g, b) = if p_off + 2 < palette.len() {
                (palette[p_off], palette[p_off + 1], palette[p_off + 2])
            } else {
                (0, 0, 0)
            };
            let s = if idx >= 224 && idx != 255 { 1.0 } else { 0.0 };
            (r, g, b, s)
        };
        let bright = (f32::from(r) + f32::from(g) + f32::from(b)) / 765.0;
        let weight = bright * bright * shine;
        seen += 1;
        if shine > 0.3 {
            lit += 1;
        }
        sum[0] += weight * f32::from(r);
        sum[1] += weight * f32::from(g);
        sum[2] += weight * f32::from(b);
        i += step;
    }
    let most = sum[0].max(sum[1]).max(sum[2]);
    if lit * 100 < seen || !most.is_finite() || most <= 0.0 {
        return 0;
    }
    let mut rgb = 0u32;
    for k in sum {
        rgb = (rgb << 8) | ((k / most * 255.0) as u32);
    }
    rgb
}

/// Extracts glowing lamp coronas from `light` wall textures of model 0 (`palette`: 768 RGB bytes).
pub fn lamps(w: &BspWorld, palette: &[u8]) -> Vec<Lamp> {
    let mut out: Vec<Lamp> = Vec::new();
    let Some(m0) = w.models.first() else {
        return out;
    };
    for fi in m0.first_face..m0.first_face + m0.num_faces {
        let f = &w.faces[fi as usize];
        if f.texture < 0 || f.index_count < 3 {
            continue;
        }
        let t = &w.textures[f.texture as usize];
        let name = t.name.to_ascii_lowercase();
        if !name.contains("light")
            || t.width == 0
            || t.height == 0
            || name.starts_with("sky")
            || name.starts_with('*')
        {
            continue;
        }
        let tw = t.width as f32;
        let th = t.height as f32;
        let two = t.height >= t.width * 4;
        let part = if two { th / 2.0 } else { th };
        let color = [
            bright_color(t, palette, 0.0, if two { 0.5 } else { 1.0 }),
            bright_color(t, palette, if two { 0.5 } else { 0.0 }, 1.0),
        ];
        let mut i = 0u32;
        while i + 2 < f.index_count {
            let a = &w.vertices[w.indices[(f.first_index + i) as usize] as usize];
            let b = &w.vertices[w.indices[(f.first_index + i + 1) as usize] as usize];
            let c = &w.vertices[w.indices[(f.first_index + i + 2) as usize] as usize];
            let us = b.st[0] - a.st[0];
            let ut = b.st[1] - a.st[1];
            let vs = c.st[0] - a.st[0];
            let vt = c.st[1] - a.st[1];
            let area = us * vt - ut * vs;
            if area.abs() < 0.01 {
                i += 3;
                continue;
            }
            let mut n = [0.0f32; 3];
            let mut len_sq = 0.0f32;
            for (k, slot) in n.iter_mut().enumerate() {
                let p = (k + 1) % 3;
                let q = (k + 2) % 3;
                *slot = (b.pos[p] - a.pos[p]) * (c.pos[q] - a.pos[q])
                    - (b.pos[q] - a.pos[q]) * (c.pos[p] - a.pos[p]);
                len_sq += *slot * *slot;
            }
            let len = len_sq.sqrt();
            let s0 = a.st[0].min(b.st[0]).min(c.st[0]);
            let s1 = a.st[0].max(b.st[0]).max(c.st[0]);
            let t0 = a.st[1].min(b.st[1]).min(c.st[1]);
            let t1 = a.st[1].max(b.st[1]).max(c.st[1]);
            let mut s = ((s0 / tw).floor() + 0.5) * tw;
            while s < s1 {
                let mut v = ((t0 / part).floor() + 0.5) * part;
                while v < t1 {
                    let x = s - a.st[0];
                    let y = v - a.st[1];
                    let g = (x * vt - y * vs) / area;
                    let h = (us * y - ut * x) / area;
                    if g >= 0.0 && h >= 0.0 && g + h <= 1.0 && len.is_finite() && len > 0.0 {
                        let pos = [
                            a.pos[0] + g * (b.pos[0] - a.pos[0]) + h * (c.pos[0] - a.pos[0]),
                            a.pos[1] + g * (b.pos[1] - a.pos[1]) + h * (c.pos[1] - a.pos[1]),
                            a.pos[2] + g * (b.pos[2] - a.pos[2]) + h * (c.pos[2] - a.pos[2]),
                        ];
                        let twice = out.iter().any(|o| {
                            (o.pos[0] - pos[0]).abs()
                                + (o.pos[1] - pos[1]).abs()
                                + (o.pos[2] - pos[2]).abs()
                                < 4.0
                        });
                        if !twice {
                            let rgb = color[((v / part).floor().abs() as usize) % 2];
                            if rgb != 0 {
                                out.push(Lamp {
                                    pos,
                                    normal: [n[0] / len, n[1] / len, n[2] / len],
                                    size: (tw * part).sqrt().mul_add(0.75, 0.0).clamp(20.0, 48.0),
                                    rgb,
                                });
                                if out.len() >= 1024 {
                                    return out;
                                }
                            }
                        }
                    }
                    v += part;
                }
                s += tw;
            }
            i += 3;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_spawn_and_sky_parsing() {
        let ents = r#"
{
"classname" "worldspawn"
"skyname" "dm6sky"
}
{
"classname" "info_player_deathmatch"
"origin" "10 20 30"
"angle" "90"
}
{
"classname" "info_player_start"
"origin" "100 200 300"
"angle" "180"
}
"#;
        assert_eq!(map_sky(ents), "dm6sky");
        assert_eq!(
            find_spawn(ents),
            Some(BspSpawn {
                origin: [100.0, 200.0, 300.0],
                yaw: 180.0
            })
        );
    }

    #[test]
    fn rejects_bsp30_and_truncated() {
        assert!(load_bsp_world(b"tiny").is_none());
        let mut bsp30 = vec![0u8; 4 + 15 * 8 + 64];
        bsp30[..4].copy_from_slice(&30u32.to_le_bytes());
        assert!(load_bsp_world(&bsp30).is_none());
    }

    #[test]
    fn loads_minimal_bsp29_triangle() {
        let mut buf = Vec::new();
        let hdr_len = 4 + 15 * 8;
        buf.resize(hdr_len, 0);
        buf[..4].copy_from_slice(&29u32.to_le_bytes());
        let set_lump = |b: &mut [u8], idx: usize, ofs: u32, len: u32| {
            b[4 + idx * 8..8 + idx * 8].copy_from_slice(&ofs.to_le_bytes());
            b[8 + idx * 8..12 + idx * 8].copy_from_slice(&len.to_le_bytes());
        };
        // Vertices: 3 points
        let v_ofs = buf.len() as u32;
        for p in [[0.0f32, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 64.0, 0.0]] {
            for c in p {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        set_lump(&mut buf, LUMP_VERTEXES, v_ofs, 36);
        // Edges: 3 edges
        let e_ofs = buf.len() as u32;
        for [a, b] in [[0u16, 1], [1, 2], [2, 0]] {
            buf.extend_from_slice(&a.to_le_bytes());
            buf.extend_from_slice(&b.to_le_bytes());
        }
        set_lump(&mut buf, LUMP_EDGES, e_ofs, 12);
        // Surfedges: 0, 1, 2
        let se_ofs = buf.len() as u32;
        for se in [0i32, 1, 2] {
            buf.extend_from_slice(&se.to_le_bytes());
        }
        set_lump(&mut buf, LUMP_SURFEDGES, se_ofs, 12);
        // Texinfo: 1 entry (40 bytes)
        let ti_ofs = buf.len() as u32;
        let mut ti = [0u8; 40];
        ti[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        ti[20..24].copy_from_slice(&1.0f32.to_le_bytes());
        ti[32..36].copy_from_slice(&(-1i32).to_le_bytes());
        buf.extend_from_slice(&ti);
        set_lump(&mut buf, LUMP_TEXINFO, ti_ofs, 40);
        // Face: 1 BSP29 face (20 bytes)
        let f_ofs = buf.len() as u32;
        let mut face = [0u8; 20];
        face[4..8].copy_from_slice(&0i32.to_le_bytes()); // first_edge
        face[8..10].copy_from_slice(&3u16.to_le_bytes()); // num_edges
        face[10..12].copy_from_slice(&0u16.to_le_bytes()); // texinfo
        face[12..16].copy_from_slice(&[255; 4]);
        face[16..20].copy_from_slice(&(-1i32).to_le_bytes()); // lightofs
        buf.extend_from_slice(&face);
        set_lump(&mut buf, LUMP_FACES, f_ofs, 20);
        // Model: 1 model (64 bytes)
        let m_ofs = buf.len() as u32;
        let mut model = [0u8; 64];
        model[56..60].copy_from_slice(&0i32.to_le_bytes());
        model[60..64].copy_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&model);
        set_lump(&mut buf, LUMP_MODELS, m_ofs, 64);

        let w = load_bsp_world(&buf);
        assert!(w.is_some());
        let Some(w) = w else { return };
        assert_eq!(w.models.len(), 1);
        assert_eq!(w.faces.len(), 1);
        assert_eq!(w.vertices.len(), 3);
        assert_eq!(w.indices, vec![0, 1, 2]);
    }
}
