#![allow(clippy::unwrap_used)]
use super::*;
use qwcore::fs::ArtPack;
use std::{
    cell::Cell,
    io::{BufRead, BufReader},
    net::TcpListener,
    thread,
};

thread_local! {
    static CUT:Cell<usize>=const{Cell::new(0)};
    pub static FULL:Cell<bool>=const{Cell::new(false)};
}
pub fn step() {
    CUT.with(|n| {
        if n.get() > 0 {
            n.set(n.get() - 1);
            if n.get() == 0 {
                std::panic::resume_unwind(Box::new(()));
            }
        }
    })
}

pub(super) fn folder(label: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("web-{}-{label}", std::process::id()));
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir(&root).unwrap();
    root
}

pub(super) fn original(root: &Path) {
    for name in [PROGRAM, "qwnext/ui/a", "qwnext/configs/mine"] {
        fs::write(path(root, name).unwrap(), "old").unwrap();
    }
}

fn install(root: &Path) -> io::Result<()> {
    let mut t = install::Transaction::new(root)?;
    for name in [PROGRAM, "qwnext/ui/b", "qwnext/ui/a", "qwnext/configs/mine"] {
        t.stage(name, b"new", false)?;
    }
    t.commit()
}

pub(super) fn verify(root: &Path, new: bool) {
    for name in [PROGRAM, "qwnext/ui/a"] {
        assert_eq!(
            fs::read(root.join(name)).unwrap(),
            if new { b"new" } else { b"old" }
        );
    }
    assert_eq!(root.join("qwnext/ui/b").exists(), new);
    assert_eq!(fs::read(root.join("qwnext/configs/mine")).unwrap(), b"old");
}

#[test]
fn every_cut() {
    for back in [false, true] {
        for cut in 1..=13 {
            let root = folder("cuts");
            original(&root);
            if back {
                install(&root).unwrap();
            }
            CUT.set(cut);
            let result = std::panic::catch_unwind(|| {
                if back {
                    rollback(&root)
                } else {
                    install(&root)
                }
            });
            CUT.set(0);
            recover(&root).unwrap();
            recover(&root).unwrap();
            let committed = root.join("qwnext/update/previous").exists();
            verify(&root, committed);
            if committed {
                rollback(&root).unwrap();
                verify(&root, false);
            }
            fs::remove_dir_all(&root).unwrap();
            if let Ok(r) = result {
                r.unwrap();
                assert_eq!(cut, if back { 6 } else { 12 });
                break;
            }
        }
    }
}

#[test]
fn replacement_error() {
    let root = folder("locked");
    original(&root);
    let mut t = install::Transaction::new(&root).unwrap();
    for name in [PROGRAM, "qwnext/ui/b", "qwnext/ui/a"] {
        t.stage(name, b"new", false).unwrap();
    }
    #[cfg(windows)]
    let lock = {
        use std::os::windows::fs::OpenOptionsExt;
        File::options()
            .read(true)
            .share_mode(0)
            .open(root.join("qwnext/ui/a"))
            .unwrap()
    };
    #[cfg(not(windows))]
    fs::remove_file(root.join("qwnext/update/a/2.new")).unwrap();
    assert!(t.commit().is_err());
    #[cfg(windows)]
    drop(lock);
    verify(&root, false);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn containment() {
    let root = folder("paths");
    for name in [
        "",
        "../a",
        "/a",
        "C:/x",
        "a:b",
        "a\\b",
        "a/nul.txt",
        "COM2",
        "a/AuX .cfg",
        "Lpt³",
        "x. ",
        "x.",
        "a//b",
        "a/./b",
        "PRN",
        "x\0",
        "a/CONOUT$",
        "../",
    ] {
        assert!(path(&root, name).is_err(), "{name}");
    }
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    let link = root.join("maps");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_dir(&outside, &link) {
        assert_eq!(e.raw_os_error(), Some(1314));
        eprintln!("no permission to create a Windows symlink");
        fs::remove_dir_all(root).unwrap();
        return;
    }
    assert!(path(&root, "maps/sub/a").is_err());
    assert!(!outside.join("sub").exists());
    fs::remove_dir_all(root).unwrap();
}

fn site(replies: Vec<String>) -> (Web, String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let web = Web {
        loopback: Some(addr.to_string().parse().unwrap()),
    };
    let worker = thread::spawn(move || {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = String::new();
            for line in BufReader::new(&stream).lines() {
                let s = line.unwrap();
                if s.is_empty() {
                    break;
                }
                req += &s;
                req.push('\n');
            }
            assert!(
                req.lines()
                    .any(|s| s.eq_ignore_ascii_case("user-agent: QWNext"))
            );
            requests.push(req.to_lowercase());
            write!(stream, "HTTP/1.1 {reply}").unwrap();
        }
        requests
    });
    (web, format!("http://{addr}/"), worker)
}

fn ok(data: &str) -> String {
    format!(
        "200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
        data.len()
    )
}

#[test]
fn resume_cancel_and_limits() {
    let root = folder("resume");
    let target = root.join("x");
    let part = root.join("x.part");
    let hash = sha256(b"abcd");
    let (web, url, worker) = site(vec![
        "200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nab".into(),
        "206 Partial Content\r\nContent-Range: bytes 1-3/4\r\nContent-Length: 2\r\n\r\ncd".into(),
        "206 Partial Content\r\nContent-Range: bytes 2-3/4\r\nContent-Length: 2\r\n\r\ncd".into(),
        ok("abcde"),
        ok("bad!"),
        ok("abcd"),
        "302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n".into(),
    ]);
    assert!(Web::default().request(&url, None).is_err());
    assert!(
        web.fetch(&url, &target, 4, &hash, true, |n| if n == 0 {
            Action::Continue
        } else {
            Action::Pause
        })
        .is_err()
    );
    assert!(!target.exists());
    assert_eq!(fs::read(&part).unwrap(), b"ab");
    let alias = root.join("alias");
    fs::hard_link(&part, &alias).unwrap();
    let get = || web.fetch(&url, &target, 4, &hash, true, |_| Action::Continue);
    assert!(get().is_err());
    assert_eq!(fs::read(&part).unwrap(), b"ab");
    get().unwrap();
    assert_eq!(fs::read(alias).unwrap(), b"ab");
    assert_eq!(fs::read(&target).unwrap(), b"abcd");
    assert!(get().is_err());
    assert!(get().is_err());
    assert!(
        web.fetch(&url, &target, 4, &hash, true, |n| if n == 0 {
            Action::Continue
        } else {
            Action::Cancel
        })
        .is_err()
    );
    assert!(!part.exists());
    assert_eq!(fs::read(&target).unwrap(), b"abcd");
    assert!(get().is_err());
    let req = worker.join().unwrap();
    assert!(req[2].contains("range: bytes=2-"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn art_repair_and_release() {
    const PACKS: [ArtPack; 2] = [
        ArtPack {
            name: "one.zip",
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        },
        ArtPack {
            name: "two.zip",
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        },
    ];
    let root = folder("art");
    let list = format!(
        "version 0.2.0\r\nfile a.zip\nsha256 {}\nsize 3\nnotes two words\n",
        PACKS[0].sha256
    );
    let (web, url, worker) = site(vec![
        ok(&list),
        ok(&list),
        ok(&list),
        ok("abc"),
        ok("abc"),
        ok("bad"),
        ok("abc"),
        ok("abc"),
    ]);
    assert!(web.check(&url, "0.2", false).unwrap().is_none());
    assert!(web.check(&url, "0.3", true).unwrap().is_none());
    let r = web.check(&url, "0.2.0", true).unwrap().unwrap();
    r.fetch(&web, &url, &root, |_| Action::Continue).unwrap();
    assert!(r.install(&root).is_err());
    let art = || web.packs(&url, &root, true, &PACKS, |_, _| Action::Continue);
    assert!(art().is_err());
    let one = root.join(qwcore::fs::ART_FOLDER).join("one.zip");
    assert!(!one.exists());
    art().unwrap();
    fs::write(&one, "bad").unwrap();
    art().unwrap();
    assert_eq!(fs::read(one).unwrap(), b"abc");
    assert_eq!(worker.join().unwrap().len(), 8);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn full_disk_keeps_previous_version() {
    let root = folder("full");
    original(&root);
    install(&root).unwrap();
    FULL.set(true);
    assert_eq!(
        install(&root).unwrap_err().kind(),
        io::ErrorKind::StorageFull
    );
    FULL.set(false);
    recover(&root).unwrap();
    verify(&root, true);
    rollback(&root).unwrap();
    verify(&root, false);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn dropped_connection_and_plain_request() {
    let root = folder("dropped");
    let target = root.join("x");
    let (web, url, worker) = site(vec![
        ok("hello"),
        "200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nab".into(),
        "206 Partial Content\r\nContent-Range: bytes 2-3/4\r\nContent-Length: 2\r\n\r\ncd".into(),
        ok("abcd"),
        ok(&"a".repeat(65537)),
    ]);
    assert_eq!(web.request(&url, None).unwrap(), (200, b"hello".to_vec()));
    let get = || {
        web.fetch(&url, &target, 4, &sha256(b"abcd"), true, |_| {
            Action::Continue
        })
    };
    get().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"abcd");
    fs::write(root.join("x.part"), b"xy").unwrap();
    get().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"abcd");
    assert!(web.list(&url).is_err());
    let req = worker.join().unwrap();
    assert!(req[2].contains("range: bytes=2-"));
    assert!(req[3].contains("range: bytes=2-"));
    fs::remove_dir_all(root).unwrap();
}

/// A release as published: `QWNEXT_PACKAGE=FILE.zip cargo test -p qwweb -- --ignored`.
#[test]
#[ignore = "needs a published package"]
fn whole_package() {
    let data = fs::read(std::env::var("QWNEXT_PACKAGE").unwrap()).unwrap();
    let root = folder("package");
    let list = format!("version 1\nfile a.zip\nsha256 {}\n", sha256(&data));
    fs::write(path(&root, "qwnext/update/package").unwrap(), data).unwrap();
    parse_release(&list).unwrap().install(&root).unwrap();
    assert!(root.join(PROGRAM).is_file());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn asset_publication() {
    use qwcore::proto::svc::Download;
    let root = folder("map");
    let mut transfer = Transfer::default();
    transfer.start("maps/one.bsp").unwrap();
    assert!(save_asset(&root, "qw", &transfer).is_err());
    let mut data = vec![0; 124];
    data[0] = 29;
    transfer
        .on_message(
            &Download::Classic {
                size: 124,
                percent: 100,
                data: data.clone(),
            },
            None,
            "",
        )
        .unwrap();
    save_asset(&root, "../bad", &transfer).unwrap();
    assert_eq!(fs::read(root.join("qw/maps/one.bsp")).unwrap(), data);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn second_update_and_missing_backup() {
    let root = folder("twice");
    original(&root);
    install(&root).unwrap();
    let mut t = install::Transaction::new(&root).unwrap();
    for name in [PROGRAM, "qwnext/ui/a"] {
        t.stage(name, b"last", false).unwrap();
    }
    t.commit().unwrap();
    rollback(&root).unwrap();
    verify(&root, true);
    install(&root).unwrap();
    fs::remove_file(root.join("qwnext/update/a/0.old")).unwrap();
    assert!(rollback(&root).is_err());
    assert!(!recovery_pending(&root).unwrap());
    verify(&root, true);
    fs::remove_dir_all(root).unwrap();
}
