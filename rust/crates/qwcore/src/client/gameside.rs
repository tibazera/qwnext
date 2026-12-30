//! What the client and whoever predicts the server's game for us tell each other: the server's own module
//! ([`super::csqc_host`]) or our knowledge of KTX ([`super::ezpredict`]). See `docs/modulos/csqc.md`.

use std::sync::Arc;

use super::config::Config;
use super::motion::Motion;
use super::predict::Pending;
use super::scene::{Entity, Light};
use crate::fs::Vfs;
use crate::proto::consts::Usercmd;
use crate::proto::svc::{GameStream, Parser, SoundEvent};
use crate::scan::Scan;
use crate::world::Vec3;
use crate::world::collision::{Collision, Physent};

/// What the client knows at the start of a frame.
#[derive(Clone, Copy)]
pub struct FrameIn<'a> {
    pub motion: &'a Motion,
    /// The player as we predict them, with the stairs not smoothed.
    pub origin: Vec3,
    pub velocity: Vec3,
    pub onground: bool,
    /// Where we look.
    pub angles: Vec3,
    /// The slot followed, ours while playing.
    pub track: Option<usize>,
    pub size: [f32; 2],
    /// No menu is open.
    pub in_game: bool,
    pub pending: &'a Pending,
    /// Milliseconds since the last command left.
    pub since: f32,
}

/// The smoke of something that flies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    /// Of one flight.
    pub key: usize,
    /// As [`crate::world::mdl::Model`] has them.
    pub flags: u32,
    pub from: Vec3,
    pub to: Vec3,
}

/// What it made of the frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// It asked for a scene; else that of the client is drawn whole.
    pub drawn: bool,
    pub engine_entities: bool,
    pub engine_weapon: bool,
    /// It says where the player is seen from.
    pub moved: bool,
    /// It says where the view looks.
    pub turned: bool,
    /// The eye is 22 above it.
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub entities: Vec<Entity>,
    /// With their origin forward, left and up of the eye.
    pub weapons: Vec<Entity>,
    pub lights: Vec<Light>,
    pub trails: Vec<Trail>,
    /// With `engine_weapon`: the listed model in the hand, and its frame, instead of what the server says.
    pub weapon: Option<(i32, i32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Noise {
    /// Below 0 one that no entity of the server has.
    pub entity: i32,
    pub channel: i32,
    /// Empty: what this channel plays stops.
    pub name: Vec<u8>,
    pub volume: f32,
    pub attenuation: f32,
    pub at: Vec3,
}

/// For the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// It went off, and why.
    Off(String),
    /// The weapons of the server came.
    Ready,
    Said(String),
}

/// What it works with.
pub struct Tools {
    pub files: Vfs,
    pub map: Option<Collision>,
    pub settings: Arc<Config>,
}

/// A setting as the game sees it; empty for one that we do not have.
pub fn setting(config: &Config, name: &str) -> String {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        // the first is FTE's name for it
        "r_drawviewmodelinvis" | "r_drawviewmodel_invisible" => "1".to_owned(),
        // the bolt follows the crosshair on every frame
        "cl_fakeshaft_extra_updates" => "1".to_owned(),
        // the command being typed is in the replay, so the module need not smooth the steps
        "cl_independentphysics" => String::new(),
        // the server's module has no business with these
        _ if name.contains("password") || name.contains("crypt") => String::new(),
        _ => config.text(&name).to_owned(),
    }
}

/// As `strtof`.
pub fn number(text: &[u8]) -> f32 {
    Scan(text).leading_float().unwrap_or(0.0)
}

pub trait GameSide: GameStream + Send {
    fn is_ok(&self) -> bool;
    fn use_settings(&mut self, settings: Arc<Config>);
    /// Before a packet is parsed.
    fn packet(&mut self, p: &mut Parser, acknowledged: i32, now: f64);
    /// Before a command is sent; it may be changed.
    fn command(&mut self, p: &mut Parser, sequence: i32, c: &mut Usercmd, msec: u8, now: f64);
    /// The server runs that command turned to this.
    fn resent(&mut self, _sequence: i32, _c: &Usercmd) {}
    fn frame(&mut self, p: &mut Parser, f: &FrameIn<'_>) -> Shown;
    /// True: it played this one already, or does not want it.
    fn heard(&mut self, p: &mut Parser, event: &SoundEvent, name: &[u8]) -> bool;
    fn take_noises(&mut self) -> Vec<Noise>;
    /// The solid models of the map that it moves.
    fn lifts(&self, _p: &Parser) -> Vec<Physent> {
        Vec::new()
    }
    fn take_notes(&mut self) -> Vec<Note>;
}
