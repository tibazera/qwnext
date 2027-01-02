//! Pages of the menu and of the game (RML and RCSS) laid out by RmlUi, which stays in C++ behind a few functions
//! (`native/ui.cpp`). What comes out is an [`Overlay`] and [`PictureChange`]s: nothing here knows who draws them.
//!
//! What a page shows is a [`Value`] of a model, set with [`Ui::set`]; what the player does on it comes from [`Ui::events`].

mod native;
pub mod screens;
mod value;

use std::borrow::Cow;

use qwcore::ui::{Overlay, PictureChange};
use qwcore::world::Picture;

pub use native::{Ui, escaped};
pub use value::Value;

/// Where pages get their files, pictures and words from.
pub trait Host {
    /// A page, a style sheet or a font.
    fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
    /// By the name in the page: a path, or `game:`, `wad:` and `wad0:` with a name. Color not yet multiplied by opacity.
    fn picture(&mut self, name: &str) -> Option<Picture> {
        qwcore::world::textures::decode(&self.file(name)?)
    }
    /// `None`: as written.
    fn translate<'a>(&'a mut self, _words: &'a str) -> Option<Cow<'a, str>> {
        None
    }
    fn log(&mut self, _serious: bool, _text: &str) {}
}

/// What happened on a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `data-event-TYPE="name(args)"` of an element with this tag.
    Action {
        model: String,
        name: String,
        kind: String,
        tag: String,
        args: Vec<String>,
    },
    /// A control changed a value of a model; [`Ui::get`] has it.
    Changed { model: String, name: String },
}

/// Where an element is, in pixels, and how its content scrolls.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scroll: f32,
    /// Of all the content, and of the part that is seen.
    pub content: f32,
    pub view: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Page(u32);

/// What the last [`Ui::render`] made: first the changes, then the drawing.
#[derive(Debug, Default)]
pub struct Drawn {
    pub changes: Vec<PictureChange>,
    pub overlay: Overlay,
}

/// A `dp` is a pixel at 1080 lines and follows the window, so that everything keeps its share of the screen. Tall windows go by
/// the width; below three quarters the text could not be read.
pub fn dp_ratio(width: u32, height: u32) -> f32 {
    (height as f32 / 1080.0)
        .min(width as f32 / 1440.0)
        .max(0.75)
}

/// The fonts that the pages name, from `ui/fonts`. False without the main one, which has the letters that others lack.
pub fn default_fonts(ui: &mut Ui, folder: &str) -> bool {
    let at = |name: &str| format!("{folder}/{name}");
    let main = at("DejaVuSans.ttf");
    if !ui.font(&main, "DejaVu Sans", 0, true) {
        return false;
    }
    ui.font(&main, "", 0, false);
    if !ui.font(&at("Oxanium.ttf"), "", 0, false) {
        ui.font(&main, "Oxanium", 0, false); // titles are never blank
    }
    for (file, family, weight) in [
        ("SairaStencilOne.ttf", "Saira Stencil One", 0),
        ("SairaCondensed-Bold.ttf", "Saira Condensed", 700),
        ("SairaCondensed-Black.ttf", "Saira Condensed", 900),
    ] {
        ui.font(&at(file), family, weight, false);
    }
    ui.font(&at("DroidSansFallbackFull.ttf"), "", 0, true); // Chinese, Japanese and others
    true
}
