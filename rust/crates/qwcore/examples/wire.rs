//! Adapter for tools/compat/check.py --scenario wire --candidate PATH.
use qwcore::proto::Reader;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = [255, 254, 255, 0, 0, 0, 128, 0, 0, 192, 63, 128, 255, 65, 0];
    let mut r = Reader::new(&bytes);
    println!("{}\n{}\n{}\n{}", r.s8()?, r.s16()?, r.s32()?, r.f32()?);
    for byte in r.string()? {
        println!("{byte}");
    }
    println!("{}", r.position());
    if r.s32().is_err() {
        println!("past-end {}", r.position());
    }
    Ok(())
}
