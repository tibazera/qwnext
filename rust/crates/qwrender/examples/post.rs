#![allow(clippy::print_stdout)]
use qwrender::{Post, jitter};

fn main() -> qwgpu::Result<()> {
    for scale in [0, 25, 33, 50, 67, 75, 99, 100, 151, 200, 250] {
        for width in [1, 63, 1280, 1921] {
            let [w, h] = Post {
                scale,
                ..Default::default()
            }
            .size([width, 719]);
            println!("{w} {h}");
            if w <= width {
                for i in 0..260 {
                    let [x, y] = jitter(i, w, width)?.map(f32::to_bits);
                    println!("{x:08x} {y:08x}");
                }
            }
        }
    }
    Ok(())
}
