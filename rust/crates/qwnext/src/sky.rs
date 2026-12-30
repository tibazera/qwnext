//! `r_skyname`: a sky of six pictures, read beside the frames.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use qwcore::client::look::Look;
use qwcore::fs::Vfs;
use qwcore::world::image::{self, Picture};
use qwrender::{Box6, Renderer};

/// The side of the largest picture that is shown.
const LARGEST: u32 = 2048;
/// Of a cube, +x -x +y -y +z -z.
const SIDES: [&str; 6] = ["ft", "bk", "up", "dn", "rt", "lf"];

/// The one of a map.
#[derive(Default)]
pub struct Sky {
    /// `None`: nothing asked of the renderer yet, which may still have that of the last map.
    shown: Option<String>,
    coming: Option<JoinHandle<Option<Box6>>>,
}

fn halved(p: &Picture) -> Picture {
    let [w, h] = p.size;
    let size = p.size.map(|n| (n / 2).max(1));
    let mut rgba = Vec::with_capacity(size[0] as usize * size[1] as usize * 4);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let at = |dx: u32, dy: u32| {
                let (x, y) = ((2 * x + dx).min(w - 1), (2 * y + dy).min(h - 1));
                (y as usize * w as usize + x as usize) * 4
            };
            let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            for k in 0..4 {
                let sum: u32 = four.iter().map(|i| u32::from(p.rgba[i + k])).sum();
                rgba.push((sum / 4) as u8);
            }
        }
    }
    Picture { size, rgba }
}

/// The six in one size, each cut to a square by leaving texels out.
fn joined(sides: [Picture; 6]) -> Option<Box6> {
    let least = |p: &Picture| p.size[0].min(p.size[1]);
    let side = sides.iter().map(least).max().filter(|&n| n > 0)?;
    let n = side as usize;
    let faces = sides.map(|p| {
        let [w, h] = p.size.map(|n| n as usize);
        let from = p.rgba.as_chunks::<4>().0;
        let texels = (0..n * n).flat_map(|i| from[i / n * h / n * w + i % n * w / n]);
        texels.collect()
    });
    Some(Box6 { side, faces })
}

fn read(vfs: &Vfs, name: &str) -> Option<Box6> {
    if name.is_empty() || name.contains(['.', '/', '\\']) {
        return None;
    }
    let one = |side: &str| {
        let places = ["env/", "gfx/env/"].map(|f| ["", "_"].map(|b| format!("{f}{name}{b}{side}")));
        let mut found = places.iter().flatten().find_map(|stem| {
            let read = |end: &str| image::load(&vfs.read(format!("{stem}{end}"))?);
            [".tga", ".png"].into_iter().find_map(read)
        })?;
        while found.size[0].min(found.size[1]) > LARGEST {
            found = halved(&found);
        }
        (found.size.iter().all(|&n| n > 0)).then_some(found)
    };
    let all: Option<Vec<_>> = SIDES.iter().map(|side| one(side)).collect();
    joined(all?.try_into().ok()?)
}

impl Sky {
    /// Once for each frame. `map`: what the map asks for. Returns the name that the player asked for and that is not there.
    pub fn frame(
        &mut self,
        look: &Look,
        map: &[u8],
        (base, game): (&Path, &[u8]),
        r: &mut Renderer,
    ) -> Result<Option<String>, qwrender::Error> {
        if self.coming.is_none() {
            let map = String::from_utf8_lossy(map);
            let wanted = look.finish.sky_of(&map);
            if self.shown.as_deref() == Some(wanted) {
                return Ok(None);
            }
            self.shown = Some(wanted.to_owned());
            if wanted.is_empty() {
                r.set_sky(None)?;
                return Ok(None);
            }
            let (base, game) = (PathBuf::from(base), game.to_vec());
            let name = wanted.to_owned();
            let work = move || read(&Vfs::new(base, &game), &name);
            self.coming = Some(std::thread::spawn(work));
        }
        let Some(job) = self.coming.take_if(|c| c.is_finished()) else {
            return Ok(None);
        };
        // a thread that failed found nothing
        let sky = job.join().ok().flatten();
        let missing = sky.is_none();
        r.set_sky(sky)?;
        let asked = self.shown.clone().filter(|s| *s == look.finish.sky_name);
        Ok(asked.filter(|_| missing))
    }

    /// Until it is there, for a picture.
    pub fn wait(
        &mut self,
        look: &Look,
        map: &[u8],
        place: (&Path, &[u8]),
        r: &mut Renderer,
    ) -> Result<(), qwrender::Error> {
        loop {
            self.frame(look, map, place, r)?;
            if self.coming.is_none() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sides_become_squares_of_one_size() {
        let picture = |size: [u32; 2], v: u8| Picture {
            size,
            rgba: vec![v; (size[0] * size[1] * 4) as usize],
        };
        let sides = [1, 2, 3, 4, 5, 6].map(|v| picture([2, if v == 1 { 4 } else { 1 }], v));
        let sky = joined(sides).unwrap();
        assert_eq!(sky.side, 2);
        assert!(sky.faces.iter().all(|f| f.len() == 16));
        assert_eq!((sky.faces[0][0], sky.faces[5][15]), (1, 6));
        assert_eq!(halved(&picture([5, 3], 9)).size, [2, 1]);
        assert!(joined([(); 6].map(|()| picture([0, 0], 0))).is_none());
    }
}
