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
#[test]
fn recovery_with_running_program() {
    use std::fs;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("startup-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let exe = root.join(qwweb::PROGRAM);
    fs::copy(env!("CARGO_BIN_EXE_qwnext"), &exe).unwrap();
    let update = root.join("qwnext/update");
    fs::create_dir_all(update.join("a")).unwrap();
    for (marker, arg) in [("previous", "--rollback"), ("pending", "--version")] {
        fs::copy(&exe, update.join("a/0.old")).unwrap();
        fs::write(root.join("readme"), "new").unwrap();
        fs::write(update.join("a/1.old"), "old").unwrap();
        let body = format!("a\n+{}\n+readme\n", qwweb::PROGRAM);
        fs::write(
            update.join(marker),
            format!("{}\n{body}", qwweb::sha256(body.as_bytes())),
        )
        .unwrap();
        let out = Command::new(&exe).arg(arg).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(!update.join("pending").exists());
        assert_eq!(fs::read(root.join("readme")).unwrap(), b"old");
        assert!(
            Command::new(&exe)
                .arg("--version")
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    fs::remove_dir_all(root).unwrap();
}
