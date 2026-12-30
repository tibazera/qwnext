//! The window, the keys and the mouse. The keys cannot be changed yet: that comes with the settings (stage 05).

use std::sync::Arc;
use std::time::Duration;

use qwcore::client::live::Session;
use qwcore::client::look::Look;
use qwrender::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton};
use winit::event::{MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::Failure;
use crate::game::{Game, Input};

/// `m_yaw` and `m_pitch`: degrees for each step of the mouse, before the sensitivity.
const TURN: f32 = 0.022;
/// The server cuts it to its `sv_maxspeed`.
const SPEED: i16 = 400;
const LONGEST_LINE: usize = 100;

pub struct Settings {
    pub base: std::path::PathBuf,
    pub sensitivity: f32,
    pub fov: f32,
    pub look: Look,
    pub vsync: bool,
    pub fullscreen: bool,
}

/// What is down now.
#[derive(Default)]
struct Keys {
    /// Forward, back, left, right, up, down.
    ways: [bool; 6],
    /// Attack and jump, each by the keyboard or the mouse.
    buttons: [bool; 4],
}

struct App {
    settings: Settings,
    /// Until the window is open.
    session: Option<Session>,
    // the game ends before the renderer, and the renderer before the window
    open: Option<(Game, Renderer, Arc<Window>)>,
    keys: Keys,
    input: Input,
    /// Ours is the mouse.
    captured: bool,
    focused: bool,
    failed: Option<Failure>,
}

fn axis(more: bool, less: bool) -> i16 {
    SPEED * (i16::from(more) - i16::from(less))
}

impl App {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), Failure> {
        let Some(session) = self.session.take() else {
            return Ok(());
        };
        let full = self.settings.fullscreen;
        let attributes = Window::default_attributes()
            .with_title("QWNext (Rust)")
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        let window = Arc::new(events.create_window(attributes)?);
        let size = window.inner_size();
        let size = [size.width, size.height];
        let mut renderer = Renderer::new(window.clone(), size, self.settings.vsync)?;
        println!("drawing with {}", renderer.gpu());
        let base = self.settings.base.clone();
        let (fov, look) = (self.settings.fov, self.settings.look.clone());
        let game = Game::new(session, base, fov, look, &mut renderer)?;
        self.open = Some((game, renderer, window));
        self.capture(true);
        Ok(())
    }

    fn capture(&mut self, wanted: bool) {
        let Some((_, _, window)) = &self.open else {
            return;
        };
        self.captured = wanted;
        self.keys = Keys::default();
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
        if let Some((game, _, _)) = self.open.take() {
            game.leave();
        }
        events.exit();
    }

    /// One frame, with what came in since the last.
    fn frame(&mut self) -> Result<(), Failure> {
        let Some((game, renderer, _)) = &mut self.open else {
            return Ok(());
        };
        let [forward, back, left, right, up, down] = self.keys.ways;
        self.input.walk = [axis(forward, back), axis(right, left), axis(up, down)];
        let [a, b, c, d] = self.keys.buttons;
        self.input.buttons = u8::from(a || b) | u8::from(c || d) << 1;
        let input = Input {
            impulse: std::mem::take(&mut self.input.impulse),
            turn: std::mem::take(&mut self.input.turn),
            ..self.input.clone()
        };
        game.frame(&input, renderer)
    }

    /// While a line is written, the keys go to it.
    fn write(&mut self, key: &KeyEvent) {
        let Some(line) = &mut self.input.chat else {
            return;
        };
        match key.physical_key {
            PhysicalKey::Code(KeyCode::Escape) => self.input.chat = None,
            PhysicalKey::Code(KeyCode::Backspace) => _ = line.pop(),
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => {
                let line = self.input.chat.take().unwrap_or_default();
                if let Some((game, _, _)) = &mut self.open
                    && !line.trim().is_empty()
                {
                    game.say(&line);
                }
            }
            _ => {
                // the letters of the game have no accents
                let typed = key.text.as_deref().unwrap_or_default().chars();
                let typed = typed.filter(|c| c.is_ascii() && !c.is_ascii_control());
                line.extend(typed.take(LONGEST_LINE.saturating_sub(line.len())));
            }
        }
    }

    fn key(&mut self, events: &ActiveEventLoop, key: &KeyEvent) {
        let down = key.state == ElementState::Pressed;
        if self.input.chat.is_some() && down {
            return self.write(key);
        }
        let PhysicalKey::Code(code) = key.physical_key else {
            return;
        };
        let way = match code {
            KeyCode::KeyW | KeyCode::ArrowUp => Some(0),
            KeyCode::KeyS | KeyCode::ArrowDown => Some(1),
            KeyCode::KeyA => Some(2),
            KeyCode::KeyD => Some(3),
            KeyCode::KeyE => Some(4),
            KeyCode::KeyC => Some(5),
            _ => None,
        };
        if let Some(way) = way {
            self.keys.ways[way] = down;
        }
        match code {
            KeyCode::ControlLeft => self.keys.buttons[0] = down,
            KeyCode::Space => self.keys.buttons[2] = down,
            KeyCode::Tab => self.input.scores = down,
            _ => {}
        }
        if !down || key.repeat {
            return;
        }
        match code {
            KeyCode::Digit1 => self.input.impulse = 1,
            KeyCode::Digit2 => self.input.impulse = 2,
            KeyCode::Digit3 => self.input.impulse = 3,
            KeyCode::Digit4 => self.input.impulse = 4,
            KeyCode::Digit5 => self.input.impulse = 5,
            KeyCode::Digit6 => self.input.impulse = 6,
            KeyCode::Digit7 => self.input.impulse = 7,
            KeyCode::Digit8 => self.input.impulse = 8,
            KeyCode::KeyT | KeyCode::Enter => {
                self.keys = Keys::default();
                self.input.chat = Some(String::new());
            }
            KeyCode::Escape => self.capture(!self.captured),
            KeyCode::F10 => self.end(events, None),
            KeyCode::F11 => {
                if let Some((_, _, window)) = &self.open {
                    let full = window.fullscreen().is_none();
                    window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
                }
            }
            _ => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Err(e) = self.open(events) {
            self.end(events, Some(e));
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.end(events, None),
            WindowEvent::Resized(PhysicalSize { width, height }) => {
                if let Some((_, renderer, _)) = &mut self.open {
                    renderer.resize([width, height]);
                }
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.keys = Keys::default(); // nobody tells when they are let go
                self.input.scores = false;
                if focused && self.captured {
                    self.capture(true);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(events, &event),
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                if !self.captured {
                    if down {
                        self.capture(true);
                    }
                    return;
                }
                match button {
                    MouseButton::Left => self.keys.buttons[1] = down,
                    MouseButton::Right => self.keys.buttons[3] = down,
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.captured => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(at) => at.y as f32,
                };
                // the next weapon, and the one before
                self.input.impulse = if up > 0.0 { 10 } else { 12 };
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.captured
            && self.focused
        {
            let turn = TURN * self.settings.sensitivity;
            self.input.turn[0] += y as f32 * turn;
            self.input.turn[1] -= x as f32 * turn;
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Err(e) = self.frame() {
            self.end(events, Some(e));
        }
        if !self.focused {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Until the window is closed or the server lets us go.
pub fn play(session: Session, settings: Settings) -> Result<(), Failure> {
    let events = EventLoop::new()?;
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        settings,
        session: Some(session),
        open: None,
        keys: Keys::default(),
        input: Input::default(),
        captured: false,
        focused: true,
        failed: None,
    };
    events.run_app(&mut app)?;
    app.failed.map_or(Ok(()), Err)
}
