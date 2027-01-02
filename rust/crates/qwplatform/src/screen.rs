//! The window, the monitors and the mouse pointer.

use ash::vk;
use sdl3::mouse::{Cursor, MouseUtil};
use sdl3::pixels::PixelFormat;
use sdl3::surface::Surface;
use sdl3::video::{Display, DisplayMode, FlashOperation, WindowFlags, WindowPos};

use crate::{Error, Platform, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Where the system puts it.
    #[default]
    Anywhere,
    /// Where it was last time, if that monitor is still there.
    Kept(i32, i32),
    /// For a test: there, and it never takes the focus.
    Test(i32, i32),
}

#[derive(Clone, Copy, Debug)]
pub struct WindowOptions<'a> {
    pub title: &'a str,
    pub size: (u32, u32),
    pub place: Place,
    pub fullscreen: bool,
}

/// A size in fullscreen; 0 Hz asks for any rate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mode {
    pub size: (i32, i32),
    pub hz: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub place: (i32, i32),
    /// The one the desktop uses.
    pub mode: Mode,
    pub modes: Vec<Mode>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub focused: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
}

pub struct Screen {
    window: sdl3::video::Window,
    mouse: MouseUtil,
    pointer: Option<Cursor>, // kept: SDL stops showing it once it is gone
}

fn mode_of(m: &DisplayMode) -> Mode {
    Mode {
        size: (m.w, m.h),
        hz: m.refresh_rate,
    }
}

impl Platform {
    /// In the order `vid_displaynumber` counts them.
    pub fn monitors(&self) -> Result<Vec<Monitor>> {
        let all = self.video.displays()?;
        all.iter()
            .map(|d| {
                let area = d.get_bounds()?;
                let modes = d.get_fullscreen_modes().unwrap_or_default();
                Ok(Monitor {
                    name: d.get_name().unwrap_or_default(),
                    place: (area.x(), area.y()),
                    mode: mode_of(&d.get_current_display_mode()?),
                    modes: modes.iter().map(mode_of).collect(),
                })
            })
            .collect()
    }

    /// A window Vulkan can draw on.
    pub fn open_window(&self, options: &WindowOptions<'_>) -> Result<Screen> {
        let (w, h) = options.size;
        let mut flags = WindowFlags::VULKAN | WindowFlags::RESIZABLE;
        if options.fullscreen {
            flags |= WindowFlags::FULLSCREEN;
        }
        if matches!(options.place, Place::Test(..)) {
            flags |= WindowFlags::HIDDEN | WindowFlags::NOT_FOCUSABLE;
        }
        let mut made = self.video.window(options.title, w, h);
        made.set_flags(flags);
        let mut window = made.build().map_err(|e| Error(e.to_string()))?;
        match options.place {
            Place::Anywhere => {}
            Place::Kept(x, y) => {
                // a hand must be able to reach the title
                let inside = |d: &Display| {
                    d.get_bounds().is_ok_and(|area| {
                        area.contains_point((x.saturating_add(100), y.saturating_add(20)))
                    })
                };
                if self.video.displays()?.iter().any(inside) {
                    window.set_position(WindowPos::Positioned(x), WindowPos::Positioned(y));
                }
            }
            Place::Test(x, y) => {
                window.set_position(WindowPos::Positioned(x), WindowPos::Positioned(y));
                window.show();
            }
        }
        Ok(Screen {
            window,
            mouse: self.sdl.mouse(),
            pointer: None,
        })
    }
}

impl Screen {
    /// The extensions the Vulkan instance needs to show on this window.
    pub fn vulkan_extensions(&self) -> Result<Vec<String>> {
        Ok(self.window.vulkan_instance_extensions()?)
    }

    /// The surface belongs to the caller.
    ///
    /// # Safety
    /// The instance is alive and has the extensions of [`Self::vulkan_extensions`]; the surface goes before both the
    /// instance and this window.
    #[allow(unsafe_code)]
    pub unsafe fn vulkan_surface(&self, instance: vk::Instance) -> Result<vk::SurfaceKHR> {
        // SAFETY: the caller answers for the instance.
        Ok(unsafe { self.window.vulkan_create_surface(instance) }?)
    }

    /// In pixels.
    pub fn size(&self) -> (u32, u32) {
        self.window.size_in_pixels()
    }

    /// Pixels in a window unit.
    pub fn scale(&self) -> f32 {
        self.size().0 as f32 / self.window.size().0.max(1) as f32
    }

    /// Place and size in window units, to open it there next time.
    pub fn place(&self) -> ((i32, i32), (u32, u32)) {
        (self.window.position(), self.window.size())
    }

    pub fn state(&self) -> State {
        let flags = self.window.window_flags();
        let has = |f: WindowFlags| u64::from(flags) & f.bits() != 0;
        State {
            focused: has(WindowFlags::INPUT_FOCUS),
            minimized: has(WindowFlags::MINIMIZED),
            maximized: has(WindowFlags::MAXIMIZED),
            fullscreen: has(WindowFlags::FULLSCREEN),
        }
    }

    /// The rate of the monitor the window is on; 0 if the system does not say.
    pub fn hz(&self) -> f32 {
        let mode = self.window.get_display().and_then(|d| d.get_mode());
        mode.map_or(0.0, |m| m.refresh_rate)
    }

    /// The system answers with [`crate::Event::Fullscreen`] once it happened.
    pub fn set_fullscreen(&mut self, on: bool) -> Result<()> {
        Ok(self.window.set_fullscreen(on)?)
    }

    /// `vid_width`, `vid_height` and `vid_displayfrequency` in fullscreen, or the nearest the monitor can do; `None`: the
    /// desktop's. Returns what it will be.
    pub fn set_mode(&mut self, asked: Option<Mode>) -> Result<Option<Mode>> {
        let Some(asked) = asked else {
            self.window.set_display_mode(None)?;
            return Ok(None);
        };
        let display = self.window.get_display()?;
        let mut like = display.get_mode()?;
        (like.w, like.h) = asked.size;
        like.refresh_rate = asked.hz;
        let nearest = display.get_closest_display_mode(&like, false)?;
        let got = mode_of(&nearest);
        self.window.set_display_mode(nearest)?;
        Ok(Some(got))
    }

    /// `vid_displaynumber`: to the middle of another monitor, counted from 0.
    pub fn move_to_monitor(&mut self, platform: &Platform, which: usize) -> Result<()> {
        let all = platform.video.displays()?;
        let Some(there) = all.get(which) else {
            let many = all.len();
            let s = if many == 1 { "" } else { "s" };
            return Err(Error(format!("this PC has {many} monitor{s}")));
        };
        if self.window.get_display()?.to_ll() == there.to_ll() {
            return Ok(());
        }
        let area = there.get_bounds()?;
        let (w, h) = self.window.size();
        let middle = |start: i32, all: u32, own: u32| start + (all as i32 - own as i32) / 2;
        let x = middle(area.x(), area.width(), w);
        let y = middle(area.y(), area.height(), h);
        if self
            .window
            .set_position(WindowPos::Positioned(x), WindowPos::Positioned(y))
        {
            Ok(())
        } else {
            Err(Error("the window did not move".into()))
        }
    }

    /// `vid_win_borderless`
    pub fn set_borderless(&mut self, on: bool) {
        self.window.set_bordered(!on);
    }

    pub fn set_title(&mut self, title: &str) -> Result<()> {
        self.window
            .set_title(title)
            .map_err(|e| Error(e.to_string()))
    }

    /// Calls the player back from another window, until they come.
    pub fn flash(&mut self) -> Result<()> {
        Ok(self.window.flash(FlashOperation::UntilFocused)?)
    }

    /// The pointer goes away and the mouse only tells how far it moved, without the system's acceleration.
    pub fn hold_mouse(&self, on: bool) {
        self.mouse.set_relative_mouse_mode(&self.window, on);
    }

    pub fn holds_mouse(&self) -> bool {
        self.mouse.relative_mouse_mode(&self.window)
    }

    pub fn show_pointer(&self, on: bool) {
        self.mouse.show_cursor(on);
    }

    pub fn put_pointer(&self, x: f32, y: f32) {
        self.mouse.warp_mouse_in_window(&self.window, x, y);
    }

    /// A pointer of our own: RGBA, and the pixel that points.
    pub fn set_pointer(
        &mut self,
        rgba: &mut [u8],
        size: (u32, u32),
        tip: (i32, i32),
    ) -> Result<()> {
        let (w, h) = size;
        if u64::from(w) * u64::from(h) * 4 != rgba.len() as u64 {
            return Err(Error("a pointer of another size".into()));
        }
        let picture = Surface::from_data(rgba, w, h, w * 4, PixelFormat::RGBA32)?;
        let pointer = Cursor::from_surface(picture, tip.0, tip.1)?;
        pointer.set();
        self.pointer = Some(pointer);
        Ok(())
    }

    /// While something is being written: [`crate::Event::Text`] comes, and the system may show its keyboard.
    pub fn take_text(&self, on: bool) {
        let text = self.window.subsystem().text_input();
        if on {
            text.start(&self.window);
        } else {
            text.stop(&self.window);
        }
    }
}
