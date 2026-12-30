//! The art of the packs, read while the map is already drawn: large pictures take seconds, and the game does not wait.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use qwcore::client::art::Art;
use qwcore::client::wardrobe::{Body, read_model, read_texture};
use qwcore::fs::Vfs;
use qwcore::world::bsp::Texture;
use qwcore::world::image::Levels;
use qwcore::world::mdl::Model;
use qwcore::world::texture::{Palette, Surface, surface};

type Name = Vec<u8>;

/// Threads that read, at most: as in the C++ client.
const MOST: usize = 8;
/// Pictures that wait for the GPU: each may have 22 MB.
const WAITING: usize = 4;

enum Job {
    /// Its place in the map, and what the name and the holes are of.
    Texture(usize, Texture),
    Model(Name),
}

pub enum Arrival {
    Texture(usize, Levels),
    Model(Name, Box<New>),
}

/// A model that takes the place of another.
pub struct New {
    pub model: Model,
    pub skins: Vec<Option<Levels>>,
    pub body: Option<Body>,
}

/// Ends its threads when it goes.
pub struct Dressing {
    arrivals: Receiver<Arrival>,
    stop: Arc<AtomicBool>,
}

struct Work {
    vfs: Arc<Vfs>,
    art: Art,
    palette: Palette,
    /// `dm3`.
    map: String,
    pack: Option<String>,
    jobs: Vec<Job>,
    next: AtomicUsize,
    stop: Arc<AtomicBool>,
}

impl Work {
    fn next(&self) -> Option<Arrival> {
        while !self.stop.load(Ordering::Relaxed) {
            let done = match self.jobs.get(self.next.fetch_add(1, Ordering::Relaxed))? {
                Job::Texture(at, t) => {
                    let map = (self.map.as_str(), self.pack.as_deref());
                    let found = read_texture(&self.vfs, &self.art, map, (*at, t));
                    found.map(|p| Arrival::Texture(*at, p))
                }
                Job::Model(name) => {
                    let found = read_model(&self.vfs, &self.art, &self.palette, name);
                    found.map(|mut found| {
                        let skins = found.skins(&self.palette);
                        let (model, body) = (found.model, found.body);
                        let new = Box::new(New { model, skins, body });
                        Arrival::Model(name.clone(), new)
                    })
                }
            };
            if done.is_some() {
                return done;
            }
        }
        None
    }
}

impl Dressing {
    /// `None`: with this art there is nothing to read. `map` is `maps/NAME.bsp`.
    pub fn start<'a>(
        vfs: &Arc<Vfs>,
        art: &Art,
        palette: &Palette,
        map: &str,
        textures: &[Texture],
        names: impl Iterator<Item = &'a Name>,
    ) -> Option<Dressing> {
        let map = map.rsplit('/').next().unwrap_or(map);
        let map = map.strip_suffix(".bsp").unwrap_or(map).to_owned();
        let pack = art.pack(vfs, &map);
        let place = (map.as_str(), pack.as_deref());
        let wanted = textures.iter().enumerate().filter(|(at, t)| {
            let names = art.texture_names(place, (*at, &t.name), t.item != 0);
            !names.is_empty()
        });
        let walls = wanted.map(|(at, t)| {
            let holed = surface(&t.name) == Surface::Holed;
            let pixels = if holed { t.pixels.clone() } else { Vec::new() };
            let name = t.name.clone();
            Job::Texture(at, Texture { name, pixels, ..*t })
        });
        let models = names.filter(|n| art.changes(n)).cloned().map(Job::Model);
        // by turns, so that neither the walls nor the items come last
        let (mut walls, mut models) = (walls.peekable(), models.peekable());
        let mut jobs = Vec::new();
        while walls.peek().is_some() || models.peek().is_some() {
            jobs.extend(models.next());
            jobs.extend(walls.next());
        }
        if jobs.is_empty() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, arrivals) = sync_channel(WAITING);
        let count = jobs.len().min(MOST);
        let work = Arc::new(Work {
            vfs: vfs.clone(),
            art: art.clone(),
            palette: *palette,
            map,
            pack,
            jobs,
            next: AtomicUsize::new(0),
            stop: stop.clone(),
        });
        // half of what there is: the game goes on
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2);
        for _ in 0..count.min(threads).max(1) {
            let (work, sender) = (work.clone(), sender.clone());
            std::thread::spawn(move || {
                while let Some(done) = work.next() {
                    if sender.send(done).is_err() {
                        return;
                    }
                }
            });
        }
        Some(Dressing { arrivals, stop })
    }

    /// What is ready. `Err`: nothing else comes.
    pub fn take(&self) -> Result<Option<Arrival>, ()> {
        match self.arrivals.try_recv() {
            Ok(one) => Ok(Some(one)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

impl Drop for Dressing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
