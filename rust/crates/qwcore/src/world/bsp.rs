//! What is drawn of a map: every model of a BSP29, BSP2 or 2PSB file as triangles, in the units of the map.

use std::ops::Range;

use super::extras::Extras;
use super::lumps::*;
use super::{BadMap, Vec3};
use crate::scan::Scan;

/// Grids are made over these, so no corner may be farther out: twice the largest world there is.
const MAX_COORD: f32 = 65536.0;
/// The most texels of a texture along each side.
const MAX_TEXTURE: u32 = 4096;
/// The most luxels of a face along each side.
const MAX_LUXELS: i64 = 1024;
/// `texinfo` flag: sky or water, without a lightmap.
const SPECIAL: u32 = 1;

/// Sent to the GPU as it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub at: Vec3,
    /// In texels.
    pub texel: [f32; 2],
    /// In luxels from the corner of the face's lightmap; + 0.5 is the middle of one.
    pub luxel: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Of [`World::indices`]: a fan, so its corners are in a row in [`World::vertices`].
    pub indices: Range<u32>,
    /// Of [`World::textures`].
    pub texture: Option<usize>,
    /// Size of the lightmap in luxels; 0 = none, drawn at full brightness.
    pub lightmap: [u16; 2],
    /// Where in [`World::lighting`]; `None` with a lightmap of 1x1 = black.
    pub light: Option<usize>,
    /// 255 = no more.
    pub styles: [u8; 4],
    pub flags: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texture {
    pub name: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Palette numbers of the full size; empty when the map does not have them.
    pub pixels: Vec<u8>,
    /// The model of [`World::append`] that it came with; 0 = the map's own.
    pub item: u32,
}

/// Where a player appears, and which way they look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spawn {
    pub origin: Vec3,
    pub yaw: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub faces: Vec<Face>,
    pub textures: Vec<Texture>,
    /// Grey luxels, as stored.
    pub lighting: Vec<u8>,
    /// The same luxels in red, green and blue; empty = the map has only grey light.
    pub colors: Vec<u8>,
    /// Of [`World::faces`]; the first is the world, the others are its doors, lifts...
    pub models: Vec<Range<usize>>,
    /// The camera when nobody plays.
    pub spawn: Option<Spawn>,
    /// The pictures of the sky that the map was made for; empty = it does not say.
    pub sky: Vec<u8>,
    /// Empty until [`Extras::of`] fills it.
    pub extras: Extras,
}

/// The lumps that faces are made of.
struct Parts<'a> {
    wide: bool,
    faces: Records<'a>,
    surfedges: Records<'a>,
    edges: Records<'a>,
    vertexes: Records<'a>,
    texinfo: Records<'a>,
    planes: Option<Records<'a>>,
}

/// One record of the faces, whatever the format.
struct RawFace {
    plane: i64,
    back: bool,
    edges: Range<usize>,
    texinfo: usize,
    styles: [u8; 4],
    light: Option<usize>,
}

impl World {
    pub fn load(file: &[u8]) -> Result<World, BadMap> {
        let lumps = Lumps::open(file)?;
        let wide = lumps.wide();
        let parts = Parts {
            wide,
            faces: lumps.records(FACES, if wide { 28 } else { 20 })?,
            surfedges: lumps.records(SURFEDGES, 4)?,
            edges: lumps.records(EDGES, if wide { 8 } else { 4 })?,
            vertexes: lumps.records(VERTEXES, 12)?,
            texinfo: lumps.records(TEXINFO, 40)?,
            planes: lumps.records(PLANES, 20).ok(),
        };
        let lighting = lumps.get(LIGHTING)?;
        let models = lumps.records(MODELS, 64)?;
        if models.len() == 0 {
            return Err(BadMap::Missing("models"));
        }
        let mut world = World {
            textures: read_textures(lumps.get(TEXTURES)?)?,
            lighting: lighting.to_vec(),
            colors: read_colors(&lumps, lighting.len()).to_vec(),
            ..Default::default()
        };
        for model in models.iter() {
            let faces = range(i32_at(model, 56), i32_at(model, 60), parts.faces.len())
                .ok_or(BadMap::OutOfRange("face"))?;
            let first = world.faces.len();
            // The models of real maps share no faces; refusing it keeps the work at one pass over them.
            if first + faces.len() > parts.faces.len() {
                return Err(BadMap::Invalid("model: it shares faces"));
            }
            for face in faces {
                world.add_face(&parts, face)?;
            }
            world.models.push(first..world.faces.len());
        }
        if let Ok(entities) = lumps.get(ENTITIES) {
            let text = entities.split(|&c| c == 0).next().unwrap_or_default();
            world.spawn = find_spawn(text);
            world.sky = map_sky(text).to_vec();
        }
        Ok(world)
    }

    /// The light in colour of a `.lit` file (QLIT version 1). False, and nothing changed, when it is not one or was made
    /// for another map.
    pub fn read_lit(&mut self, lit: &[u8]) -> bool {
        let Some(colors) = lit.strip_prefix(b"QLIT\x01\0\0\0") else {
            return false;
        };
        if self.lighting.is_empty() || colors.len() != self.lighting.len() * 3 {
            return false;
        }
        self.colors = colors.to_vec();
        true
    }

    /// Adds the first model of `other`, a box of ammo or health in a map of its own, as one more model of this one. Before the
    /// lightmaps are put together. Returns its number.
    pub fn append(&mut self, other: &World) -> usize {
        let model = self.models.len();
        let (vertices, indices) = (self.vertices.len() as u32, self.indices.len() as u32);
        let (textures, light) = (self.textures.len(), self.lighting.len());
        self.vertices.extend(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|i| i + vertices));
        self.textures.extend(other.textures.iter().map(|t| Texture {
            item: model as u32,
            ..t.clone()
        }));
        if !self.colors.is_empty() {
            if other.colors.is_empty() {
                let grey = other.lighting.iter().flat_map(|&l| [l; 3]);
                self.colors.extend(grey);
            } else {
                self.colors.extend(&other.colors);
            }
        }
        self.lighting.extend(&other.lighting);
        let first = self.faces.len();
        let wanted = other.models.first().cloned().unwrap_or(0..0);
        self.faces.extend(other.faces[wanted].iter().map(|f| Face {
            indices: f.indices.start + indices..f.indices.end + indices,
            texture: f.texture.map(|t| t + textures),
            light: f.light.map(|l| l + light),
            ..f.clone()
        }));
        self.models.push(first..self.faces.len());
        model
    }

    fn add_face(&mut self, parts: &Parts<'_>, index: usize) -> Result<(), BadMap> {
        let raw = parts.face(index)?;
        let info = parts
            .texinfo
            .get(raw.texinfo)
            .ok_or(BadMap::OutOfRange("texinfo"))?;
        let flags = u32_at(info, 36);
        let mut corners = raw
            .edges
            .clone()
            .map(|e| parts.corner(e, info))
            .collect::<Result<Vec<_>, _>>()?;

        let mut lightmap = [0; 2];
        let mut light = None;
        if flags & SPECIAL == 0 {
            if let Some(at) = raw.light {
                let (size, first) = luxels(&corners)?;
                let styles = raw.styles.iter().take_while(|&&s| s != 255).count();
                let need = usize::from(size[0]) * usize::from(size[1]) * styles;
                if self.lighting.len().checked_sub(at).is_none_or(|n| n < need) {
                    return Err(BadMap::OutOfRange("luxel"));
                }
                for v in &mut corners {
                    v.luxel = [0, 1].map(|a| v.texel[a] / 16.0 - first[a] + 0.5);
                }
                lightmap = size;
                light = Some(at);
            } else if !self.lighting.is_empty() {
                // no light reaches it in a map that is lit: black, not at full brightness
                lightmap = [1, 1];
                corners.iter_mut().for_each(|v| v.luxel = [0.5; 2]);
            }
        }

        // The plane says which side shows, as in Quake; the corners go clockwise seen from there, here too in a map that
        // has them the other way.
        let plane = usize::try_from(raw.plane).ok();
        if let Some(plane) = plane.and_then(|p| parts.planes?.get(p)) {
            let area = area_along(&corners, vec3_at(plane, 0));
            if if raw.back { area < 0.0 } else { area > 0.0 } {
                corners.reverse();
            }
        }
        let first = self.indices.len() as u32;
        let base = self.vertices.len() as u32;
        for k in 1..corners.len() as u32 - 1 {
            self.indices.extend([base, base + k, base + k + 1]);
        }
        self.vertices.extend(corners);
        let texture = usize::try_from(i32_at(info, 32)).ok();
        self.faces.push(Face {
            indices: first..self.indices.len() as u32,
            texture: texture.filter(|&t| t < self.textures.len()),
            lightmap,
            light,
            styles: raw.styles,
            flags,
        });
        Ok(())
    }
}

/// `count` entries from `first` on, when a table of `len` has them all.
fn range(first: i32, count: i32, len: usize) -> Option<Range<usize>> {
    let first = usize::try_from(first).ok()?;
    let end = first.checked_add(usize::try_from(count).ok()?)?;
    (end <= len).then_some(first..end)
}

impl Parts<'_> {
    fn face(&self, index: usize) -> Result<RawFace, BadMap> {
        let f = self.faces.get(index).ok_or(BadMap::OutOfRange("face"))?;
        let short = |at| i32::from(u16_at(f, at));
        let (plane, back, first, count, texinfo, rest) = if self.wide {
            let [plane, back, first, count, texinfo] = [0, 4, 8, 12, 16].map(|at| i32_at(f, at));
            (plane, back, first, count, texinfo, 20)
        } else {
            (short(0), short(2), i32_at(f, 4), short(8), short(10), 12)
        };
        if count < 3 {
            return Err(BadMap::Invalid("face: fewer than three corners"));
        }
        Ok(RawFace {
            plane: plane.into(),
            back: back != 0,
            edges: range(first, count, self.surfedges.len()).ok_or(BadMap::OutOfRange("edge"))?,
            texinfo: usize::try_from(texinfo).map_err(|_| BadMap::OutOfRange("texinfo"))?,
            styles: u32_at(f, rest).to_le_bytes(),
            light: usize::try_from(i32_at(f, rest + 4)).ok(),
        })
    }

    /// The corner that an edge of a face starts at. A number below 0 is the edge from its end to its start.
    fn corner(&self, surfedge: usize, info: &[u8]) -> Result<Vertex, BadMap> {
        let number = self
            .surfedges
            .get(surfedge)
            .map(|s| i32_at(s, 0))
            .ok_or(BadMap::OutOfRange("edge"))?;
        let edge = self
            .edges
            .get(number.unsigned_abs() as usize)
            .ok_or(BadMap::OutOfRange("edge"))?;
        let end = usize::from(number < 0);
        let vertex = if self.wide {
            u32_at(edge, end * 4) as usize
        } else {
            u16_at(edge, end * 2).into()
        };
        let vertex = self.vertexes.get(vertex);
        let at = vec3_at(vertex.ok_or(BadMap::OutOfRange("vertex"))?, 0);
        if !at.iter().all(|c| c.abs() <= MAX_COORD) {
            return Err(BadMap::Invalid("vertex: too far out"));
        }
        // Quake works the extents out in double precision; floats here shift the luxels of maps far out.
        let texel = [0, 16].map(|axis| {
            let v = [0, 4, 8, 12].map(|k| f64::from(f32_at(info, axis + k)));
            let [x, y, z] = at.map(f64::from);
            (x * v[0] + y * v[1] + z * v[2] + v[3]) as f32
        });
        Ok(Vertex {
            at,
            texel,
            luxel: [0.0; 2],
        })
    }
}

/// Size of a face's lightmap, and the luxel it starts at.
fn luxels(corners: &[Vertex]) -> Result<([u16; 2], [f32; 2]), BadMap> {
    let bad = BadMap::Invalid("lightmap: too large");
    let mut size = [0; 2];
    let mut first = [0.0; 2];
    for a in 0..2 {
        let along = || corners.iter().map(|v| v.texel[a]);
        let (min, max) = (along().fold(1e30, f32::min), along().fold(-1e30, f32::max));
        if !(min.abs() < 1e9 && max.abs() < 1e9) {
            return Err(bad);
        }
        let start = (min / 16.0).floor() as i64;
        let count = (max / 16.0).ceil() as i64 - start + 1;
        if !(1..=MAX_LUXELS).contains(&count) {
            return Err(bad);
        }
        size[a] = count as u16;
        first[a] = start as f32;
    }
    Ok((size, first))
}

/// Twice the area of a face along a normal: positive when its corners go counterclockwise seen from there.
fn area_along(corners: &[Vertex], normal: Vec3) -> f64 {
    let mut area = 0.0;
    for (i, a) in corners.iter().enumerate() {
        let (a, b) = (
            a.at.map(f64::from),
            corners[(i + 1) % corners.len()].at.map(f64::from),
        );
        for (k, n) in normal.into_iter().enumerate() {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            area += f64::from(n) * (a[i] * b[j] - a[j] * b[i]);
        }
    }
    area
}

fn read_textures(lump: &[u8]) -> Result<Vec<Texture>, BadMap> {
    let Some((count, offsets)) = lump.split_first_chunk() else {
        return Ok(Vec::new());
    };
    let count = usize::try_from(i32::from_le_bytes(*count)).ok();
    let count = count
        .filter(|&n| n <= offsets.len() / 4)
        .ok_or(BadMap::OutOfRange("texture"))?;
    let (offsets, _) = offsets.as_chunks();
    offsets[..count]
        .iter()
        .map(
            |&offset| match usize::try_from(i32::from_le_bytes(offset)) {
                Ok(at) => read_texture(lump.get(at..).unwrap_or_default()),
                Err(_) => Ok(Texture::default()), // -1 marks a missing one
            },
        )
        .collect()
}

/// A miptex; `data` goes to the end of the lump.
fn read_texture(data: &[u8]) -> Result<Texture, BadMap> {
    let header: &[u8; 40] = data.first_chunk().ok_or(BadMap::OutOfRange("texture"))?;
    let name = header[..16].split(|&c| c == 0).next().unwrap_or_default();
    let (width, height) = (u32_at(header, 16), u32_at(header, 20));
    if width > MAX_TEXTURE || height > MAX_TEXTURE {
        return Err(BadMap::Invalid("texture: too large"));
    }
    let pixels = match u32_at(header, 24) {
        0 => None,
        at => data
            .get(at as usize..)
            .and_then(|rest| rest.get(..(width * height) as usize)),
    };
    Ok(Texture {
        name: name.to_vec(),
        width,
        height,
        pixels: pixels.unwrap_or_default().to_vec(),
        item: 0,
    })
}

/// The light in colour inside the map: BSPX has more lumps after the last one, by name.
fn read_colors<'a>(lumps: &Lumps<'a>, luxels: usize) -> &'a [u8] {
    let after = lumps.after();
    let Some(directory) = after.strip_prefix(b"BSPX").filter(|d| d.len() >= 4) else {
        return &[];
    };
    if luxels == 0 {
        return &[];
    }
    let count = u32_at(directory, 0) as usize;
    let mut colors: &[u8] = &[];
    for entry in directory[4..].as_chunks::<32>().0.iter().take(count) {
        let name = entry[..24].split(|&c| c == 0).next();
        let (at, size) = (u32_at(entry, 24) as usize, u32_at(entry, 28) as usize);
        if name == Some(b"RGBLIGHTING") && size == luxels * 3 {
            let data = lumps.file().get(at..).and_then(|rest| rest.get(..size));
            colors = data.unwrap_or(colors);
        }
    }
    colors
}

/// Takes the next quoted text off a block of entities.
fn quoted<'a>(text: &mut &'a [u8]) -> Option<&'a [u8]> {
    let mut parts = text.splitn(3, |&c| c == b'"');
    let (_, inside, rest) = (parts.next()?, parts.next()?, parts.next()?);
    *text = rest;
    Some(inside)
}

/// The first `info_player_start` of an entity lump, else the first `info_player_deathmatch`.
pub fn find_spawn(mut entities: &[u8]) -> Option<Spawn> {
    let mut deathmatch = None;
    while let Some(start) = entities.iter().position(|&c| c == b'{') {
        let body = &entities[start + 1..];
        let Some(end) = body.iter().position(|&c| c == b'}') else {
            break;
        };
        entities = &body[end + 1..];
        let mut block = &body[..end];
        let (mut class, mut origin, mut angle) = (&b""[..], &b""[..], &b""[..]);
        while let Some(key) = quoted(&mut block)
            && let Some(value) = quoted(&mut block)
        {
            match key {
                b"classname" => class = value,
                b"origin" => origin = value,
                b"angle" => angle = value,
                _ => {}
            }
        }
        if !matches!(class, b"info_player_start" | b"info_player_deathmatch") {
            continue;
        }
        let mut s = Scan(origin);
        let (Some(x), Some(y), Some(z)) = (s.float(), s.float(), s.float()) else {
            continue;
        };
        let spawn = Spawn {
            origin: [x, y, z],
            yaw: Scan(angle).leading_float().unwrap_or(0.0),
        };
        if class == b"info_player_start" {
            return Some(spawn);
        }
        deathmatch = deathmatch.or(Some(spawn));
    }
    deathmatch
}

/// `sky` or `skyname` of worldspawn, which is the first block.
fn map_sky(entities: &[u8]) -> &[u8] {
    let first = entities.split(|&c| c == b'}').next().unwrap_or_default();
    for key in [
        &b"\"sky\""[..],
        b"\"skyname\"",
        b"\"_sky\"",
        b"\"_skyname\"",
    ] {
        let at = first.windows(key.len()).position(|w| w == key);
        if let Some(at) = at
            && let Some(value) = quoted(&mut &first[at + key.len()..])
        {
            return value;
        }
    }
    &[]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A face of 64x32 texels with a 5x3 lightmap and a texture of 16x16.
    fn map() -> Vec<u8> {
        let floats = |v: &[f32]| -> Vec<u8> { v.iter().flat_map(|f| f.to_le_bytes()).collect() };
        let ints = |v: &[i32]| -> Vec<u8> { v.iter().flat_map(|i| i.to_le_bytes()).collect() };
        let shorts = |v: &[u16]| -> Vec<u8> { v.iter().flat_map(|i| i.to_le_bytes()).collect() };
        let mut lumps = [const { Vec::new() }; LUMPS];
        lumps[ENTITIES] = b"{\"classname\" \"worldspawn\" \"sky\" \"dusk\"}\n\
            {\"classname\" \"info_player_deathmatch\" \"origin\" \"1 2 3\"}\n\
            {\"classname\" \"info_player_start\" \"origin\" \"4 5 6\" \"angle\" \"90\"}\0"
            .to_vec();
        lumps[PLANES] = [floats(&[0.0, 0.0, 1.0, 0.0]), ints(&[2])].concat();
        lumps[TEXTURES] = [ints(&[2, 12, -1]), b"wall\0\0\0\0\0\0\0\0\0\0\0\0".to_vec()].concat();
        lumps[TEXTURES].extend(ints(&[16, 16, 40, 0, 0, 0]));
        lumps[TEXTURES].extend(0..=255);
        lumps[VERTEXES] = floats(&[
            0.0, 0.0, 0.0, 0.0, 32.0, 0.0, 64.0, 32.0, 0.0, 64.0, 0.0, 0.0,
        ]);
        lumps[TEXINFO] = floats(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        lumps[TEXINFO].extend(ints(&[0, 0]));
        lumps[FACES] = [
            shorts(&[0, 0]),
            ints(&[0]),
            shorts(&[4, 0]),
            vec![0, 255, 255, 255],
            ints(&[0]),
        ]
        .concat();
        lumps[LIGHTING] = (0..15).map(|i| i * 10).collect();
        lumps[EDGES] = shorts(&[0, 0, 0, 1, 1, 2, 3, 2, 3, 0]);
        lumps[SURFEDGES] = ints(&[1, 2, -3, 4]);
        lumps[MODELS] = vec![0; 56];
        lumps[MODELS].extend(ints(&[0, 1]));
        let mut file = vec![29, 0, 0, 0];
        let mut at = 4 + LUMPS * 8;
        for lump in &lumps {
            file.extend(ints(&[at as i32, lump.len() as i32]));
            at += lump.len();
        }
        file.extend(lumps.concat());
        file
    }

    #[test]
    fn a_face_with_its_light_and_texture() {
        let w = World::load(&map()).unwrap();
        assert!(w.models.len() == 1 && w.models[0] == (0..1));
        assert_eq!(w.indices, [0, 1, 2, 0, 2, 3]);
        let f = &w.faces[0];
        assert_eq!((f.lightmap, f.light, f.texture), ([5, 3], Some(0), Some(0)));
        assert_eq!(w.vertices[2].texel, [64.0, 32.0]);
        assert_eq!(w.vertices[2].luxel, [4.5, 2.5]);
        assert_eq!(
            (&w.textures[0].name[..], w.textures[0].pixels[255]),
            (&b"wall"[..], 255)
        );
        assert_eq!(w.textures[1], Texture::default());
        let spawn = w.spawn.unwrap();
        assert_eq!((spawn.origin, spawn.yaw), ([4.0, 5.0, 6.0], 90.0));
        assert_eq!(w.sky, b"dusk");
    }

    #[test]
    fn corners_go_the_way_the_plane_says() {
        let mut file = map();
        let faces = u32_at(&file, 4 + FACES * 8) as usize;
        file[faces + 2] = 1; // seen from the back
        let w = World::load(&file).unwrap();
        assert_eq!(w.vertices[0].at, [64.0, 0.0, 0.0]);
    }

    #[test]
    fn a_dark_face_of_a_lit_map_is_black() {
        let mut file = map();
        let faces = u32_at(&file, 4 + FACES * 8) as usize;
        file[faces + 16..faces + 20].fill(255);
        let f = &World::load(&file).unwrap().faces[0];
        assert_eq!((f.lightmap, f.light), ([1, 1], None));
    }

    #[test]
    fn light_in_colour() {
        let mut w = World::load(&map()).unwrap();
        let rgb: Vec<u8> = (0..45).collect();
        let lit = [b"QLIT\x01\0\0\0", &rgb[..]].concat();
        assert!(!w.read_lit(&lit[..lit.len() - 1]) && w.colors.is_empty());
        assert!(w.read_lit(&lit) && w.colors == rgb);

        let mut file = map();
        file.resize(file.len().next_multiple_of(4), 0);
        file.extend(b"BSPX\x01\0\0\0RGBLIGHTING\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let at = file.len() as u32 + 8;
        file.extend([at, 45].iter().flat_map(|v| v.to_le_bytes()));
        file.extend(&rgb);
        assert_eq!(World::load(&file).unwrap().colors, rgb);
        file.pop();
        assert!(World::load(&file).unwrap().colors.is_empty());
    }

    #[test]
    fn cut_and_changed_maps() {
        let file = map();
        for end in 0..file.len() {
            assert!(World::load(&file[..end]).is_err());
        }
        for at in 0..file.len() {
            for value in [0x7f, 0x80, 0xff] {
                let mut file = file.clone();
                file[at] = value;
                _ = World::load(&file);
            }
        }
    }
}
