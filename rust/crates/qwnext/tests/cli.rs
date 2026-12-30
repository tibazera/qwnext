//! Runs the built program.
#![allow(clippy::unwrap_used)] // helpers of a test file are not covered by allow-unwrap-in-tests

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qwnext"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn says_its_version() {
    let out = run(&["--version"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.trim_end(), format!("qwnext {}", qwcore::VERSION));
}

#[test]
fn refuses_anything_else() {
    for args in [
        &[][..],
        &["--connect", "x"],
        &["--version", "x"],
        &["host", "other"],
        &["host", "--play"],
        &["--map", "dm4"],
        &["host", "--fov", "wide"],
        &["host", "--size", "1x1"],
    ] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_picture_needs_the_game() {
    // refused before anything of the graphics card is asked for
    let args = [
        "--map",
        "dm4",
        "--picture",
        "x.ppm",
        "--basedir",
        "no such folder",
    ];
    let out = run(&args);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(text.contains("pak0.pak"), "{text}");
}
