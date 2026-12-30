use super::*;

/// A folder of its own for one test, gone at its end.
pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let folder = std::env::temp_dir().join(format!("qwnext_{name}_{}", std::process::id()));
        _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Scratch(folder)
    }

    fn write(&self, name: &str, data: &[u8]) {
        let file = self.0.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }

    fn vfs(&self, gamedir: &str) -> Vfs {
        Vfs::new(&self.0, gamedir.as_bytes())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

fn pak(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut data, mut directory) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let mut entry = name.as_bytes().to_vec();
        entry.resize(56, 0);
        entry.extend((12 + data.len() as u32).to_le_bytes());
        entry.extend((content.len() as u32).to_le_bytes());
        directory.extend(entry);
        data.extend(*content);
    }
    let mut out = b"PACK".to_vec();
    out.extend((12 + data.len() as u32).to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    [out, data, directory].concat()
}

/// Name, stored bytes, size and method of each file.
fn zip(files: &[(&str, &[u8], u32, u16)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, packed, size, method) in files {
        let at = out.len() as u32;
        let mut common = vec![20, 0, 0, 0];
        common.extend(method.to_le_bytes());
        common.extend([0; 8]); // time and CRC
        common.extend((packed.len() as u32).to_le_bytes());
        common.extend(size.to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend([3, 0]); // an extra field that the directory does not have
        out.extend(name.as_bytes());
        out.extend([0; 3]);
        out.extend(*packed);
        directory.extend(b"PK\x01\x02\x14\0");
        directory.extend(&common);
        directory.extend([0; 12]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let size = directory.len() as u32;
    out.extend(directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([files.len() as u16; 2].iter().flat_map(|n| n.to_le_bytes()));
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}

const PACKED: [u8; 20] = [
    0x2b, 0x49, 0xad, 0x28, 0x29, 0x2d, 0x4a, 0x54, 0xc8, 0xcb, 0x2f, 0x4b, 0xd4, 0x51, 0x28, 0xc1,
    0xc9, 0x53, 0x04, 0x00,
];

#[test]
fn safe_paths() {
    for good in ["maps/dm3.bsp", "a", "a/.b/c..d"] {
        assert!(is_safe(good.as_bytes()), "{good}");
    }
    for bad in [
        "", "/a", "a/", "a//b", "../a", "a/../b", "./a", "c:/a", "a\\b", "a\0",
    ] {
        assert!(!is_safe(bad.as_bytes()), "{bad}");
    }
}

#[test]
fn the_search_goes_from_the_mod_to_id1() {
    let s = Scratch::new("order");
    s.write(
        "Id1/PAK0.PAK",
        &pak(&[("Maps/A.bsp", b"id pak0"), ("x.txt", b"pak0")]),
    );
    s.write("Id1/pak1.pak", &pak(&[("x.txt", b"pak1")]));
    s.write("Id1/pak3.pak", &pak(&[("x.txt", b"after a gap")]));
    s.write("Id1/x.txt", b"loose in id1");
    s.write("Id1/maps/b.bsp", b"b");
    let vfs = s.vfs("mod");
    assert_eq!(vfs.read("x.txt").unwrap(), b"pak1");
    assert_eq!(vfs.read_copy("x.txt", 1).unwrap(), b"pak0");
    assert_eq!(vfs.read_copy("x.txt", 2).unwrap(), b"loose in id1");
    assert_eq!(vfs.read_copy("x.txt", 3), None);
    assert_eq!(vfs.read("maps/a.BSP").unwrap(), b"id pak0");
    s.write("mod/x.txt", b"mod"); // a download can bring the folder of a mod
    assert_eq!(vfs.read("x.txt").unwrap(), b"mod");
    assert_eq!(s.vfs("../mod").read("x.txt").unwrap(), b"pak1");
    assert_eq!(vfs.files("maps"), [b"a.bsp", b"b.bsp"]);
    assert_eq!(vfs.read("../order"), None);
}

#[test]
fn archives_add_what_is_missing() {
    let s = Scratch::new("zips");
    s.write("qw/progs/a.mdl", b"loose");
    let first = zip(&[("both.txt", b"first", 5, 0), ("progs/a.mdl", b"new", 3, 0)]);
    s.write("qw/a.pk3", &first);
    let last = zip(&[
        ("Both.txt", b"last", 4, 0),
        ("packed.txt", &PACKED, 41, 8),
        ("liar.txt", &PACKED, 40, 8),
        ("odd.txt", &PACKED, 41, 12),
    ]);
    s.write("qw/b.PK3", &last);
    let vfs = s.vfs("qw");
    assert_eq!(vfs.read("both.txt").unwrap(), b"last");
    assert_eq!(
        vfs.read("packed.txt").unwrap(),
        b"textura nova, textura nova, textura nova!"
    );
    for missing in ["liar.txt", "odd.txt", "nothing.txt"] {
        assert_eq!(vfs.read(missing), None);
    }
    assert_eq!(vfs.read("progs/a.mdl").unwrap(), b"loose");
    assert_eq!(vfs.read_pack_first("progs/a.mdl").unwrap(), b"new");
    assert_eq!(vfs.folders("progs"), Vec::<Vec<u8>>::new());
}

#[test]
fn cut_and_changed_archives() {
    let s = Scratch::new("cut");
    let whole = zip(&[("cut.txt", b"cut", 3, 0)]);
    let paks = pak(&[("p.txt", b"pak")]);
    for n in 0..whole.len() {
        s.write("qw/c.pk3", &whole[..n]);
        assert_eq!(s.vfs("").read("cut.txt"), None);
        let mut bad = whole.clone();
        bad[n] ^= 0xff;
        s.write("qw/c.pk3", &bad);
        assert!(s.vfs("").read("cut.txt").is_none_or(|d| d.len() == 3));
    }
    for n in 0..paks.len() {
        s.write("qw/pak0.pak", &paks[..n]);
        assert_eq!(s.vfs("").read("p.txt"), None);
    }
}

#[cfg(unix)]
#[test]
fn links_lead_out_only_when_the_player_made_them() {
    use std::os::unix::fs::symlink;
    let (s, out) = (Scratch::new("links"), Scratch::new("elsewhere"));
    out.write("PAK0.PAK", &pak(&[("a.txt", b"hi")]));
    out.write("maps/b.txt", b"loose");
    symlink("/etc/passwd", out.0.join("maps/c.txt")).unwrap();
    symlink(&out.0, s.0.join("Id1")).unwrap();
    symlink(&out.0, s.0.join("evil")).unwrap();
    let vfs = s.vfs("");
    assert_eq!(vfs.read("a.txt").unwrap(), b"hi");
    assert_eq!(vfs.read("maps/b.txt").unwrap(), b"loose");
    assert_eq!(vfs.read("maps/c.txt"), None);
    fs::remove_file(s.0.join("Id1")).unwrap();
    let vfs = s.vfs("evil");
    assert_eq!((vfs.read("a.txt"), vfs.read("maps/b.txt")), (None, None));
}
