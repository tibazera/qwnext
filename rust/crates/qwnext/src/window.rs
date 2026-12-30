//! The window: what the keyboard and the mouse do goes to the [`Client`], which draws in it.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use qwcore::world::image::to_png;
use qwrender::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton};
use winit::event::{MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::Failure;
use crate::client::{Client, Press, Setup};
use crate::keys;

/// Shorter waits than this are not left to the system, which may take longer.
const EXACT: Duration = Duration::from_millis(2);

struct App {
    /// Until the window is open.
    setup: Option<Setup>,
    server: Option<(String, bool)>,
    commands: String,
    // the client ends before the renderer, and the renderer before the window
    open: Option<(Client, Renderer, Arc<Window>)>,
    captured: bool,
    focused: bool,
    fullscreen: bool,
    alt: bool,
    /// When the next frame is due.
    next: Instant,
    failed: Option<Failure>,
}

impl App {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), Failure> {
        let Some(setup) = self.setup.take() else {
            return Ok(());
        };
        let config = crate::client::read_settings(&setup);
        self.fullscreen = config.is_on("fullscreen");
        let full = self.fullscreen.then_some(Fullscreen::Borderless(None));
        let attributes = Window::default_attributes()
            .with_title("QWNext (Rust)")
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_fullscreen(full);
        let window = Arc::new(events.create_window(attributes)?);
        let size = window.inner_size();
        let size = [size.width, size.height];
        let mut renderer = Renderer::new(window.clone(), size, config.is_on("vsync"))?;
        let mut client = Client::new(setup, &mut renderer)?;
        let line = format!("drawing with {}", renderer.gpu());
        client.shell.console.print(&line);
        client.shell.add(&self.commands);
        client.ask_news(false);
        if let Some((server, watch)) = self.server.take() {
            client.join(&server, watch);
        }
        self.open = Some((client, renderer, window));
        Ok(())
    }

    fn capture(&mut self, wanted: bool) {
        let Some((_, _, window)) = &self.open else {
            return;
        };
        self.captured = wanted;
        window.set_cursor_visible(!wanted);
        if wanted {
            let locked = window.set_cursor_grab(CursorGrabMode::Locked);
            // a system without it: the pointer stays inside, and what it would have moved counts
            _ = locked.or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
        } else {
            _ = window.set_cursor_grab(CursorGrabMode::None);
        }
    }

    fn end(&mut self, events: &ActiveEventLoop, why: Option<Failure>) {
        self.failed = why;
        if let Some((mut client, _, _)) = self.open.take() {
            client.leave();
        }
        events.exit();
    }

    fn frame(&mut self, events: &ActiveEventLoop) -> Result<(), Failure> {
        let Some((client, renderer, window)) = &mut self.open else {
            return Ok(());
        };
        client.frame(renderer)?;
        if let Some((size, pixels)) = renderer.take_shot() {
            let line = match keep(client.folder(), size, pixels) {
                Ok(name) => format!("screenshot: {name}"),
                Err(e) => format!("screenshot: {e}"),
            };
            client.shell.console.print(&line);
        }
        if std::mem::take(&mut client.screenshot) {
            renderer.want_shot();
        }
        renderer.set_vsync(client.shell.config.is_on("vsync"));
        let config = &client.shell.config;
        let full = config.is_on("fullscreen");
        if full != self.fullscreen {
            self.fullscreen = full;
            window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        }
        let most = config.number("cl_maxfps");
        let turns = client.turns() && self.focused;
        if client.quits {
            self.end(events, None);
            return Ok(());
        }
        if turns != self.captured {
            self.capture(turns);
        }
        // the menu has nothing to show a thousand times a second
        let most = match (turns, most > 0.0) {
            (true, true) => most.max(30.0),
            (true, false) => return Ok(()),
            (false, true) => most.clamp(30.0, 240.0),
            (false, false) => 240.0,
        };
        let step = Duration::from_secs_f32(1.0 / most);
        let now = Instant::now();
        self.next = (self.next + step).max(now.checked_sub(step).unwrap_or(now));
        if let Some(left) = self.next.checked_duration_since(now + EXACT) {
            std::thread::sleep(left);
        }
        while Instant::now() < self.next {
            std::hint::spin_loop();
        }
        Ok(())
    }

    fn key(&mut self, key: &KeyEvent) {
        let Some((client, _, _)) = &mut self.open else {
            return;
        };
        let down = key.state == ElementState::Pressed;
        let place = match key.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };
        if matches!(place, Some(KeyCode::AltLeft | KeyCode::AltRight)) {
            self.alt = down;
        }
        if self.alt && place == Some(KeyCode::Enter) {
            if down && !key.repeat {
                client.shell.add("toggle fullscreen");
            }
            return;
        }
        client.press(&Press {
            name: keys::name(key).as_deref(),
            console: place == Some(KeyCode::Backquote),
            text: key.text.as_deref(),
            down,
            repeat: key.repeat,
        });
    }
}

/// A frame into `screenshots` beside the settings. It is written in a thread of its own.
fn keep(folder: &Path, size: [u32; 2], pixels: Vec<u8>) -> std::io::Result<String> {
    let folder = folder.join("screenshots");
    std::fs::create_dir_all(&folder)?;
    let names = (0..100_000).map(|n| format!("qwnext{n:04}.png"));
    let mut free = names.filter(|n| !folder.join(n).exists());
    let name = free.next().unwrap_or_default();
    let file = folder.join(&name);
    std::fs::File::create_new(&file)?;
    std::thread::spawn(move || std::fs::write(file, to_png(size, &pixels)));
    Ok(name)
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Err(e) = self.open(events) {
            self.end(events, Some(e));
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let WindowEvent::CloseRequested = event {
            return self.end(events, None);
        }
        if let WindowEvent::KeyboardInput { event, .. } = &event {
            return self.key(event);
        }
        let Some((client, renderer, _)) = &mut self.open else {
            return;
        };
        match event {
            WindowEvent::Resized(PhysicalSize { width, height }) => {
                renderer.resize([width, height]);
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.alt = false;
                client.focus(focused);
                self.captured = false; // the system let go of it; the next frame takes it again
            }
            WindowEvent::CursorMoved { position, .. } => {
                client.point([position.x as f32, position.y as f32]);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                if button == MouseButton::Left {
                    client.hold_button(down);
                }
                client.press(&Press {
                    name: keys::button(button),
                    console: false,
                    text: None,
                    down,
                    repeat: false,
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(at) => at.y as f32 / 40.0,
                };
                if up != 0.0 {
                    client.wheel(up);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.captured
            && let Some((client, _, _)) = &mut self.open
        {
            client.moved([x as f32, y as f32]);
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Err(e) = self.frame(events) {
            self.end(events, Some(e));
        }
        if !self.focused {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Until the window is closed. `server`: where to go first, and whether only to watch.
/// `commands`: run at the start, as in the console.
pub fn run(setup: Setup, server: Option<(String, bool)>, commands: String) -> Result<(), Failure> {
    let events = EventLoop::new()?;
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        setup: Some(setup),
        server,
        commands,
        open: None,
        captured: false,
        focused: true,
        fullscreen: false,
        alt: false,
        next: Instant::now(),
        failed: None,
    };
    events.run_app(&mut app)?;
    app.failed.map_or(Ok(()), Err)
}
