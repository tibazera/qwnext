use qwweb::{newer_version, parse_release, sha256};
fn main() {
    for n in [0, 3, 55, 56, 64, 1024, 1048577] {
        println!("{}", sha256(&vec![b'a'; n]));
    }
    for a in ["0.1", "0.1.0", "0.1.0.1", "0.1.0.0.1", "0.10", "1"] {
        for b in ["0.1", "0.9.3", "1.0"] {
            println!("{}", u8::from(newer_version(a, b)));
        }
    }
    for name in [
        "maps/dm6.bsp",
        "skins/x+y.pcx",
        "maps/NUL.a.bsp",
        "maps/../x.bsp",
        "maps/a..bsp",
        "maps/a;b.bsp",
    ] {
        println!("{}", u8::from(qwcore::client::download::valid_name(name)));
    }
    for name in ["a.zip", "a.tar.gz", "../a", "-a", ".a", "a:b"] {
        let s = format!(
            "version 0.2.0\r\nfile {name}\nsize 1234\nnotes two\t words\nsha256 {}",
            sha256(&[])
        );
        for i in 0..=s.len() {
            if let Ok(r) = parse_release(&s[..i]) {
                println!("{} {} {} {}", r.version, r.file, r.size, r.notes);
            } else {
                println!("-");
            }
        }
    }
}
