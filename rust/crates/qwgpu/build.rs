use std::{env, io, process::Command};

fn main() -> io::Result<()> {
    println!("cargo::rustc-check-cfg=cfg(fsr2)");
    println!("cargo::rerun-if-env-changed=VULKAN_SDK");
    println!("cargo::rerun-if-changed=native");
    let Some(sdk) = env::var_os("VULKAN_SDK") else {
        return Ok(());
    };
    for path in [
        "cmake/fsr2.cmake",
        "src/render/temporal.cpp",
        "src/render/temporal.h",
        "src/render/fsr2",
    ] {
        println!("cargo::rerun-if-changed=../../../{path}");
    }
    let out = env::var_os("OUT_DIR").ok_or(io::Error::other("OUT_DIR"))?;
    let dir = std::path::Path::new(&out).join("fsr");
    if !Command::new("cmake")
        .args(["-S", "native", "-B"])
        .arg(&dir)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .status()?
        .success()
        || !Command::new("cmake")
            .arg("--build")
            .arg(&dir)
            .args(["-j", "3", "--config", "Release"])
            .status()?
            .success()
    {
        return Err(io::Error::other("FSR 2 build"));
    }
    println!("cargo::rustc-cfg=fsr2");
    println!("cargo::rustc-link-search=native={}/lib", dir.display());
    println!(
        "cargo::rustc-link-search=native={}/lib",
        std::path::Path::new(&sdk).display()
    );
    println!("cargo::rustc-link-lib=static=temporal");
    println!("cargo::rustc-link-lib=static=qwfsr2");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo::rustc-link-lib=vulkan-1");
    } else {
        println!("cargo::rustc-link-lib=vulkan");
        println!("cargo::rustc-link-lib=stdc++");
    }
    Ok(())
}
