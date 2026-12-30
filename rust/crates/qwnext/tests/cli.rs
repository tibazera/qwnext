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
    for args in [&[][..], &["--connect", "x"], &["--version", "x"]] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}
