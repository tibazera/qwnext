use super::*;

#[test]
fn stuffed_text_is_split_as_the_console_does() {
    let split = |t: &'static [u8]| commands(t).collect::<Vec<_>>();
    assert_eq!(split(b"a;b\nc \"d;e\"\n"), [&b"a"[..], b"b", b"c \"d;e\""]);
    assert_eq!(split(b"a \"open\nb;c"), [&b"a \"open"[..], b"b", b"c"]);
    assert_eq!(first_word(b"  cmd  new 1"), (&b"cmd"[..], &b"new 1"[..]));
}

#[test]
fn only_the_address_probe_is_sent() {
    for good in [&b"ip 3 123456"[..], b"ip 31 -5"] {
        assert!(is_address_probe(good));
    }
    for bad in [
        &b"ip 32 1"[..],
        b"ip 3",
        b"ip 3 1 2",
        b"ip x 1",
        b"rcon a",
        b"ip 3 1;x",
        b"ip 3 ",
    ] {
        assert!(!is_address_probe(bad));
    }
}

#[test]
fn the_player_cannot_break_the_connect_line() {
    let options = Options {
        name: "a\\b\"c\nd".to_owned(),
        password: "x".to_owned(),
        base: PathBuf::from("/nowhere"),
        ..Default::default()
    };
    let announced = Extensions {
        fte: 8,
        ..Default::default()
    };
    let packet = connect_packet(&options, 7, b"123", announced);
    let text = String::from_utf8(packet).unwrap();
    assert!(
        text.starts_with("connect 28 7 123 \"\\name\\abcd\\spectator\\0\\rate\\25000\\"),
        "{text}"
    );
    assert!(
        text.contains("\\password\\x\\") && text.ends_with("\"\n0x58455446 0x8\n"),
        "{text}"
    );
}

mod downloading {
    use super::*;
    use crate::proto::protocol::{FTE, FTE_CHUNKED_DOWNLOADS, VERSION};
    use std::net::UdpSocket;
    use std::thread::JoinHandle;

    const CHUNK: usize = 1024;

    /// A folder for one test, gone with it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let name = format!("qwnext-live-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn save(base: &Path, game: &str, file: &Transfer) -> io::Result<()> {
        let (name, bytes) = file.complete().ok_or(io::ErrorKind::InvalidData)?;
        let to = base.join(game).join(name);
        std::fs::create_dir_all(to.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        std::fs::write(to, bytes)
    }

    /// As small as a map can be: the version and 15 empty lumps.
    fn tiny_map(size: usize) -> Vec<u8> {
        let mut map = vec![0; size.max(4 + 15 * 8)];
        map[0] = 29;
        map
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Way {
        Chunked,
        Classic,
        Refused,
    }

    /// A server with one map: takes the signon until `prespawn`, or 10 s, and returns the commands that it got.
    fn server(way: Way, map: Vec<u8>) -> (String, JoinHandle<Vec<String>>) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap().to_string();
        let wait = Some(Duration::from_millis(100));
        socket.set_read_timeout(wait).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let run = move || {
            let (mut heard, mut sequence, mut reliable) = (Vec::new(), 0u32, 0u32);
            let mut at = 0;
            let mut buf = [0; 4096];
            while Instant::now() < until {
                let Ok((size, from)) = socket.recv_from(&mut buf) else {
                    continue;
                };
                let packet = &buf[..size];
                let say = |text: &[u8]| _ = socket.send_to(text, from).unwrap();
                if packet.starts_with(&OUT_OF_BAND) {
                    if packet[4..].starts_with(b"getchallenge") {
                        let mut w = Writer::default();
                        w.bytes.extend(OUT_OF_BAND);
                        w.bytes.extend(b"c123\0");
                        w.s32(FTE as i32);
                        w.s32(FTE_CHUNKED_DOWNLOADS as i32);
                        say(&w.bytes);
                    } else {
                        say(b"\xff\xff\xff\xffj");
                    }
                    continue;
                }
                let theirs = u32::from_le_bytes(packet[..4].try_into().unwrap());
                let mut w = Writer::default();
                let chunked = way != Way::Classic;
                reliable ^= theirs >> 31;
                sequence += 1;
                w.s32((sequence).cast_signed());
                w.s32((theirs & 0x7fff_ffff | reliable << 31).cast_signed());
                // whatever is text in there; the moves do not look like these
                for line in packet[10..].split(|&c| c < 32) {
                    let line = String::from_utf8_lossy(line).into_owned();
                    let words: Vec<_> = line.split(' ').collect();
                    match words[0] {
                        "new" => {
                            w.u8(svc::SVC_SERVERDATA);
                            if chunked {
                                w.s32(FTE as i32);
                                w.s32(FTE_CHUNKED_DOWNLOADS as i32);
                            }
                            w.s32(VERSION as i32);
                            w.s32(7);
                            w.string(b"mod");
                            w.u8(0);
                            w.string(b"Somewhere");
                            (0..10).for_each(|_| w.f32(1.0));
                        }
                        "soundlist" => w.bytes.extend([svc::SVC_SOUNDLIST, 0, 0, 0]),
                        "modellist" => {
                            w.bytes.extend([svc::SVC_MODELLIST, 0]);
                            w.string(b"maps/a.bsp");
                            w.bytes.extend([0, 0]);
                        }
                        "download" if chunked => {
                            w.u8(svc::SVC_DOWNLOAD);
                            w.s32(-1);
                            w.s32(if way == Way::Refused {
                                -1
                            } else {
                                map.len() as i32
                            });
                            w.string(b"maps/a.bsp");
                        }
                        "download" | "nextdl" if !chunked => {
                            let end = (at + 1000).min(map.len());
                            w.u8(svc::SVC_DOWNLOAD);
                            w.s16((end - at) as i16);
                            w.u8((end * 100 / map.len()) as u8);
                            w.bytes.extend(&map[at..end]);
                            at = end;
                        }
                        "nextdl" if words[1] != "-1" => {
                            let number: usize = words[1].parse().unwrap();
                            let mut c = Writer::default();
                            c.bytes.extend(OUT_OF_BAND);
                            c.bytes.extend(b"n\\chunk");
                            c.s32(words[3].parse().unwrap());
                            c.u8(svc::SVC_DOWNLOAD);
                            c.s32(number as i32);
                            let part = map[number * CHUNK..].iter().copied();
                            let full = part.chain(std::iter::repeat(0));
                            c.bytes.extend(full.take(CHUNK));
                            say(&c.bytes);
                        }
                        _ => {}
                    }
                    let known = ["download", "stopdownload", "nextdl", "prespawn"];
                    if known.contains(&words[0]) {
                        heard.push(line);
                    }
                }
                say(&w.bytes);
                if heard.last().is_some_and(|l| l.starts_with("prespawn")) {
                    break;
                }
            }
            heard
        };
        (address, std::thread::spawn(run))
    }

    fn join(way: Way, base: &Scratch, map: &[u8]) -> (Session, JoinHandle<Vec<String>>) {
        let (server, thread) = server(way, map.to_vec());
        let options = Options {
            server,
            base: base.0.clone(),
            save: Some(save),
            ..Default::default()
        };
        let session = Session::connect(options, &AtomicBool::new(false)).unwrap();
        (session, thread)
    }

    #[test]
    fn a_missing_map_comes_from_the_server() {
        let map = tiny_map(40_000);
        for way in [Way::Chunked, Way::Classic] {
            let base = Scratch::new(if way == Way::Chunked {
                "chunked"
            } else {
                "classic"
            });
            let (mut session, thread) = join(way, &base, &map);
            let mut seen = None;
            while !thread.is_finished() {
                session.step(Duration::from_millis(5)).unwrap();
                seen = session.download().map(|(name, _)| name.to_owned()).or(seen);
            }
            let heard = thread.join().unwrap();
            assert_eq!(heard[0], "download maps/a.bsp");
            let last = heard.last().unwrap();
            assert!(last.starts_with("prespawn 7 0 "), "{last}");
            assert_eq!(
                heard.iter().any(|l| l == "stopdownload"),
                way == Way::Chunked
            );
            assert_eq!(seen.as_deref(), Some("maps/a.bsp"));
            assert_eq!(session.download(), None);
            let saved = std::fs::read(base.0.join("mod/maps/a.bsp")).unwrap();
            assert!(saved == map);
        }
    }

    #[test]
    fn a_map_that_nobody_has_ends_the_session() {
        let base = Scratch::new("refused");
        let (mut session, _) = join(Way::Refused, &base, &tiny_map(0));
        let end = loop {
            if let Err(e) = session.step(Duration::from_millis(5)) {
                break e;
            }
        };
        let why = matches!(end, LiveError::MissingMap(ref m, _) if m == "maps/a.bsp");
        assert!(why, "{end}");
    }
}
