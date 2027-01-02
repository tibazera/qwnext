//! Builds RmlUi, FreeType and the thin layer over them (`native/`) into static libraries.

fn main() {
    println!("cargo::rerun-if-changed=native");
    for file in ["charset.cpp", "charset.h"] {
        println!("cargo::rerun-if-changed=../../../src/ui/{file}");
    }
    println!("cargo::rerun-if-changed=../../../src/world/picture.h");
    // Always optimized: a debug RmlUi asks for the debug C++ library, which Rust does not link.
    let out = cmake::Config::new("native")
        .profile("Release")
        .build_target("qwui_native")
        .build();
    println!(
        "cargo::rustc-link-search=native={}",
        out.join("build/lib").display()
    );
    for lib in ["qwui_native", "rmlui", "freetype"] {
        println!("cargo::rustc-link-lib=static={lib}");
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo::rustc-link-lib=user32"); // a message box of RmlUi, which ours never shows
    } else {
        println!("cargo::rustc-link-lib=stdc++");
    }
}
