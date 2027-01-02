//! What a server has and we do not, besides the map: skins, models and sounds. They come while the game runs, one after the
//! other and slowly enough not to disturb it; without them things have their usual look, so nothing here is an error.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Link, Stage};
use crate::client::look::safe_skin;
use crate::fs::Vfs;
use crate::fs::download::{self, Download, game_file, save_file};
use crate::proto::info;
use crate::proto::svc::Parser;

/// Chunks asked for in one packet: 300 kB a second.
pub(super) const CHUNKS: usize = 4;
/// Of all the files of one map: a server cannot fill the disk.
const MOST: usize = 256 << 20;
const MOST_FILES: usize = 600;
/// Nothing came for this long: on to the next.
const PATIENCE: Duration = Duration::from_secs(10);
/// Between two looks at the players.
const LOOK: Duration = Duration::from_secs(1);

type Work<T> = JoinHandle<T>;

#[derive(Default)]
pub(super) struct Extras {
    /// The map that this is of.
    map: Option<i32>,
    looked: Option<Instant>,
    /// Every name of this map that was looked at.
    tried: BTreeSet<String>,
    seek: Option<Work<Vec<String>>>,
    wanted: VecDeque<String>,
    /// The file of [`Link::download`] is one of these, and when something of it last came.
    pub loading: Option<Instant>,
    save: Option<(String, Work<Result<(), download::Error>>)>,
    received: usize,
    pub arrived: Vec<String>,
}

/// Those that are not here.
fn missing(base: PathBuf, gamedir: Vec<u8>, names: Vec<String>) -> Work<Vec<String>> {
    std::thread::spawn(move || {
        let vfs = Vfs::new(base, &gamedir);
        let gone = |n: &String| vfs.read(n).is_none();
        names.into_iter().filter(gone).collect()
    })
}

/// The models and the sounds of the map, by the names that they have on the disk.
fn files(p: &Parser) -> Vec<Vec<u8>> {
    let models = p.models.get(2..).unwrap_or_default().iter();
    let sounds = p.sounds.iter().filter(|s| !s.is_empty());
    let sounds = sounds.map(|s| [&b"sound/"[..], s].concat());
    let held = p.vwep.iter().cloned();
    models.cloned().chain(sounds).chain(held).collect()
}

impl Extras {
    /// Those of the names that a file may have, each once.
    fn note(&mut self, names: Vec<Vec<u8>>) -> Vec<String> {
        let good = names.iter().filter_map(|n| game_file(n).ok());
        let mut new = Vec::new();
        for name in good {
            if self.tried.len() < MOST_FILES && self.tried.insert(name.to_owned()) {
                new.push(name.to_owned());
            }
        }
        new
    }

    /// Nothing is on its way.
    pub fn is_idle(&self) -> bool {
        self.seek.is_none() && self.wanted.is_empty() && self.save.is_none()
    }
}

impl Link {
    /// The next step of it all, in the middle of the game.
    pub(super) fn fetch_extras(&mut self, parser: &Parser) {
        if self.stage != Stage::Active || self.reconnect.is_some() {
            return;
        }
        let now = Instant::now();
        if self.extras.map != Some(parser.servercount) {
            self.extras = Extras {
                map: Some(parser.servercount),
                arrived: std::mem::take(&mut self.extras.arrived),
                ..Default::default()
            };
        }
        if let Some((name, save)) = self.extras.save.take_if(|(_, s)| s.is_finished()) {
            match save.join() {
                Ok(Ok(())) => {
                    self.log("download", format!("{name} is here"));
                    self.extras.arrived.push(name);
                }
                Ok(Err(e)) => self.log("download", format!("{name}: {e}")),
                Err(_) => self.log("download", format!("{name}: could not be saved")),
            }
        }
        if let Some(seek) = self.extras.seek.take_if(|s| s.is_finished()) {
            self.extras.wanted.extend(seek.join().unwrap_or_default());
        }
        let due = |at: Instant| now - at >= LOOK;
        if self.extras.seek.is_none() && self.extras.looked.is_none_or(due) {
            let mut names = Vec::new();
            if self.extras.looked.is_none() && self.options.files {
                names = files(parser);
            }
            if self.options.skins {
                let own = parser.players.iter().map(|p| &p.userinfo);
                let skins = own.map(|u| safe_skin(info::get(u, b"skin")));
                let skins = skins.filter(|s| !s.is_empty());
                names.extend(skins.map(|s| format!("skins/{s}.pcx").into_bytes()));
            }
            self.extras.looked = Some(now);
            let new = self.extras.note(names);
            if !new.is_empty() {
                let base = self.options.base.clone();
                self.extras.seek = Some(missing(base, parser.gamedir.clone(), new));
            }
        }
        if let Some(last) = self.extras.loading {
            if now - last > PATIENCE {
                self.drop_extra("nothing came", true);
            }
        } else if self.download.is_none()
            && self.extras.save.is_none()
            && self.extras.received < MOST
            && let Some(name) = self.extras.wanted.pop_front()
            && let Ok(download) = Download::of_game(name.as_bytes())
        {
            self.log("download", format!("{name} is not here"));
            self.download = Some(download);
            self.extras.loading = Some(now);
            self.send_command(format!("download {name}").as_bytes());
        }
    }

    /// Not fatal: the next one. `tell`: the server may still be sending it.
    pub(super) fn drop_extra(&mut self, why: &str, tell: bool) {
        self.extras.loading = None;
        if let Some(download) = self.download.take() {
            self.log("download", format!("{}: {why}", download.name()));
            if tell {
                self.send_command(b"stopdownload");
            }
        }
    }

    /// It is here whole: a thread looks at it and saves it.
    pub(super) fn keep_extra(&mut self, parser: &Parser, download: Download) {
        self.extras.loading = None;
        self.extras.received += download.received();
        let (base, gamedir) = (self.options.base.clone(), parser.gamedir.clone());
        let name = download.name().to_owned();
        let work = move || save_file(&base, &gamedir, download.name().as_bytes(), download.data());
        self.extras.save = Some((name, std::thread::spawn(work)));
    }
}
