//! Flat drawing under the validation layers. Without Vulkan this passes without testing, unless `QWNEXT_REQUIRE_GPU` is set.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use qwcore::ui::{Draw, Overlay, PictureChange, Vertex};
use qwcore::world::Picture;
use qwgpu::*;
use qwrender::Flats;

const SIDE: u32 = 64;

fn square(o: &mut Overlay, x: f32, color: [u8; 4], draw: Draw) {
    let first = o.vertices.len() as u32;
    for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        o.vertices.push(Vertex {
            pos: [x + u * 16.0, v * 16.0],
            color,
            uv: [u, v],
            z: 0.0,
        });
    }
    o.draws.push(Draw {
        first: o.indices.len() as u32,
        count: 6,
        ..draw
    });
    o.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
}

#[test]
fn draws_over_the_frame() {
    let gpu = Gpu::new(&GpuOptions {
        validation: has_layer(c"VK_LAYER_KHRONOS_validation"),
        device: None,
        instance_extensions: Vec::new(),
    });
    let gpu = match gpu {
        Ok(gpu) => gpu,
        Err(e) => {
            assert!(std::env::var_os("QWNEXT_REQUIRE_GPU").is_none(), "{e}");
            return println!("skipped: {e}");
        }
    };
    let mut flats = Flats::new(&gpu).unwrap();
    let green = Picture {
        w: 1,
        h: 1,
        rgba: vec![0, 255, 0, 255],
        packed: None,
    };
    let new = |id| PictureChange::New {
        id,
        picture: green.clone(),
        tiles: false,
    };
    let mut changes = vec![new(7), new(8), PictureChange::Gone(8)];
    flats.change(&mut changes).unwrap();
    assert!(changes.is_empty());

    let mut o = Overlay::default();
    let white = [255; 4];
    square(&mut o, 0.0, [128, 0, 0, 128], Draw::default()); // half of a red
    let picture = |picture| Draw {
        picture,
        ..Draw::default()
    };
    square(&mut o, 16.0, white, picture(7));
    square(&mut o, 32.0, white, picture(8)); // gone: white
    let moved = Draw {
        shift: [0.0, 32.0],
        cut: 1,
        clip: [-5, 32, 13, 1000],
        ..picture(7)
    };
    square(&mut o, 0.0, white, moved);
    let nothing = Draw {
        cut: 1,
        clip: [900, 0, i32::MAX, 5],
        ..Draw::default()
    };
    square(&mut o, 48.0, white, nothing);

    let format = vk::Format::R8G8B8A8_UNORM;
    let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC;
    let desc = ImageDesc {
        usage,
        ..ImageDesc::flat(SIDE, SIDE, format)
    };
    let image = Image::new(&gpu, &desc).unwrap();
    let back = HostBuffer::for_reading(&gpu, u64::from(SIDE * SIDE * 4)).unwrap();
    let mut commands = Commands::new(&gpu).unwrap();
    flats.begin(0, &o).unwrap();
    commands.discard(&image, Use::Nothing, Use::ColorTarget);
    let mut pass = commands
        .draw(&Pass {
            colors: &[Color {
                image: &image,
                load: Load::Clear([0.0, 0.0, 1.0, 1.0]),
                resolve: None,
                keep: true,
            }],
            depth: None,
        })
        .unwrap();
    let kind = (format, 1, None);
    flats.draw(&mut pass, 0, &o, (SIDE, SIDE), kind).unwrap();
    drop(pass);
    commands.transition(&image, Use::ColorTarget, Use::CopySource);
    commands.copy_from_image(&image, &back).unwrap();
    gpu.wait(commands.submit().unwrap()).unwrap();
    let pixels = back.read(0, back.size() as usize).unwrap();
    let at = |x: u32, y: u32| {
        let i = ((y * SIDE + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    assert_eq!(at(5, 5), [128, 0, 127]);
    assert_eq!(at(20, 5), [0, 255, 0]);
    assert_eq!(at(40, 5), [255; 3]);
    assert_eq!((at(5, 40), at(10, 40)), ([0, 255, 0], [0, 0, 255]), "cut");
    assert_eq!(at(55, 2), [0, 0, 255]);

    o.indices[0] = 999;
    assert!(flats.begin(1, &o).is_err());
    assert_eq!(gpu.validation_messages(), 0);
}
