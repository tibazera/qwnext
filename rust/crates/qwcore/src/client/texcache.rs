//! QTX1 texture cache and BC7 mode 6 mip chains.
use crate::world::{Picture, picture::Packed, textures::halved};
use std::sync::atomic::{AtomicBool, Ordering};

const WEIGHTS: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];
const MAGIC: u32 = 0x31585451;
const NEAREST: [usize; 65] = {
    let mut n = [0; 65];
    let mut w = 0;
    while w <= 64 {
        let mut i = 1;
        while i < 16 {
            if (WEIGHTS[i] - w as i32).abs() < (WEIGHTS[n[w]] - w as i32).abs() {
                n[w] = i
            }
            i += 1;
        }
        w += 1;
    }
    n
};

// Endpoints include the shared low bit of each colour.
fn try_ends(px: &[[u8; 4]; 16], ends: [[i32; 4]; 2]) -> (i32, [usize; 16]) {
    let [from, to] = ends;
    let way: [i32; 4] = std::array::from_fn(|k| to[k] - from[k]);
    let square = way.iter().map(|d| d * d).sum::<i32>();
    let scale = if square == 0 { 0. } else { 64. / square as f32 };
    let mut sum = 0;
    let index = px.map(|c| {
        let dot = (0..4)
            .map(|k| (i32::from(c[k]) - from[k]) * way[k])
            .sum::<i32>();
        let i = NEAREST[((dot as f32 * scale + 0.5) as i32).clamp(0, 64) as usize];
        for k in 0..4 {
            let d = i32::from(c[k]) - (from[k] + ((way[k] * WEIGHTS[i] + 32) >> 6));
            sum += d * d;
        }
        i
    });
    (sum, index)
}

fn pack_block(px: &[[u8; 4]; 16]) -> [u8; 16] {
    let mut mean = [0f32; 4];
    for c in px {
        for k in 0..4 {
            mean[k] += c[k] as f32 / 16.;
        }
    }
    let mut cov = [[0f32; 4]; 4];
    for c in px {
        for a in 0..4 {
            for b in 0..4 {
                cov[a][b] += (c[a] as f32 - mean[a]) * (c[b] as f32 - mean[b]);
            }
        }
    }
    let mut axis = [1., 1., 1., 0.5];
    for _ in 0..6 {
        let v = cov.map(|row| row.iter().zip(axis).fold(0f32, |s, (a, b)| s + a * b));
        let most = v.into_iter().map(f32::abs).fold(0., f32::max);
        if most < 1e-6 {
            break;
        }
        axis = v.map(|a| a / most);
    }
    let length = axis.iter().map(|x| x * x).sum::<f32>();
    let (mut low, mut high) = (0f32, 0f32);
    for c in px {
        let at = (0..4).fold(0., |s, k| s + (c[k] as f32 - mean[k]) * axis[k]);
        low = low.min(at / length);
        high = high.max(at / length);
    }
    let mut ends: [[f32; 4]; 2] =
        [low, high].map(|x| std::array::from_fn(|k| mean[k] + x * axis[k]));
    let mut best = [[0; 4]; 2];
    let mut index = [0; 16];
    let mut error = i32::MAX;
    for round in 0..2 {
        for p in 0..4 {
            let e = std::array::from_fn(|s| {
                let bit = (p >> s) & 1;
                ends[s].map(|x| (((x - bit as f32) / 2.).round() as i32).clamp(0, 127) * 2 + bit)
            });
            let (d, trial) = try_ends(px, e);
            if d < error {
                error = d;
                best = e;
                index = trial;
            }
        }
        if round != 0 || error == 0 {
            break;
        }
        // Refit the two endpoints to the chosen interpolation steps.
        let (mut aa, mut ab, mut bb) = (0., 0., 0.);
        let (mut ax, mut bx) = ([0.; 4], [0.; 4]);
        for (c, i) in px.iter().zip(index) {
            let b = WEIGHTS[i] as f32 / 64.;
            let a = 1. - b;
            aa += a * a;
            ab += a * b;
            bb += b * b;
            for k in 0..4 {
                ax[k] += a * c[k] as f32;
                bx[k] += b * c[k] as f32;
            }
        }
        let det = aa * bb - ab * ab;
        if det.abs() < 1e-4 {
            break;
        }
        for k in 0..4 {
            ends[0][k] = (ax[k] * bb - bx[k] * ab) / det;
            ends[1][k] = (bx[k] * aa - ax[k] * ab) / det;
        }
    }
    if index[0] > 7 {
        best.swap(0, 1);
        index = index.map(|i| 15 - i);
    }
    let mut bits = 64u128;
    let mut at = 7;
    let mut put = |v: i32, n: u32| {
        bits |= (v as u128) << at;
        at += n;
    };
    for k in 0..4 {
        for end in best {
            put(end[k] >> 1, 7)
        }
    }
    for end in best {
        put(end[0] & 1, 1)
    }
    for (t, i) in index.into_iter().enumerate() {
        put(i as i32, if t == 0 { 3 } else { 4 })
    }
    bits.to_le_bytes()
}

pub fn unpack_bc7_block(block: [u8; 16]) -> [u8; 64] {
    let mut bits = u128::from_le_bytes(block) >> 7;
    let mut take = |n: u32| {
        let x = bits & ((1u128 << n) - 1);
        bits >>= n;
        x as i32
    };
    let mut ends = [[0; 4]; 2];
    for k in 0..4 {
        for end in &mut ends {
            end[k] = take(7) << 1;
        }
    }
    for end in &mut ends {
        let p = take(1);
        for x in end {
            *x |= p;
        }
    }
    let mut out = [0; 64];
    for (t, c) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let w = WEIGHTS[take(if t == 0 { 3 } else { 4 }) as usize];
        for k in 0..4 {
            c[k] = ((ends[0][k] * (64 - w) + ends[1][k] * w + 32) >> 6) as u8;
        }
    }
    out
}
fn smaller(p: &Picture) -> Picture {
    if p.w.min(p.h) > 1 {
        return halved(p);
    }
    let mut out = Picture {
        w: (p.w / 2).max(1),
        h: (p.h / 2).max(1),
        ..Default::default()
    };
    for pair in p.rgba.as_chunks::<8>().0 {
        for k in 0..4 {
            out.rgba
                .push((u16::from(pair[k]) + u16::from(pair[k + 4])).div_ceil(2) as u8)
        }
    }
    out
}
pub fn bc7_size(mut w: u32, mut h: u32) -> usize {
    if w.min(h) == 0 || w.max(h) > 8192 {
        return 0;
    }
    let mut size = 0;
    loop {
        size += (w.div_ceil(4) * h.div_ceil(4) * 16) as usize;
        if w == 1 && h == 1 {
            return size;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
}
pub fn pack_bc7(p: &Picture, stop: Option<&AtomicBool>) -> Vec<u8> {
    let size = bc7_size(p.w, p.h);
    if size == 0 || p.rgba.len() != (p.w * p.h * 4) as usize {
        return vec![];
    }
    let mut out = Vec::with_capacity(size);
    let mut kept;
    let mut level = p;
    loop {
        for y in (0..level.h).step_by(4) {
            if stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
                return out;
            }
            for x in (0..level.w).step_by(4) {
                let px = std::array::from_fn(|i| {
                    let row = (y + i as u32 / 4).min(level.h - 1);
                    let col = (x + i as u32 % 4).min(level.w - 1);
                    let at = ((row * level.w + col) * 4) as usize;
                    std::array::from_fn(|k| level.rgba[at + k])
                });
                out.extend(pack_block(&px));
            }
        }
        if level.w == 1 && level.h == 1 {
            return out;
        }
        kept = smaller(level);
        level = &kept;
    }
}

pub struct Source {
    pub file: Vec<u8>,
    pub luma: Option<Vec<u8>>,
    pub limit: u32,
}
impl Source {
    pub fn key(&self) -> u64 {
        const MUL: u64 = 0xff51afd7ed558ccd;
        let mut h = 0x9e3779b97f4a7c15 ^ u64::from(MAGIC) ^ (u64::from(self.limit) << 32);
        for bytes in std::iter::once(&self.file).chain(self.luma.as_ref()) {
            h = (h ^ bytes.len() as u64).wrapping_mul(MUL);
            let (words, tail) = bytes.as_chunks::<8>();
            for v in words
                .iter()
                .copied()
                .map(u64::from_le_bytes)
                .chain(tail.iter().copied().map(u64::from))
            {
                h = (h ^ v).wrapping_mul(MUL);
                h ^= h >> 32;
            }
        }
        h
    }
}

use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicUsize, mpsc},
    thread,
    time::{Duration, SystemTime},
};

fn trim(dir: &Path) -> io::Result<()> {
    let mut files = vec![];
    let mut total = 0u64;
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.len() != 16 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        match path.extension().and_then(|s| s.to_str()) {
            Some("tmp") => {
                let _ = fs::remove_file(path);
            }
            Some("qtx") => {
                if let Ok(m) = entry.metadata() {
                    total = total.saturating_add(m.len());
                    files.push((m.modified()?, m.len(), path));
                }
            }
            _ => {}
        }
    }
    files.sort();
    for (_, size, path) in files {
        if total <= 4 << 30 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size
        }
    }
    Ok(())
}

fn make(
    dir: &Path,
    key: u64,
    s: Source,
    stop: &AtomicBool,
    available: fn(&Path) -> io::Result<u64>,
) -> io::Result<()> {
    let Some(mut p) = crate::world::textures::open_picture(&s.file, s.luma.as_deref(), s.limit)
    else {
        return Ok(());
    };
    let packed = pack_bc7(&p, Some(stop));
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let (w, h) = (p.w, p.h);
    while p.w.max(p.h) > 256 {
        p = smaller(&p);
    }
    if available(dir)? < 2 << 30 {
        return Ok(());
    }
    let path = dir.join(format!("{key:016x}.qtx"));
    let part = path.with_extension("tmp");
    let mut f = fs::File::create_new(&part)?;
    let result = (|| {
        for word in [MAGIC, w, h, p.w, p.h] {
            f.write_all(&word.to_le_bytes())?;
        }
        f.write_all(&p.rgba)?;
        f.write_all(&packed)?;
        f.flush()?;
        drop(f);
        fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

pub struct TextureCache {
    dir: PathBuf,
    asked: Mutex<HashSet<u64>>,
    send: Option<mpsc::Sender<(u64, Source)>>,
    pending: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
}
impl TextureCache {
    /// The platform supplies free space in bytes for the cache volume.
    pub fn open(dir: &Path, available: fn(&Path) -> io::Result<u64>) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        trim(dir)?;
        let (send, recv) = mpsc::channel();
        let recv = Arc::new(Mutex::new(recv));
        let mut cache = Self {
            dir: dir.into(),
            asked: Mutex::default(),
            send: Some(send),
            pending: Arc::default(),
            stop: Arc::default(),
            workers: vec![],
        };
        let count = (thread::available_parallelism().map_or(1, usize::from) / 4).clamp(1, 4);
        for _ in 0..count {
            let (recv, stop, pending, dir) = (
                recv.clone(),
                cache.stop.clone(),
                cache.pending.clone(),
                dir.to_owned(),
            );
            cache.workers.push(thread::Builder::new().spawn(move || {
                loop {
                    let job = match recv.lock() {
                        Ok(rx) => rx.recv(),
                        Err(_) => break,
                    };
                    let Ok((key, s)) = job else { break };
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = make(&dir, key, s, &stop, available);
                    pending.fetch_sub(1, Ordering::Release);
                }
            })?);
        }
        Ok(cache)
    }
    pub fn waiting(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }
    pub fn want(&self, key: u64, s: Source) {
        if let Ok(mut asked) = self.asked.lock()
            && asked.insert(key)
            && let Some(tx) = &self.send
        {
            self.pending.fetch_add(1, Ordering::Relaxed);
            if tx.send((key, s)).is_err() {
                self.pending.fetch_sub(1, Ordering::Release);
            }
        }
    }
    pub fn find(&self, key: u64) -> Option<Picture> {
        let path = self.dir.join(format!("{key:016x}.qtx"));
        let mut f = fs::File::open(&path).ok()?;
        let meta = f.metadata().ok()?;
        let mut head = [[0; 4]; 5];
        f.read_exact(head.as_flattened_mut()).ok()?;
        let [magic, pw, ph, w, h] = head.map(u32::from_le_bytes);
        let size = bc7_size(pw, ph);
        if magic != MAGIC
            || size == 0
            || w.min(h) == 0
            || w.max(h) > 256
            || meta.len() != 20 + u64::from(w * h * 4) + size as u64
        {
            return None;
        }
        let mut rgba = vec![0; (w * h * 4) as usize];
        let mut bc7 = vec![0; size];
        f.read_exact(&mut rgba).ok()?;
        f.read_exact(&mut bc7).ok()?;
        if meta
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(86400))
        {
            let _ = fs::OpenOptions::new()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(SystemTime::now()));
        }
        Some(Picture {
            w,
            h,
            rgba,
            packed: Some(Packed { w: pw, h: ph, bc7 }),
        })
    }
}
impl Drop for TextureCache {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.send.take();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_row() {
        let p = Picture {
            w: 9,
            h: 1,
            rgba: vec![128; 36],
            ..Default::default()
        };
        let blocks = pack_bc7(&p, None);
        assert_eq!(blocks.len(), 96);
        for b in blocks.as_chunks::<16>().0 {
            assert_eq!(unpack_bc7_block(*b), [128; 64]);
        }
        assert!(pack_bc7(&p, Some(&AtomicBool::new(true))).is_empty());
    }
}
