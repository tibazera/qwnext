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

#[test]
fn plays_synthetic_mvd_from_unicode_path_and_reports_missing_file() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "qwnext-demo-{}-{stamp}-ação.mvd",
        std::process::id()
    ));
    let mut bytes = vec![10, 6];
    bytes.extend_from_slice(&3_i32.to_le_bytes());
    bytes.extend_from_slice(&[3, 0, 100]);
    std::fs::write(&path, bytes).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_qwnext"))
        .arg("--demo")
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim_end(),
        "demo: length=0.010s serverdata=0 marks=0 finished=true"
    );
    let missing = Command::new(env!("CARGO_BIN_EXE_qwnext"))
        .arg("--demo")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
}
