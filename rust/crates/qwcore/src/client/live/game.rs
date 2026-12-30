//! The game that the server lets the client run: which module it wants, where that one is, and how the session feeds it. See
//! `docs/modulos/csqc.md`, "Download do módulo".

use std::sync::Arc;
use std::time::Instant;

use super::super::config::Config;
use super::super::csqc_host::CsqcHost;
use super::super::ezpredict::EzPredictor;
use super::super::gameside::{FrameIn, Noise, Note, Shown, Tools};
use super::super::motion::Motion;
use super::super::predict::slot;
use super::{Host, Link, Options, SIGNON, Session, Stage};
use crate::csqc::Offer;
use crate::fs::Vfs;
use crate::fs::download::Download;
use crate::proto::consts::*;
use crate::proto::svc::{Parser, SoundEvent};
use crate::proto::text::readable;
use crate::world::Vec3;
use crate::world::collision::{Collision, Physent};

/// Of the player and the screen, for [`Session::show_game`].
#[derive(Clone, Copy, Debug)]
pub struct Eyes {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub onground: bool,
    pub angles: Vec3,
    pub track: Option<usize>,
    pub size: [f32; 2],
    pub in_game: bool,
}

/// What we say that we do of what the server offers.
pub(super) fn add_game(announced: &mut Extensions, offered: Extensions, options: &Options) {
    let csqc = offered.fte & FTE_CSQC;
    let ezcsqc = offered.mvd1 & MVD_EZCSQC;
    if options.csqc {
        announced.fte |= csqc;
    }
    if options.ezcsqc && csqc != 0 && ezcsqc != 0 {
        announced.fte |= csqc;
        announced.mvd1 |= ezcsqc;
    }
}

impl Link {
    /// The last step of the signon, but for the module of the server: it must run before "begin", for what the server tells of
    /// its entities from then on is for it.
    pub(super) fn begin(&mut self, parser: &mut Parser) {
        if self.find_game(parser) {
            self.stage = Stage::Begun;
            self.send_command(format!("begin {}", parser.servercount).as_bytes());
        }
    }

    /// False: the module is on its way.
    fn find_game(&mut self, parser: &mut Parser) -> bool {
        if parser.ext.fte & FTE_CSQC == 0 || self.game.is_some() {
            return true;
        }
        if parser.ext.mvd1 & MVD_EZCSQC != 0 {
            // it sends no module then
            let tools = self.tools(parser);
            self.game = Some(Box::new(EzPredictor::new(tools)));
            self.send_command(b"enablecsqc");
            self.log("csqc", "own prediction, with the weapons of the server");
            return true;
        }
        let Some(offer) = Offer::read(&parser.serverinfo) else {
            return true;
        };
        let files = Vfs::new(&self.options.base, &parser.gamedir);
        for name in [&offer.path()[..], offer.remote(), "csprogs.dat"] {
            if let Some(file) = files.read(name)
                && offer.matches(&file)
            {
                self.log("csqc", format!("the module of the server is {name}"));
                self.start_module(parser, &file);
                return true;
            }
        }
        if std::mem::replace(&mut self.asked_module, true) {
            self.send_command(b"disablecsqc");
            return true;
        }
        let line = format!("download {}", offer.remote());
        self.log("download", format!("{} is not here", offer.remote()));
        self.download = Some(Download::module(offer));
        self.send_command(line.as_bytes());
        false
    }

    fn tools(&self, parser: &Parser) -> Tools {
        let files = Vfs::new(&self.options.base, &parser.gamedir);
        let map = parser.models.get(1).and_then(|name| files.read(name));
        Tools {
            map: map.and_then(|file| Collision::load(&file).ok()),
            files,
            settings: self.options.settings.clone(),
        }
    }

    fn start_module(&mut self, parser: &mut Parser, file: &[u8]) {
        let tools = self.tools(parser);
        match CsqcHost::new(file, parser, tools) {
            Ok(host) => {
                self.game = Some(Box::new(host));
                self.send_command(b"enablecsqc");
                self.log("csqc", "the module runs");
            }
            Err(why) => self.end_game(parser, &why.to_string()),
        }
    }

    /// The game goes on without it.
    fn end_game(&mut self, parser: &mut Parser, why: &str) {
        self.game = None;
        self.log("csqc", format!("off: {why}"));
        let text = format!("The server's module is off, the game goes on without it: {why}\n");
        self.print(parser, 2, text.as_bytes());
        self.send_command(b"disablecsqc");
    }

    /// What it has to say.
    pub(super) fn hear_game(&mut self, parser: &mut Parser) {
        let Some(game) = &mut self.game else { return };
        for note in game.take_notes() {
            match note {
                Note::Off(why) => self.end_game(parser, &why),
                Note::Ready => {
                    self.log("csqc", "the weapons of the server are here");
                    // 2: we know the respawns counted in the number of the weapon
                    self.send_command(b"ezcsqc_ready 2");
                }
                Note::Said(text) => self.log("csqc", text),
            }
        }
    }

    /// A module that does not come must not keep the player out.
    pub(super) fn give_up_module(&mut self, parser: &mut Parser) {
        let module = self.download.as_ref().is_some_and(Download::is_module);
        if module && self.stage != Stage::Active && self.signon_start.elapsed() > SIGNON {
            let wait = SIGNON.as_secs();
            self.log("download", format!("nothing of the module in {wait} s"));
            self.send_command(b"stopdownload");
            self.module_ended(parser);
        }
    }

    /// It came or it did not: on with the signon.
    pub(super) fn module_ended(&mut self, parser: &mut Parser) {
        self.download = None;
        self.signon_start = Instant::now();
        // else the map changed meanwhile
        if self.reconnect.is_none() {
            self.begin(parser);
        }
    }
}

impl Session {
    /// The server's game is predicted here, by its own module or by us.
    pub fn has_game(&self) -> bool {
        self.link.game.is_some()
    }

    /// They changed.
    pub fn use_settings(&mut self, settings: &Arc<Config>) {
        self.link.options.settings = settings.clone();
        if let Some(game) = &mut self.link.game {
            game.use_settings(settings.clone());
        }
    }

    /// The frame as that game has it, once per frame of the screen.
    pub fn show_game(&mut self, motion: &Motion, eyes: Eyes) -> Option<Shown> {
        if !self.is_active() {
            return None;
        }
        let pending = self.pending();
        let since = self.since_move().as_secs_f32() * 1000.0;
        let game = self.link.game.as_mut()?;
        let shown = game.frame(
            &mut self.parser,
            &FrameIn {
                motion,
                origin: eyes.origin,
                velocity: eyes.velocity,
                onground: eyes.onground,
                angles: eyes.angles,
                track: eyes.track,
                size: eyes.size,
                in_game: eyes.in_game,
                pending: &pending,
                since,
            },
        );
        self.link.hear_game(&mut self.parser);
        self.link.game.as_ref()?;
        Some(shown)
    }

    /// True: that game played this sound of the server already.
    pub fn heard(&mut self, event: &SoundEvent, name: &[u8]) -> bool {
        let game = self.link.game.as_mut();
        let heard = game.is_some_and(|g| g.heard(&mut self.parser, event, name));
        self.link.hear_game(&mut self.parser);
        heard
    }

    /// What that game plays.
    pub fn take_noises(&mut self) -> Vec<Noise> {
        let game = self.link.game.as_mut();
        game.map_or(Vec::new(), |g| g.take_noises())
    }

    /// The doors and lifts that it moves.
    pub fn lifts(&self) -> Vec<Physent> {
        let game = self.link.game.as_ref();
        game.map_or(Vec::new(), |g| g.lifts(&self.parser))
    }

    /// Before the command of this packet is written.
    pub(super) fn tell_command(&mut self, sequence: i32) {
        let now = self.now();
        let msec = self.link.options.msec;
        if let Some(game) = &mut self.link.game {
            let c = &mut self.sent[slot(sequence)];
            game.command(&mut self.parser, sequence, c, msec, now);
            self.link.hear_game(&mut self.parser);
        }
    }

    /// The name of the module as the server has it, for the console.
    pub fn module_name(&self) -> Option<String> {
        let offer = Offer::read(&self.parser.serverinfo)?;
        Some(readable(offer.remote().as_bytes()))
    }
}
