//! The only part that talks to C++. What holds for every call here:
//! - `raw` comes from `qwui_start` and dies in `drop`; there is one [`Ui`] at a time and it cannot leave its thread;
//! - text and bytes are read, and copied, before a call returns; they need not end in zero;
//! - `State` is reached by C++ only during a call, through its `UnsafeCell`, and no reference of ours to it lives across one;
//! - a panic in a callback ends the program, as `extern "C"` says, instead of going through C++.
#![allow(unsafe_code)]

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::marker::{PhantomData, PhantomPinned};
use std::sync::atomic::{AtomicBool, Ordering};

use qwcore::ui::{Draw, PictureChange, Vertex, premultiply};
use qwcore::world::Picture;

use crate::{Drawn, Event, Host, Page, Place, Value, dp_ratio};

#[repr(C)]
#[derive(Clone, Copy)]
struct Str {
    at: *const u8,
    len: usize,
}

impl From<&str> for Str {
    fn from(s: &str) -> Self {
        Self {
            at: s.as_ptr(),
            len: s.len(),
        }
    }
}

impl Str {
    /// # Safety
    /// `at` has `len` bytes, or `len` is 0.
    unsafe fn text(self) -> String {
        // SAFETY: the caller's word.
        String::from_utf8_lossy(unsafe { slice(self.at, self.len) }).into_owned()
    }
}

/// # Safety
/// `at` has `len` good elements that nobody changes during `'a`, or `len` is 0.
unsafe fn slice<'a, T>(at: *const T, len: usize) -> &'a [T] {
    if len == 0 || at.is_null() {
        return &[];
    }
    // SAFETY: the caller's word, and not null.
    unsafe { std::slice::from_raw_parts(at, len) }
}

#[repr(C)]
struct Drawing {
    vertices: *const Vertex,
    vertex_count: usize,
    indices: *const u32,
    index_count: usize,
    draws: *const Draw,
    draw_count: usize,
}

type Give = unsafe extern "C" fn(*mut c_void, *const u8, usize);

#[repr(C)]
struct NativeHost {
    user: *mut c_void,
    load: unsafe extern "C" fn(*mut c_void, Str, *mut i32, *mut i32) -> u32,
    make: unsafe extern "C" fn(*mut c_void, *const u8, i32, i32) -> u32,
    drop: unsafe extern "C" fn(*mut c_void, u32),
    file: unsafe extern "C" fn(*mut c_void, Str, Give, *mut c_void) -> i32,
    translate: unsafe extern "C" fn(*mut c_void, Str, Give, *mut c_void) -> i32,
    log: unsafe extern "C" fn(*mut c_void, i32, Str),
    event: unsafe extern "C" fn(*mut c_void, Str, Str, Str, Str, *const Str, usize),
    typed: unsafe extern "C" fn(*mut c_void, Str, Str, Str),
}

#[repr(C)]
struct Raw {
    _data: [u8; 0],
    _not_send: PhantomData<(*mut u8, PhantomPinned)>,
}

unsafe extern "C" {
    fn qwui_start(host: *const NativeHost, w: i32, h: i32) -> *mut Raw;
    fn qwui_stop(ui: *mut Raw);
    fn qwui_font(ui: *mut Raw, path: Str, family: Str, weight: i32, fallback: i32) -> i32;
    fn qwui_charset(ui: *mut Raw, rgba: *const u8, w: u32, h: u32, menu: i32) -> i32;
    fn qwui_resize(ui: *mut Raw, w: i32, h: i32, ratio: f32);
    fn qwui_clock(ui: *mut Raw, seconds: f64);
    fn qwui_render(ui: *mut Raw, out: *mut Drawing);
    fn qwui_model(ui: *mut Raw, name: Str, events: *const Str, count: usize) -> i32;
    fn qwui_set(ui: *mut Raw, model: Str, name: Str, bytes: *const u8, len: usize) -> i32;
    fn qwui_open(ui: *mut Raw, path: Str) -> u32;
    fn qwui_close(ui: *mut Raw, page: u32);
    fn qwui_show(ui: *mut Raw, page: u32, on: i32);
    fn qwui_class(ui: *mut Raw, page: u32, what: Str, name: Str, on: i32) -> i32;
    fn qwui_style(ui: *mut Raw, page: u32, what: Str, name: Str, value: Str) -> i32;
    fn qwui_inner(ui: *mut Raw, page: u32, what: Str, rml: Str) -> i32;
    fn qwui_inner_of(ui: *mut Raw, page: u32, what: Str, give: Give, to: *mut c_void) -> i32;
    fn qwui_scroll(ui: *mut Raw, page: u32, what: Str, top: f32) -> i32;
    fn qwui_reveal(ui: *mut Raw, page: u32, what: Str) -> i32;
    fn qwui_fit(ui: *mut Raw, page: u32, what: Str, column: f32) -> i32;
    fn qwui_box(ui: *mut Raw, page: u32, what: Str, out: *mut Place) -> i32;
    fn qwui_mouse(ui: *mut Raw, x: i32, y: i32);
    fn qwui_button(ui: *mut Raw, down: i32);
    fn qwui_wheel(ui: *mut Raw, by: f32);
    fn qwui_under(ui: *mut Raw, attribute: Str, give: Give, to: *mut c_void) -> i32;
}

struct State {
    host: Box<dyn Host>,
    changes: Vec<PictureChange>,
    last: u32,
    events: Vec<Event>,
    values: HashMap<(String, String), Value>,
}

impl State {
    fn picture(&mut self, picture: Picture, tiles: bool) -> u32 {
        self.last += 1; // 4 billion pictures: 800 days of 60 new ones a second
        self.changes.push(PictureChange::New {
            id: self.last,
            picture,
            tiles,
        });
        self.last
    }
}

/// # Safety
/// `user` is that of the [`NativeHost`] of a living [`Ui`], in a callback.
unsafe fn state<'a>(user: *mut c_void) -> &'a mut State {
    // SAFETY: callbacks run one at a time, inside calls that hold no reference to the state.
    unsafe { &mut *user.cast::<State>() }
}

unsafe extern "C" fn load(user: *mut c_void, name: Str, w: *mut i32, h: *mut i32) -> u32 {
    // SAFETY: as C++ calls it: text, and two numbers to write.
    let (s, name) = unsafe { (state(user), name.text()) };
    let picture = s.host.picture(&name).filter(|p| p.w > 0 && p.h > 0);
    let Some(mut picture) = picture else {
        s.host.log(false, &format!("no picture {name}"));
        return 0;
    };
    premultiply(&mut picture.rgba);
    // SAFETY: as above.
    unsafe { (*w, *h) = (picture.w as i32, picture.h as i32) };
    s.picture(picture, name.ends_with("-tile.png"))
}

unsafe extern "C" fn make(user: *mut c_void, rgba: *const u8, w: i32, h: i32) -> u32 {
    if w <= 0 || h <= 0 {
        return 0;
    }
    // SAFETY: C++ gives w x h pixels of four bytes.
    let (s, rgba) = unsafe { (state(user), slice(rgba, w as usize * h as usize * 4)) };
    let picture = Picture {
        w: w as u32,
        h: h as u32,
        rgba: rgba.to_vec(),
        packed: None,
    };
    s.picture(picture, false)
}

unsafe extern "C" fn forget(user: *mut c_void, id: u32) {
    // SAFETY: as C++ calls it.
    let s = unsafe { state(user) };
    if id > 0 {
        s.changes.push(PictureChange::Gone(id));
    }
}

unsafe extern "C" fn file(user: *mut c_void, path: Str, give: Give, to: *mut c_void) -> i32 {
    // SAFETY: as C++ calls it; `give` copies the bytes into what `to` is.
    unsafe {
        let Some(bytes) = state(user).host.file(&path.text()) else {
            return 0;
        };
        give(to, bytes.as_ptr(), bytes.len());
    }
    1
}

unsafe extern "C" fn translate(user: *mut c_void, words: Str, give: Give, to: *mut c_void) -> i32 {
    // SAFETY: as in `file`.
    unsafe {
        let words = words.text();
        let Some(shown) = state(user).host.translate(&words) else {
            return 0;
        };
        give(to, shown.as_ptr(), shown.len());
    }
    1
}

unsafe extern "C" fn log(user: *mut c_void, serious: i32, text: Str) {
    // SAFETY: as C++ calls it.
    unsafe { state(user).host.log(serious != 0, &text.text()) }
}

unsafe extern "C" fn event(
    user: *mut c_void,
    model: Str,
    name: Str,
    kind: Str,
    tag: Str,
    args: *const Str,
    count: usize,
) {
    // SAFETY: as C++ calls it: texts, and `count` more in `args`.
    unsafe {
        let args = slice(args, count).iter().map(|a| a.text()).collect();
        state(user).events.push(Event::Action {
            model: model.text(),
            name: name.text(),
            kind: kind.text(),
            tag: tag.text(),
            args,
        });
    }
}

unsafe extern "C" fn typed(user: *mut c_void, model: Str, name: Str, value: Str) {
    // SAFETY: as C++ calls it.
    let (s, model, name, value) = unsafe { (state(user), model.text(), name.text(), value.text()) };
    if let Some(v) = s.values.get_mut(&(model.clone(), name.clone())) {
        *v = v.typed(&value);
        s.events.push(Event::Changed { model, name });
    }
}

unsafe extern "C" fn keep(to: *mut c_void, bytes: *const u8, len: usize) {
    // SAFETY: `to` is the text that our own call handed in.
    unsafe { *to.cast::<String>() = Str { at: bytes, len }.text() }
}

static RUNNING: AtomicBool = AtomicBool::new(false);

/// RmlUi and its pages: one at a time in the program, on one thread.
pub struct Ui {
    raw: *mut Raw,
    state: Box<UnsafeCell<State>>,
}

impl Ui {
    pub fn new(host: Box<dyn Host>, width: u32, height: u32) -> Option<Self> {
        if RUNNING.swap(true, Ordering::AcqRel) {
            return None;
        }
        let state = Box::new(UnsafeCell::new(State {
            host,
            changes: Vec::new(),
            last: 0,
            events: Vec::new(),
            values: HashMap::new(),
        }));
        let native = NativeHost {
            user: state.get().cast(),
            load,
            make,
            drop: forget,
            file,
            translate,
            log,
            event,
            typed,
        };
        // SAFETY: nobody else runs it; the table is copied, and the state lives in its box until after `qwui_stop`.
        let raw = unsafe { qwui_start(&native, width as i32, height as i32) };
        if raw.is_null() {
            RUNNING.store(false, Ordering::Release);
            return None;
        }
        let mut ui = Self { raw, state };
        ui.resize(width, height);
        Some(ui)
    }

    /// `family` empty: the font's own. `weight` 0: as the file says. `fallback`: for letters that other fonts do not have.
    pub fn font(&mut self, path: &str, family: &str, weight: i32, fallback: bool) -> bool {
        // SAFETY: see the top.
        unsafe {
            qwui_font(
                self.raw,
                path.into(),
                family.into(),
                weight,
                fallback.into(),
            ) != 0
        }
    }

    fn letters(&mut self, p: &Picture, menu: bool) -> Option<i32> {
        let size = u64::from(p.w) * u64::from(p.h) * 4;
        if p.w < 16 || p.h < 16 || size != p.rgba.len() as u64 {
            return None;
        }
        // SAFETY: as many bytes as the size says.
        Some(unsafe { qwui_charset(self.raw, p.rgba.as_ptr(), p.w, p.h, menu.into()) })
    }

    /// A charset of Quake for the game: the font family that draws it. With `xN` after it, at N percent.
    pub fn charset(&mut self, letters: &Picture) -> Option<String> {
        self.letters(letters, false).map(|n| format!("charset{n}"))
    }

    /// The letters of the family "Quake", before a page uses it.
    pub fn menu_charset(&mut self, letters: &Picture) -> bool {
        self.letters(letters, true).is_some()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let ratio = dp_ratio(width, height);
        // SAFETY: see the top.
        unsafe { qwui_resize(self.raw, width as i32, height as i32, ratio) }
    }

    /// Stops the clock of the animations at a time, so that pictures come out alike.
    pub fn clock(&mut self, seconds: f64) {
        // SAFETY: see the top.
        unsafe { qwui_clock(self.raw, seconds) }
    }

    /// Lays out and draws the pages that are shown. Pictures are new and gone once: `out` keeps those not yet taken from it.
    pub fn render(&mut self, out: &mut Drawn) {
        out.overlay.clear();
        // SAFETY: C++ fills the lists; they stay as they are until the next call, which needs `&mut self`.
        unsafe {
            let mut d = std::mem::zeroed::<Drawing>(); // null and 0 are good values of all of it
            qwui_render(self.raw, &mut d);
            let o = &mut out.overlay;
            o.vertices.extend(slice(d.vertices, d.vertex_count));
            o.indices.extend(slice(d.indices, d.index_count));
            o.draws.extend(slice(d.draws, d.draw_count));
        }
        out.changes.append(&mut self.state.get_mut().changes);
    }

    /// What the player did since the last time.
    pub fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.state.get_mut().events)
    }

    pub fn host(&mut self) -> &mut dyn Host {
        &mut *self.state.get_mut().host
    }

    /// A model, and the names of the events that its pages may send. Before those pages.
    pub fn model(&mut self, name: &str, events: &[&str]) -> bool {
        let events: Vec<Str> = events.iter().map(|&e| e.into()).collect();
        // SAFETY: see the top.
        unsafe { qwui_model(self.raw, name.into(), events.as_ptr(), events.len()) != 0 }
    }

    /// A value of a model; the first one comes before the pages that name it, and the kind never changes. One that is the same
    /// costs nothing.
    pub fn set(&mut self, model: &str, name: &str, value: impl Into<Value>) -> bool {
        let value = value.into();
        let key = (model.to_owned(), name.to_owned());
        if self.state.get_mut().values.get(&key) == Some(&value) {
            return true;
        }
        let mut bytes = Vec::new();
        value.write(&mut bytes);
        // SAFETY: see the top.
        let ok = unsafe {
            let (model, name) = (model.into(), name.into());
            qwui_set(self.raw, model, name, bytes.as_ptr(), bytes.len()) != 0
        };
        if ok {
            self.state.get_mut().values.insert(key, value);
        }
        ok
    }

    pub fn get(&mut self, model: &str, name: &str) -> Option<&Value> {
        let key = (model.to_owned(), name.to_owned());
        self.state.get_mut().values.get(&key)
    }

    /// Reads a page, which stays hidden.
    pub fn open(&mut self, path: &str) -> Option<Page> {
        // SAFETY: see the top.
        let id = unsafe { qwui_open(self.raw, path.into()) };
        (id > 0).then_some(Page(id))
    }

    pub fn close(&mut self, page: Page) {
        // SAFETY: see the top; a page that is gone is ignored.
        unsafe { qwui_close(self.raw, page.0) }
    }

    pub fn show(&mut self, page: Page, on: bool) {
        // SAFETY: see the top.
        unsafe { qwui_show(self.raw, page.0, on.into()) }
    }

    // `what` is a selector of RCSS, the first that matches; empty for the page itself. False: there is none.

    pub fn class(&mut self, page: Page, what: &str, name: &str, on: bool) -> bool {
        // SAFETY: see the top.
        unsafe { qwui_class(self.raw, page.0, what.into(), name.into(), on.into()) != 0 }
    }

    pub fn style(&mut self, page: Page, what: &str, name: &str, value: &str) -> bool {
        // SAFETY: see the top.
        unsafe { qwui_style(self.raw, page.0, what.into(), name.into(), value.into()) != 0 }
    }

    /// Replaces what is inside by RML: names of others must go through [`escaped`].
    pub fn set_inner(&mut self, page: Page, what: &str, rml: &str) -> bool {
        // SAFETY: see the top.
        unsafe { qwui_inner(self.raw, page.0, what.into(), rml.into()) != 0 }
    }

    pub fn inner(&mut self, page: Page, what: &str) -> Option<String> {
        let mut text = String::new();
        let to = (&raw mut text).cast();
        // SAFETY: see the top; `keep` writes `text`.
        let ok = unsafe { qwui_inner_of(self.raw, page.0, what.into(), keep, to) != 0 };
        ok.then_some(text)
    }

    pub fn scroll(&mut self, page: Page, what: &str, top: f32) -> bool {
        // SAFETY: see the top.
        unsafe { qwui_scroll(self.raw, page.0, what.into(), top) != 0 }
    }

    /// Scrolls what is around it just enough for it to be seen.
    pub fn reveal(&mut self, page: Page, what: &str) -> bool {
        // SAFETY: see the top.
        unsafe { qwui_reveal(self.raw, page.0, what.into()) != 0 }
    }

    /// The words (`sw`) below `what` stand in columns of this many dp: one too long for its own gets the class "two".
    pub fn fit(&mut self, page: Page, what: &str, column: f32) -> bool {
        // SAFETY: see the top.
        unsafe { qwui_fit(self.raw, page.0, what.into(), column) != 0 }
    }

    /// As of the last [`Self::render`]; `None` too when it cannot be seen.
    pub fn place(&mut self, page: Page, what: &str) -> Option<Place> {
        let mut place = Place::default();
        // SAFETY: see the top; `Place` is `QwBox`.
        let ok = unsafe { qwui_box(self.raw, page.0, what.into(), &mut place) != 0 };
        ok.then_some(place)
    }

    pub fn mouse(&mut self, x: i32, y: i32) {
        // SAFETY: see the top.
        unsafe { qwui_mouse(self.raw, x, y) }
    }

    /// The left one.
    pub fn button(&mut self, down: bool) {
        // SAFETY: see the top.
        unsafe { qwui_button(self.raw, down.into()) }
    }

    /// Positive = up.
    pub fn wheel(&mut self, by: f32) {
        // SAFETY: see the top.
        unsafe { qwui_wheel(self.raw, by) }
    }

    /// The value of an attribute of what is under the mouse, or of the nearest thing around it that has one.
    pub fn under(&mut self, attribute: &str) -> Option<String> {
        let mut text = String::new();
        let to = (&raw mut text).cast();
        // SAFETY: see the top; `keep` writes `text`.
        let ok = unsafe { qwui_under(self.raw, attribute.into(), keep, to) != 0 };
        ok.then_some(text)
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        // SAFETY: the only end of `raw`; the state is dropped after this.
        unsafe { qwui_stop(self.raw) }
        RUNNING.store(false, Ordering::Release);
    }
}

/// Text that is shown as it is, inside RML.
pub fn escaped(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}
