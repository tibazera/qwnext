//! Compiles MVDSV, from `mvdsv/` as `update.sh` left it, with the same options as `CMakeLists.txt` of the C++ client.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=mvdsv");
    println!("cargo::rerun-if-changed=src/host.c");
    let windows = std::env::var("CARGO_CFG_TARGET_OS")? == "windows";
    // the layers of the system: one of each pair, and that of the server itself is inside host.c
    let system = if windows {
        "sys_win_shared.c"
    } else {
        "sys_posix.c"
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir("mvdsv")?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|file| {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let layer = name.starts_with("sys_") || name.starts_with("sv_sys_");
            name.ends_with(".c") && (!layer || name == system)
        })
        .collect();
    files.sort();
    files.extend(["mvdsv/pcre/get.c", "mvdsv/pcre/pcre.c", "src/host.c"].map(PathBuf::from));

    let mut build = cc::Build::new();
    build
        .files(files)
        .includes(["mvdsv", "mvdsv/qwprot"])
        .warnings(false) // not our code
        .extra_warnings(false)
        .opt_level(2); // as slow as it is without, a game with bots would not keep its pace in a debug build
    for name in [
        "SERVERONLY",
        "USE_PR2",
        "SV_HAS_CSQC",
        "WITH_VOICECHAT",
        "__LITTLE_ENDIAN__Q__",
        "_CONSOLE",
    ] {
        build.define(name, None);
    }
    build.flag_if_supported("-w");
    build.compile("qwserver");
    let libraries: &[&str] = if windows {
        &["ws2_32", "winmm", "user32", "advapi32", "shell32"]
    } else {
        &["m", "dl", "pthread"]
    };
    for library in libraries {
        println!("cargo::rustc-link-lib={library}");
    }
    Ok(())
}
