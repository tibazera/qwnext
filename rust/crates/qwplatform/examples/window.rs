//! A window with everything of this crate, to try by hand or from a script: shows a moving color, plays a tone, and writes
//! every event. `window [--seconds N] [--at X,Y] [--fps N] [--hold]`; `--at` makes it a test window, which takes no focus,
//! hears nobody and presses its own keys. At the end it says how many times the loop asked for memory.
#![allow(clippy::unwrap_used, unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::CString;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use qwcore::client::mouse::MouseRate;
use qwcore::client::pacing::next_due;
use qwcore::client::sound::{Mixer, Wav};
use qwgpu::{Gpu, GpuOptions, Pace, Use, Window, has_layer};
use qwplatform::*;

struct Counting;
static ASKED: AtomicU64 = AtomicU64::new(0);

// SAFETY: hands everything on to the allocator of the system, unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ASKED.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller answers for the layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: it came from `alloc` above.
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Counting = Counting;

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let value = |name: &str| {
        let at = args.iter().position(|a| a == name)?;
        args.get(at + 1)
    };
    let number = |name: &str, usual: u64| value(name).and_then(|v| v.parse().ok()).unwrap_or(usual);
    let test = value("--at").and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    });

    let mut platform = Platform::new(test.is_some())?;
    for m in platform.monitors()? {
        println!(
            "monitor {} at {:?}: {:?}, {} modes",
            m.name,
            m.place,
            m.mode,
            m.modes.len()
        );
    }
    let screen = platform.open_window(&WindowOptions {
        title: "QWNext: window",
        size: (960, 540),
        place: test.map_or(Place::Anywhere, |(x, y)| Place::Test(x, y)),
        fullscreen: false,
    })?;
    let extensions = screen.vulkan_extensions()?;
    let gpu = Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation"),
        device: None,
        instance_extensions: extensions
            .into_iter()
            .map(CString::new)
            .collect::<std::result::Result<_, _>>()?,
    })?;
    println!("card {}", gpu.name());
    // SAFETY: the instance lives in `gpu`, which the window holds on to; `screen` goes after both.
    let mut window = unsafe {
        let surface = screen.vulkan_surface(gpu.instance())?;
        Window::new(&gpu, surface)?
    };

    let mixer = Arc::new(Mutex::new(Mixer::default()));
    let tone = Arc::new(Wav {
        rate: 22050,
        samples: (0..4410).map(|k| (k as f32 * 0.08).sin() * 0.1).collect(),
        loop_start: None,
    });
    let speaker = match platform.open_sound(
        SoundOptions {
            khz: 48,
            block: 256,
        },
        mixer.clone(),
    ) {
        Ok(speaker) => {
            println!(
                "sound at {} Hz, {} at a time",
                speaker.rate(),
                speaker.block()
            );
            Some(speaker)
        }
        Err(e) => {
            println!("no sound: {e}");
            None
        }
    };
    if test.is_none() {
        mixer.lock().unwrap().start(1, 1, &tone, 1.0, 0.0, [0.0; 3]);
    }
    if args.iter().any(|a| a == "--hold") {
        screen.hold_mouse(true);
        println!("holds the mouse: {}", screen.holds_mouse());
    }
    screen.take_text(true);

    let end = now() + number("--seconds", 5) * 1_000_000_000;
    let slice = 1_000_000_000 / number("--fps", 500).max(1);
    let (mut due, mut frames, mut late) = (now(), 0u64, 0u64);
    let mut rate = MouseRate::default();
    let mut asked = [0; 2]; // the events, the drawing
    let mut counted = 0u64;
    'game: while now() < end {
        wait_until(due);
        if frames > 100 {
            late = late.max(now() - due);
        }
        due = next_due(due, now(), slice);
        let before = ASKED.load(Ordering::Relaxed);
        let mut said = false;
        if test.is_some() {
            let event = Event::Motion {
                at: now(),
                moved: [1.0, 0.0],
                place: [0.0; 2],
            };
            platform.push(event);
        }
        while let Some(event) = platform.next_event() {
            match event {
                Event::Quit => break 'game,
                Event::Motion { at, moved, .. } => {
                    rate.add(at, moved[0], moved[1]);
                    if test.is_none() {
                        println!("{event:?}");
                        said = true;
                    }
                }
                _ => {
                    println!("{event:?}");
                    said = true;
                }
            }
        }
        let drawing = ASKED.load(Ordering::Relaxed);
        if let Some(mut frame) = window.begin(screen.size(), Pace::Free)? {
            let shade = (frames % 1000) as f32 / 1000.0;
            frame
                .commands
                .discard(&frame.image, Use::Shown, Use::CopyTarget);
            frame
                .commands
                .clear(&frame.image, [0.0, shade * 0.3, shade, 1.0]);
            window.show(frame, Use::CopyTarget)?;
            frames += 1;
        }
        // the first frames build what is used again and again
        if frames > 100 && !said {
            asked[0] += drawing - before;
            asked[1] += ASKED.load(Ordering::Relaxed) - drawing;
            counted += 1;
        }
    }
    println!(
        "{frames} frames, {counted} of them counted: {} requests for memory by events and sound, {} by the drawing",
        asked[0], asked[1]
    );
    println!(
        "latest frame {:.3} ms after its time; mouse {:?}",
        late as f64 / 1e6,
        rate.result()
    );
    println!(
        "{:?}, place {:?}, {} Hz, scale {}",
        screen.state(),
        screen.place(),
        screen.hz(),
        screen.scale()
    );
    drop(speaker);
    drop(window);
    let wrong = gpu.validation_messages();
    println!("validation messages: {wrong}");
    if wrong > 0 {
        return Err("the validation layers complained".into());
    }
    Ok(())
}
