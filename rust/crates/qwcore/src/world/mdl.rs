//! Quake MDL (alias), MD3, SPR sprite, and 8-bit PCX player skin loaders matching `src/world/mdl.cpp`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Not a Quake flag: marks a sprite frame built by [`load_spr_frames`]
/// (drawn facing the camera, palette index 255 transparent).
pub const MDL_SPRITE_FLAG: u32 = 1u32 << 31;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MdlVertex {
    /// Model space position (`scale * packed + translate`).
    pub pos: [f32; 3],
    /// Texels; onseam back-face corners already shifted by half the skin width.
    pub st: [f32; 2],
    /// Octahedral normal, outwards and smooth across skin seams; computed by [`weld`].
    pub normal: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MdlModel {
    pub flags: u32,
    pub skin_width: u32,
    pub skin_height: u32,
    pub skin: Vec<u8>,
    pub more_skins: Vec<Vec<u8>>,
    pub verts_per_pose: u32,
    pub indices: Vec<u32>,
    pub poses: Vec<MdlVertex>,
    pub frame_first_pose: Vec<u32>,
    pub frame_num_poses: Vec<u32>,
    pub frame_times: Vec<Vec<f32>>,
}

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
    ok: bool,
}

impl<'a> Rd<'a> {
    fn new(d: &'a [u8]) -> Self {
        Self { d, p: 0, ok: true }
    }

    fn have(&mut self, n: usize) -> bool {
        match self.p.checked_add(n) {
            Some(end) if end <= self.d.len() => true,
            _ => {
                self.ok = false;
                false
            }
        }
    }

    fn i32(&mut self) -> i32 {
        if !self.have(4) {
            return 0;
        }
        let v = i32::from_le_bytes([
            self.d[self.p],
            self.d[self.p + 1],
            self.d[self.p + 2],
            self.d[self.p + 3],
        ]);
        self.p += 4;
        v
    }

    fn f32(&mut self) -> f32 {
        f32::from_bits(self.i32() as u32)
    }

    fn skip(&mut self, n: usize) {
        if self.have(n) {
            self.p += n;
        }
    }
}

fn le_u16(d: &[u8], off: usize) -> Option<u32> {
    let s = d.get(off..off.checked_add(2)?)?;
    Some(u32::from(u16::from_le_bytes([s[0], s[1]])))
}

fn le_i16(d: &[u8], off: usize) -> Option<i16> {
    let s = d.get(off..off.checked_add(2)?)?;
    Some(i16::from_le_bytes([s[0], s[1]]))
}

/// Player skin from an 8-bit PCX (`skins/NAME.pcx`): decoded into `w * h` palette indices,
/// cropped or padded with `0`. Returns `None` on malformed, non-8-bit, or >= 320x200 files.
pub fn load_pcx_skin(data: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    if data.len() < 128 || data[0] != 0x0a || data[2] != 1 || data[3] != 8 || data[65] != 1 {
        return None;
    }
    let xmin = le_u16(data, 4)?;
    let ymin = le_u16(data, 6)?;
    let xmax = le_u16(data, 8)?;
    let ymax = le_u16(data, 10)?;
    let stride = le_u16(data, 66)?;
    if xmax < xmin || ymax < ymin || xmax >= 320 || ymax >= 200 {
        return None;
    }
    let pw = xmax - xmin + 1;
    let ph = ymax - ymin + 1;
    if stride < pw {
        return None;
    }
    let out_len = (w as usize).checked_mul(h as usize)?;
    let mut out = vec![0u8; out_len];
    let mut at = 128usize;
    for y in 0..ph {
        let mut x = 0u32;
        while x < stride {
            let mut c = *data.get(at)?;
            at += 1;
            let mut run = 1u32;
            if (c & 0xc0) == 0xc0 {
                run = u32::from(c & 0x3f);
                c = *data.get(at)?;
                at += 1;
            }
            while run > 0 && x < stride {
                if x < pw && x < w && y < h {
                    out[(y as usize) * (w as usize) + (x as usize)] = c;
                }
                run -= 1;
                x += 1;
            }
        }
    }
    Some(out)
}

/// Loads a Quake 3 model (MD3 version 15), joining all surfaces and returning `(model, skin_file)`.
pub fn load_md3(data: &[u8]) -> Option<(MdlModel, String)> {
    let mut r = Rd::new(data);
    let at = |p: usize, id: &[u8; 4]| {
        p.checked_add(108).is_some_and(|e| e <= data.len()) && &data[p..p + 4] == id
    };
    if !at(0, b"IDP3") {
        return None;
    }
    r.p = 4;
    if r.i32() != 15 {
        return None;
    }
    r.skip(64);
    let flags = (r.i32() as u32) & !MDL_SPRITE_FLAG;
    let frames = r.i32();
    r.skip(4); // tags
    let surfaces = r.i32();
    r.skip(4 + 4 + 4); // skins, frames, tags offsets
    let mut surface = r.i32() as u32 as usize;
    if !r.ok || !(1..=1024).contains(&frames) || !(1..=32).contains(&surfaces) {
        return None;
    }
    let frames_usize = frames as usize;
    let mut poses: Vec<Vec<MdlVertex>> = vec![Vec::new(); frames_usize];
    let mut total = 0usize;
    let mut skin_file = String::new();

    for _ in 0..surfaces {
        if !at(surface, b"IDP3") {
            return None;
        }
        r.p = surface + 72;
        let n = r.i32();
        let shaders = r.i32();
        let verts = r.i32();
        let tris = r.i32();
        let tri_pos = surface.checked_add(r.i32() as u32 as usize)?;
        let shader_pos = surface.checked_add(r.i32() as u32 as usize)?;
        let st_pos = surface.checked_add(r.i32() as u32 as usize)?;
        let xyz_pos = surface.checked_add(r.i32() as u32 as usize)?;
        surface = surface.checked_add(r.i32() as u32 as usize)?;
        if !r.ok || n != frames || !(1..=65536).contains(&verts) || !(1..=65536).contains(&tris) {
            return None;
        }
        let tris_usize = tris as usize;
        let verts_usize = verts as usize;
        let added = tris_usize.checked_mul(3)?.checked_mul(frames_usize)?;
        total = total.checked_add(added)?;
        if total > (1usize << 24) {
            return None;
        }
        r.p = tri_pos;
        if !r.have(tris_usize.checked_mul(12)?) {
            return None;
        }
        r.p = st_pos;
        if !r.have(verts_usize.checked_mul(8)?) {
            return None;
        }
        r.p = xyz_pos;
        if !r.have(verts_usize.checked_mul(8)?.checked_mul(frames_usize)?) {
            return None;
        }
        if skin_file.is_empty()
            && shaders > 0
            && shader_pos.checked_add(64).is_some_and(|e| e <= data.len())
        {
            let slice = &data[shader_pos..shader_pos + 64];
            let end = slice.iter().position(|&b| b == 0).unwrap_or(64);
            skin_file = String::from_utf8_lossy(&slice[..end]).into_owned();
        }
        for c in 0..tris_usize * 3 {
            r.p = tri_pos + c * 4;
            let v = r.i32();
            if v < 0 || v >= verts {
                return None;
            }
            let v_usize = v as usize;
            r.p = st_pos + v_usize * 8;
            let st0 = r.f32();
            let st1 = r.f32();
            for (f, pose) in poses.iter_mut().enumerate() {
                let q = xyz_pos + (f * verts_usize + v_usize) * 8;
                let pos = [
                    f32::from(le_i16(data, q)?) / 64.0,
                    f32::from(le_i16(data, q + 2)?) / 64.0,
                    f32::from(le_i16(data, q + 4)?) / 64.0,
                ];
                pose.push(MdlVertex {
                    pos,
                    st: [st0, st1],
                    normal: [0.0, 0.0],
                });
            }
        }
    }

    let verts_per_pose = poses.first().map_or(0, |p| p.len() as u32);
    let mut flat_poses = Vec::with_capacity(frames_usize.saturating_mul(verts_per_pose as usize));
    let mut frame_first_pose = Vec::with_capacity(frames_usize);
    let mut frame_num_poses = Vec::with_capacity(frames_usize);
    let mut frame_times = Vec::with_capacity(frames_usize);
    for (f, pose) in poses.into_iter().enumerate() {
        flat_poses.extend(pose);
        frame_first_pose.push(f as u32);
        frame_num_poses.push(1);
        frame_times.push(Vec::new());
    }

    Some((
        MdlModel {
            flags,
            skin_width: 1,
            skin_height: 1,
            skin: vec![15],
            more_skins: Vec::new(),
            verts_per_pose,
            indices: Vec::new(),
            poses: flat_poses,
            frame_first_pose,
            frame_num_poses,
            frame_times,
        },
        skin_file,
    ))
}

/// Loads a Quake sprite (IDSP version 1) as one single-pose quad model per frame.
pub fn load_spr_frames(data: &[u8]) -> Option<Vec<MdlModel>> {
    if data.len() < 36 || &data[..4] != b"IDSP" {
        return None;
    }
    let mut r = Rd::new(data);
    r.p = 4;
    if r.i32() != 1 {
        return None;
    }
    r.skip(4 + 4 + 8); // type, radius, max width/height
    let num_frames = r.i32();
    r.skip(8); // beam length, synctype
    if !r.ok || !(1..=1024).contains(&num_frames) {
        return None;
    }

    let mut out = Vec::new();
    let mut read_picture = |r: &mut Rd<'_>, keep: bool| -> bool {
        let ox = r.i32();
        let oy = r.i32();
        let w = r.i32();
        let h = r.i32();
        if !r.ok || w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            return false;
        }
        let Some(px_len) = (w as usize).checked_mul(h as usize) else {
            return false;
        };
        let Some(end) = r.p.checked_add(px_len) else {
            return false;
        };
        if end > data.len() {
            return false;
        }
        if keep {
            let left = ox as f32;
            let right = left + w as f32;
            let up = oy as f32;
            let down = up - h as f32;
            let wf = w as f32;
            let hf = h as f32;
            let c = [
                MdlVertex {
                    pos: [0.0, -left, up],
                    st: [0.0, 0.0],
                    normal: [0.0, 0.0],
                },
                MdlVertex {
                    pos: [0.0, -right, up],
                    st: [wf, 0.0],
                    normal: [0.0, 0.0],
                },
                MdlVertex {
                    pos: [0.0, -right, down],
                    st: [wf, hf],
                    normal: [0.0, 0.0],
                },
                MdlVertex {
                    pos: [0.0, -left, down],
                    st: [0.0, hf],
                    normal: [0.0, 0.0],
                },
            ];
            out.push(MdlModel {
                flags: MDL_SPRITE_FLAG,
                skin_width: w as u32,
                skin_height: h as u32,
                skin: data[r.p..end].to_vec(),
                more_skins: Vec::new(),
                verts_per_pose: 6,
                indices: Vec::new(),
                poses: vec![c[0], c[1], c[2], c[0], c[2], c[3]],
                frame_first_pose: vec![0],
                frame_num_poses: vec![1],
                frame_times: vec![Vec::new()],
            });
        }
        r.p = end;
        true
    };

    for _ in 0..num_frames {
        let frame_type = r.i32();
        if !r.ok {
            return None;
        }
        if frame_type == 0 {
            if !read_picture(&mut r, true) {
                return None;
            }
        } else {
            let n = r.i32();
            if !r.ok || !(1..=1024).contains(&n) {
                return None;
            }
            r.skip(4 * (n as usize));
            for i in 0..n {
                if !read_picture(&mut r, i == 0) {
                    return None;
                }
            }
        }
    }
    Some(out)
}

/// Loads a Quake MDL alias model (IDPO version 6).
pub fn load_mdl(data: &[u8]) -> Option<MdlModel> {
    if data.len() < 84 || &data[..4] != b"IDPO" {
        return None;
    }
    let mut r = Rd::new(data);
    r.p = 4;
    if r.i32() != 6 {
        return None;
    }
    let scale = [r.f32(), r.f32(), r.f32()];
    let translate = [r.f32(), r.f32(), r.f32()];
    r.skip(4 + 12); // radius, eye position
    let num_skins = r.i32();
    let sw = r.i32();
    let sh = r.i32();
    let nv = r.i32();
    let nt = r.i32();
    let nf = r.i32();
    r.skip(4); // synctype
    let flags = r.i32();
    r.skip(4); // size
    if !r.ok
        || num_skins < 1
        || !(1..=4096).contains(&sw)
        || !(1..=4096).contains(&sh)
        || !(1..=65536).contains(&nv)
        || !(1..=65536).contains(&nt)
        || !(1..=4096).contains(&nf)
    {
        return None;
    }

    let mut m = MdlModel {
        flags: flags as u32,
        skin_width: sw as u32,
        skin_height: sh as u32,
        ..MdlModel::default()
    };
    let skin_bytes = (sw as usize).checked_mul(sh as usize)?;

    for s in 0..num_skins {
        let skin_type = r.i32();
        let mut count = 1i32;
        if skin_type != 0 {
            count = r.i32();
            if !(1..=256).contains(&count) {
                return None;
            }
            r.skip((count as usize).checked_mul(4)?);
        }
        let need = skin_bytes.checked_mul(count as usize)?;
        if !r.have(need) {
            return None;
        }
        let first_skin = data[r.p..r.p + skin_bytes].to_vec();
        if s == 0 {
            m.skin = first_skin;
        } else {
            m.more_skins.push(first_skin);
        }
        r.p += need;
    }

    #[derive(Clone, Copy)]
    struct St {
        onseam: i32,
        s: i32,
        t: i32,
    }
    let mut st = Vec::with_capacity(nv as usize);
    for _ in 0..nv {
        st.push(St {
            onseam: r.i32(),
            s: r.i32(),
            t: r.i32(),
        });
    }

    struct Tri {
        front: i32,
        v: [usize; 3],
    }
    let mut tris = Vec::with_capacity(nt as usize);
    for _ in 0..nt {
        let front = r.i32();
        let mut v = [0usize; 3];
        for slot in &mut v {
            let idx = r.i32();
            if idx < 0 || idx >= nv {
                return None;
            }
            *slot = idx as usize;
        }
        tris.push(Tri { front, v });
    }
    if !r.ok {
        return None;
    }
    m.verts_per_pose = (nt as u32) * 3;
    let nv_bytes = (nv as usize).checked_mul(4)?;
    let half_sw = (sw / 2) as f32;

    let read_pose = |r: &mut Rd<'_>, poses: &mut Vec<MdlVertex>| -> bool {
        r.skip(8 + 16); // bboxmin, bboxmax, name
        if !r.have(nv_bytes) {
            return false;
        }
        let v = &data[r.p..r.p + nv_bytes];
        for t in &tris {
            for &vi in &t.v {
                let pv = &v[vi * 4..vi * 4 + 4];
                let pos = [
                    scale[0] * f32::from(pv[0]) + translate[0],
                    scale[1] * f32::from(pv[1]) + translate[1],
                    scale[2] * f32::from(pv[2]) + translate[2],
                ];
                let s = st[vi];
                let u = s.s as f32
                    + if t.front == 0 && s.onseam != 0 {
                        half_sw
                    } else {
                        0.0
                    }
                    + 0.5;
                let w = s.t as f32 + 0.5;
                poses.push(MdlVertex {
                    pos,
                    st: [u, w],
                    normal: [0.0, 0.0],
                });
            }
        }
        r.p += nv_bytes;
        true
    };

    for _ in 0..nf {
        let frame_type = r.i32();
        m.frame_first_pose
            .push((m.poses.len() / m.verts_per_pose as usize) as u32);
        if frame_type == 0 {
            if !read_pose(&mut r, &mut m.poses) {
                return None;
            }
            m.frame_num_poses.push(1);
            m.frame_times.push(Vec::new());
        } else {
            let n = r.i32();
            if !(1..=256).contains(&n) {
                return None;
            }
            r.skip(8); // group bboxmin, bboxmax
            let mut times = Vec::with_capacity(n as usize);
            for _ in 0..n {
                times.push(r.f32());
            }
            for _ in 0..n {
                if !read_pose(&mut r, &mut m.poses) {
                    return None;
                }
            }
            m.frame_num_poses.push(n as u32);
            m.frame_times.push(times);
        }
        if !r.ok {
            return None;
        }
    }

    let mut skin = std::mem::take(&mut m.skin);
    pad_skin(&m, &mut skin);
    m.skin = skin;
    let mut more_skins = std::mem::take(&mut m.more_skins);
    for s in &mut more_skins {
        pad_skin(&m, s);
    }
    m.more_skins = more_skins;
    Some(m)
}

/// Fills unused skin texels with the color of the nearest triangle texel (BFS flood fill).
pub fn pad_skin(m: &MdlModel, skin: &mut [u8]) {
    let w = m.skin_width as i32;
    let h = m.skin_height as i32;
    if w <= 0 || h <= 0 || skin.len() != (w as usize) * (h as usize) {
        return;
    }
    let mut used = vec![false; skin.len()];
    let mut queue = Vec::new();
    let mut work = 0usize;
    let corners = if m.indices.is_empty() {
        m.verts_per_pose as usize
    } else {
        m.indices.len()
    };
    if corners > m.poses.len() && m.indices.is_empty() {
        return;
    }
    let get_st = |i: usize| -> [f32; 2] {
        let idx = if m.indices.is_empty() {
            i
        } else {
            m.indices[i] as usize
        };
        m.poses[idx].st
    };

    let mut t = 0usize;
    while t + 2 < corners {
        let a = get_st(t);
        let b = get_st(t + 1);
        let c = get_st(t + 2);
        let x0 = (a[0].min(b[0]).min(c[0]) - 1.0).clamp(0.0, (w - 1) as f32) as i32;
        let x1 = (a[0].max(b[0]).max(c[0]) + 1.0).clamp(0.0, (w - 1) as f32) as i32;
        let y0 = (a[1].min(b[1]).min(c[1]) - 1.0).clamp(0.0, (h - 1) as f32) as i32;
        let y1 = (a[1].max(b[1]).max(c[1]) + 1.0).clamp(0.0, (h - 1) as f32) as i32;
        work = work.saturating_add(((x1 - x0 + 1) as usize).saturating_mul((y1 - y0 + 1) as usize));
        if work > (1usize << 25) {
            return;
        }
        let side = if (b[0] - a[0]) * (c[1] - a[1]) < (b[1] - a[1]) * (c[0] - a[0]) {
            -1.0f32
        } else {
            1.0f32
        };
        for y in y0..=y1 {
            for x in x0..=x1 {
                let mut inside = true;
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    let ex = q[0] - p[0];
                    let ey = q[1] - p[1];
                    inside &= side * (ex * (y as f32 + 0.5 - p[1]) - ey * (x as f32 + 0.5 - p[0]))
                        >= -0.75 * ex.hypot(ey);
                }
                if inside {
                    let idx = (y * w + x) as usize;
                    if !used[idx] {
                        used[idx] = true;
                        queue.push(idx);
                    }
                }
            }
        }
        t += 3;
    }

    let mut at = 0usize;
    let wu = w as usize;
    let hu = h as usize;
    while at < queue.len() {
        let i = queue[at];
        at += 1;
        let x = i % wu;
        let y = i / wu;
        let neighbors = [
            (x > 0, i.wrapping_sub(1)),
            (x + 1 < wu, i + 1),
            (y > 0, i.wrapping_sub(wu)),
            (y + 1 < hu, i + wu),
        ];
        for (ok, j) in neighbors {
            if ok && !used[j] {
                skin[j] = skin[i];
                used[j] = true;
                queue.push(j);
            }
        }
    }
}

/// Encodes a 3D unit vector into a 2D octahedral representation.
pub fn pack_normal(n: [f32; 3]) -> [f32; 2] {
    let sum = n[0].abs() + n[1].abs() + n[2].abs();
    if !sum.is_finite() || sum <= 0.0 {
        return [0.0, 0.0];
    }
    let x = n[0] / sum;
    let y = n[1] / sum;
    if n[2] >= 0.0 {
        [x, y]
    } else {
        [
            (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 },
            (1.0 - x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 },
        ]
    }
}

/// Decodes a 2D octahedral normal back to a 3D unit vector.
pub fn unpack_normal(input: [f32; 2]) -> [f32; 3] {
    let mut n = [input[0], input[1], 1.0 - input[0].abs() - input[1].abs()];
    let t = (-n[2]).max(0.0);
    for slot in &mut n[..2] {
        *slot += if *slot >= 0.0 { -t } else { t };
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 0.0 {
        for slot in &mut n {
            *slot /= len;
        }
    }
    n
}

fn find_normals(m: &mut MdlModel) {
    let n = m.verts_per_pose as usize;
    if n == 0 {
        return;
    }
    let mut key = vec![14_695_981_039_346_656_037u64; n];
    for (p, vert) in m.poses.iter().enumerate() {
        let bits = [
            vert.pos[0].to_bits(),
            vert.pos[1].to_bits(),
            vert.pos[2].to_bits(),
        ];
        let k = &mut key[p % n];
        for b in bits {
            *k = (*k ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
            *k ^= *k >> 29;
        }
    }
    let mut seen: HashMap<u64, usize> = HashMap::new();
    let mut place = Vec::with_capacity(n);
    for &k in &key {
        let next = seen.len();
        let id = *seen.entry(k).or_insert(next);
        place.push(id);
    }
    let mut sum = vec![[0.0f32; 3]; seen.len()];
    let mut side = 0.0f32;
    let mut p = 0usize;
    while p + n <= m.poses.len() {
        sum.fill([0.0; 3]);
        let mut volume = 0.0f64;
        // An open mesh can change winding relative to the origin as it moves.
        let mut mid = [0.0; 3];
        for v in &m.poses[p..p + n] {
            for (x, c) in mid.iter_mut().zip(v.pos) {
                *x += f64::from(c) / n as f64;
            }
        }
        let mut t = 0usize;
        while t + 2 < m.indices.len() {
            let ia = m.indices[t] as usize;
            let ib = m.indices[t + 1] as usize;
            let ic = m.indices[t + 2] as usize;
            let a = m.poses[p + ia].pos;
            let b = m.poses[p + ib].pos;
            let c = m.poses[p + ic].pos;
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            volume += (f64::from(a[0]) - mid[0]) * f64::from(cross[0])
                + (f64::from(a[1]) - mid[1]) * f64::from(cross[1])
                + (f64::from(a[2]) - mid[2]) * f64::from(cross[2]);
            for q in [ia, ib, ic] {
                let s = &mut sum[place[q]];
                s[0] += cross[0];
                s[1] += cross[1];
                s[2] += cross[2];
            }
            t += 3;
        }
        if side == 0.0 {
            side = if volume < 0.0 { -1.0 } else { 1.0 };
        }
        for (i, &pl) in place.iter().enumerate() {
            let s = sum[pl];
            m.poses[p + i].normal = pack_normal([s[0] * side, s[1] * side, s[2] * side]);
        }
        p += n;
    }
}

/// Joins corners that share identical position and texture coordinates in every pose,
/// populating `m.indices` and computing smooth octahedral normals.
pub fn weld(m: &mut MdlModel) {
    let n = m.verts_per_pose as usize;
    if n == 0 || !m.indices.is_empty() || !m.poses.len().is_multiple_of(n) {
        return;
    }
    let mut key = vec![14_695_981_039_346_656_037u64; n];
    for (p, vert) in m.poses.iter().enumerate() {
        let bits = [
            vert.pos[0].to_bits(),
            vert.pos[1].to_bits(),
            vert.pos[2].to_bits(),
            vert.st[0].to_bits(),
            vert.st[1].to_bits(),
        ];
        let k = &mut key[p % n];
        for b in bits {
            *k = (*k ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
            *k ^= *k >> 29;
        }
    }
    let mut seen: HashMap<u64, u32> = HashMap::new();
    let mut keep = Vec::new();
    m.indices.reserve(n);
    for (i, &k) in key.iter().enumerate() {
        let next = keep.len() as u32;
        let idx = *seen.entry(k).or_insert_with(|| {
            keep.push(i);
            next
        });
        m.indices.push(idx);
    }
    let pose_count = m.poses.len() / n;
    let mut welded = Vec::with_capacity(pose_count * keep.len());
    for pose_i in 0..pose_count {
        let base = pose_i * n;
        for &i in &keep {
            welded.push(m.poses[base + i]);
        }
    }
    m.poses = welded;
    m.verts_per_pose = keep.len() as u32;
    find_normals(m);
}

fn keep_triangles<F: Fn(usize) -> bool>(m: &mut MdlModel, fits: F) {
    let n = m.verts_per_pose as usize;
    let mut keep = Vec::new();
    let mut i = 0usize;
    while i + 2 < n {
        if fits(i) {
            keep.extend_from_slice(&[i, i + 1, i + 2]);
        }
        i += 3;
    }
    let mut left = Vec::new();
    if n > 0 {
        let mut p = 0usize;
        while p + n <= m.poses.len() {
            for &idx in &keep {
                left.push(m.poses[p + idx]);
            }
            p += n;
        }
    }
    m.verts_per_pose = keep.len() as u32;
    m.poses = left;
}

/// Removes weapon muzzle flash triangles that jump far forward between pose 0 and pose 1.
pub fn drop_flash(m: &mut MdlModel) {
    let n = m.verts_per_pose as usize;
    if n < 6 || !m.indices.is_empty() || m.poses.len() < 2 * n {
        return;
    }
    let mut part: Vec<usize> = (0..n).collect();
    let find_root = |part: &mut [usize], mut i: usize| -> usize {
        while part[i] != i {
            let p = part[i];
            part[i] = part[p];
            i = p;
        }
        i
    };
    let mut at: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    for (i, pose) in m.poses.iter().enumerate().take(n) {
        let p = pose.pos;
        let key = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
        let other = *at.entry(key).or_insert(i);
        let ri = find_root(&mut part, i);
        let ro = find_root(&mut part, other);
        part[ri] = ro;
        if i % 3 != 0 {
            let ri2 = find_root(&mut part, i);
            part[ri2] = i - i % 3;
        }
    }
    let mut moved: BTreeMap<usize, (f64, u32)> = BTreeMap::new();
    for i in 0..n {
        let r = find_root(&mut part, i);
        let e = moved.entry(r).or_insert((0.0, 0));
        e.0 += f64::from(m.poses[n + i].pos[0] - m.poses[i].pos[0]);
        e.1 += 1;
    }
    let Some((_, &(gun_sum, gun_count))) = moved.iter().max_by_key(|(_, (_, cnt))| *cnt) else {
        return;
    };
    let gun_avg = gun_sum / f64::from(gun_count);
    let mut flash = BTreeSet::new();
    for (&r, &(sum, cnt)) in &moved {
        if sum / f64::from(cnt) - gun_avg > 12.0 {
            flash.insert(r);
        }
    }
    if !flash.is_empty() {
        let roots: Vec<usize> = (0..n).map(|i| find_root(&mut part, i)).collect();
        keep_triangles(m, |i| !flash.contains(&roots[i]));
    }
}

/// Removes every triangle that has any corner sampling a fullbright texel (`>= 224`).
pub fn drop_fullbright(m: &mut MdlModel) {
    let sw = m.skin_width as usize;
    let sh = m.skin_height as usize;
    if sw == 0 || sh == 0 || m.skin.len() < sw * sh {
        return;
    }
    let skin = m.skin.clone();
    let lit = |v: &MdlVertex| -> bool {
        let x = v.st[0].clamp(0.0, (sw - 1) as f32) as usize;
        let y = v.st[1].clamp(0.0, (sh - 1) as f32) as usize;
        skin[y * sw + x] >= 224
    };
    let poses = m.poses.clone();
    keep_triangles(m, |i| {
        !lit(&poses[i]) && !lit(&poses[i + 1]) && !lit(&poses[i + 2])
    });
}

/// Pose index for `frame` at time `t` (group frames animate by their cumulative intervals).
/// Out-of-range frames fall back to frame `0`.
pub fn mdl_pose(m: &MdlModel, frame: i32, t: f64) -> u32 {
    let f = if frame < 0 || (frame as usize) >= m.frame_first_pose.len() {
        0usize
    } else {
        frame as usize
    };
    let Some(&first) = m.frame_first_pose.get(f) else {
        return 0;
    };
    let n = m.frame_num_poses.get(f).copied().unwrap_or(0);
    if n <= 1 {
        return first;
    }
    let times = &m.frame_times[f];
    let Some(&total) = times.last() else {
        return first;
    };
    if !total.is_finite() || total <= 0.0 {
        return first;
    }
    let local = t % f64::from(total);
    for (i, &end) in times.iter().enumerate().take(n as usize) {
        if local < f64::from(end) {
            return first + i as u32;
        }
    }
    first + n - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_pack_unpack_round_trips() {
        for v in [
            [1.0f32, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.577_350_3, -0.577_350_3, -0.577_350_3],
        ] {
            let p = pack_normal(v);
            let u = unpack_normal(p);
            for k in 0..3 {
                assert!((u[k] - v[k]).abs() < 1e-4, "mismatch {u:?} vs {v:?}");
            }
        }
    }

    #[test]
    fn pcx_skin_decodes_rle_and_rejects_oversize() {
        let mut pcx = vec![0u8; 128];
        pcx[0] = 0x0a;
        pcx[2] = 1;
        pcx[3] = 8;
        pcx[65] = 1;
        // xmin=0, ymin=0, xmax=3 (w=4), ymax=1 (h=2), stride=4
        pcx[8..10].copy_from_slice(&3u16.to_le_bytes());
        pcx[10..12].copy_from_slice(&1u16.to_le_bytes());
        pcx[66..68].copy_from_slice(&4u16.to_le_bytes());
        // Row 0: 4 bytes of value 7 (RLE 0xC4, 7)
        pcx.extend_from_slice(&[0xc4, 7]);
        // Row 1: literal 1, 2, 3, 4
        pcx.extend_from_slice(&[1, 2, 3, 4]);
        let skin = load_pcx_skin(&pcx, 4, 2);
        assert_eq!(skin, Some(vec![7, 7, 7, 7, 1, 2, 3, 4]));

        // Reject 320x200+ limit
        pcx[8..10].copy_from_slice(&320u16.to_le_bytes());
        assert_eq!(load_pcx_skin(&pcx, 4, 2), None);
    }

    #[test]
    fn rejects_invalid_headers() {
        assert_eq!(load_mdl(b"NOPE"), None);
        assert_eq!(load_md3(b"NOPE"), None);
        assert_eq!(load_spr_frames(b"NOPE"), None);
        assert_eq!(load_pcx_skin(b"NOPE", 4, 4), None);
    }
}
