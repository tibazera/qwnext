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
fn a_move_carries_only_what_changed() {
    let from = Usercmd::default();
    let to = Usercmd {
        angles: [90.0, -90.0, 0.0],
        forward: 400,
        impulse: 7,
        ..from
    };
    let mut w = Writer::new();
    write_delta(&mut w, &from, &to, 13);
    assert_eq!(w.buf, [1 | 4 | 64 | 128, 0, 0x40, 0, 0xc0, 0x90, 1, 7, 13]);
    w.buf.clear();
    write_delta(&mut w, &to, &to, 13);
    assert_eq!(w.buf, [0, 13]);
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
    let packet = connect_packet(&options, 7, b"123", announced, "");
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

mod recording {
    use super::*;
    use crate::demo::DemoPlayer;
    use crate::fs::tests::Scratch;
    use crate::proto::consts::svc::*;

    struct Game {
        parser: Parser,
        recorder: Recorder,
        frames: u64,
    }

    /// Tells the recorder of the new map, as the link does.
    struct Tell<'a>(&'a mut Recorder);

    impl Host for Tell<'_> {
        fn serverdata(&mut self, _: &mut Parser) {
            self.0.new_map();
        }
        fn stufftext(&mut self, parser: &mut Parser, text: &[u8]) {
            if let Some(info) = text.strip_prefix(b"fullserverinfo ") {
                parser.set_serverinfo(info.trim_ascii_end());
            }
        }
    }

    impl Game {
        fn new() -> Game {
            Game {
                parser: Parser::new(),
                recorder: Recorder::default(),
                frames: 0,
            }
        }

        fn packet(&mut self, sequence: i32, loading: bool, write: impl FnOnce(&mut Writer)) {
            let mut w = Writer::new();
            w.i32(sequence);
            w.i32(sequence);
            write(&mut w);
            self.parser.now = f64::from(sequence);
            let mut r = Reader::new(&w.buf[8..]);
            self.parser
                .parse(
                    &mut r,
                    sequence,
                    sequence + 1,
                    &mut Tell(&mut self.recorder),
                )
                .unwrap();
            let frames = self.parser.counts[usize::from(PACKETENTITIES)];
            let whole = !loading && frames != self.frames;
            self.frames = frames;
            let now = Moment {
                time: sequence as f32,
                outgoing: sequence + 1,
                acknowledged: sequence,
            };
            self.recorder
                .packet(&w.buf, 8, &self.parser, &now, loading, whole)
                .unwrap();
        }

        fn signon(&mut self) {
            self.packet(1, true, |w| {
                w.u8(SERVERDATA);
                w.u32(PROTOCOL_VERSION);
                w.i32(7);
                w.str("qw");
                w.u8(0);
                w.str("Somewhere");
                (0..10).for_each(|_| w.f32(1.0));
            });
            self.packet(2, true, |w| {
                w.raw(&[MODELLIST, 0]);
                for name in ["maps/a.bsp", "progs/player.mdl", ""] {
                    w.str(name);
                }
                w.u8(0);
                w.u8(STUFFTEXT);
                w.str("fullserverinfo \"\\map\\a\"\npacket 1.2.3.4:5 \"rcon\"\nskins\n");
            });
        }

        fn frame(&mut self, sequence: i32, x: i16) {
            self.packet(sequence, false, |w| {
                w.u8(PLAYERINFO);
                w.u8(0);
                w.u16(0);
                for v in [x, 0, 0] {
                    w.i16(v);
                }
                w.u8(3);
                w.u8(PACKETENTITIES);
                w.u16(9 | 1 << 15);
                w.raw(&[4, 2]);
                w.u16(0);
            });
        }
    }

    fn play(path: &Path) -> DemoPlayer {
        let mut demo = DemoPlayer::open_file(path).unwrap();
        demo.seek(demo.duration()).unwrap();
        demo
    }

    #[test]
    fn from_the_middle_of_a_map() {
        let dir = Scratch::new("record");
        let path = dir.0.join("a.qwd");
        let mut game = Game::new();
        game.signon();
        game.packet(300, false, |w| {
            w.raw(&[UPDATEUSERINFO, 0]);
            w.i32(5);
            w.str("\\name\\me");
            w.raw(&[UPDATEFRAGS, 0]);
            w.i16(17);
            w.raw(&[UPDATESTAT, 0, 88]);
            w.raw(&[LIGHTSTYLE, 3]);
            w.str("abc");
            w.u8(SERVERINFO);
            w.str("status");
            w.str("5 min left");
        });
        game.recorder.begin(&path, 300.0, false).unwrap();
        assert!(game.recorder.begin(&path, 300.0, false).is_err());
        game.packet(301, false, |w| {
            w.raw(&[UPDATESTAT, 1, 9]); // no entities: not yet
        });
        game.recorder.command(301.0, 13, &Usercmd::default()); // nor this
        game.frame(302, 80);
        let command = Usercmd {
            angles: [10.0, 20.0, 0.0],
            ..Default::default()
        };
        game.recorder.command(302.5, 13, &command);
        game.frame(303, 160);
        game.recorder.end().unwrap();
        game.frame(304, 240); // no longer

        let demo = play(&path);
        let (live, p) = (&game.parser, demo.parser());
        assert!(demo.is_finished());
        assert_eq!(demo.map_name(), "a");
        assert_eq!(demo.players(), [(0, "me".to_owned())]);
        assert_eq!(p.serverinfo, live.serverinfo);
        assert_eq!(p.stats, live.stats);
        assert_eq!(p.lightstyles, live.lightstyles);
        assert_eq!(p.movevars, live.movevars);
        assert_eq!(p.players[0].frags, 17);
        assert_eq!(p.valid_sequence, 303);
        assert_eq!(p.player_states[0].origin, [20.0, 0.0, 0.0]);
        assert_eq!(p.player_states[0].viewangles, [10.0, 20.0, 0.0]);
        assert_eq!(
            p.frames[slot(303)].entities,
            live.frames[slot(303)].entities
        );
        let file = std::fs::read(&path).unwrap();
        let has = |what: &[u8]| file.windows(what.len()).any(|w| w == what);
        assert!(has(b"fullserverinfo") && has(b"skins") && !has(b"rcon"));
    }

    #[test]
    fn from_the_start_and_on_to_the_next_map() {
        let dir = Scratch::new("record2");
        let path = dir.0.join("a.qwd");
        let mut game = Game::new();
        game.recorder.begin(&path, 0.0, false).unwrap(); // between two maps
        game.signon();
        game.frame(3, 8);
        game.signon();
        game.frame(4, 16);
        assert!(game.recorder.is_on());
        drop(game); // the end of the session ends the file
        let demo = play(&path);
        assert_eq!((demo.maps(), demo.parser().valid_sequence), (2, 4));
    }

    #[test]
    fn downloads_stay_out() {
        let dir = Scratch::new("record3");
        let path = dir.0.join("a.qwd");
        let mut game = Game::new();
        game.recorder.begin(&path, 0.0, false).unwrap();
        game.signon();
        game.packet(3, true, |w| {
            w.raw(&[UPDATESTAT, 0, 50, DOWNLOAD, 4, 0, 10]);
            w.raw(b"FILE");
            w.raw(&[UPDATESTAT, 1, 60]);
        });
        game.recorder.end().unwrap();
        let file = std::fs::read(&path).unwrap();
        assert!(!file.windows(4).any(|w| w == b"FILE"));
        assert_eq!(play(&path).parser().stats[..2], [50, 60]);
    }
}

mod downloading {
    use super::*;
    use crate::fs::download::tests::tiny_map;
    use crate::fs::tests::Scratch;
    use crate::proto::consts::svc::*;
    use std::net::UdpSocket;
    use std::thread::JoinHandle;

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
            let (mut heard, mut sequence, mut reliable) = (Vec::new(), 0, 0u32);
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
                        let mut w = Writer::new();
                        w.raw(&OUT_OF_BAND);
                        w.raw(b"c123\0");
                        w.u32(PROTO_FTE);
                        w.u32(FTE_CHUNKED_DOWNLOADS);
                        say(&w.buf);
                    } else {
                        say(b"\xff\xff\xff\xffj");
                    }
                    continue;
                }
                let theirs = u32::from_le_bytes(packet[..4].try_into().unwrap());
                let mut w = Writer::new();
                let chunked = way != Way::Classic;
                reliable ^= theirs >> 31;
                sequence += 1;
                w.u32(sequence);
                w.u32(theirs & 0x7fff_ffff | reliable << 31);
                // whatever is text in there; the moves do not look like these
                for line in packet[10..].split(|&c| c < 32) {
                    let line = String::from_utf8_lossy(line).into_owned();
                    let words: Vec<_> = line.split(' ').collect();
                    match words[0] {
                        "new" => {
                            w.u8(SERVERDATA);
                            if chunked {
                                w.u32(PROTO_FTE);
                                w.u32(FTE_CHUNKED_DOWNLOADS);
                            }
                            w.u32(PROTOCOL_VERSION);
                            w.i32(7);
                            w.str("mod");
                            w.u8(0);
                            w.str("Somewhere");
                            (0..10).for_each(|_| w.f32(1.0));
                        }
                        "soundlist" => w.raw(&[SOUNDLIST, 0, 0, 0]),
                        "modellist" => {
                            w.raw(&[MODELLIST, 0]);
                            w.str("maps/a.bsp");
                            w.raw(&[0, 0]);
                        }
                        "download" if chunked => {
                            w.u8(DOWNLOAD);
                            w.i32(-1);
                            w.i32(if way == Way::Refused {
                                -1
                            } else {
                                map.len() as i32
                            });
                            w.str("maps/a.bsp");
                        }
                        "download" | "nextdl" if !chunked => {
                            let end = (at + 1000).min(map.len());
                            w.u8(DOWNLOAD);
                            w.i16((end - at) as i16);
                            w.u8((end * 100 / map.len()) as u8);
                            w.raw(&map[at..end]);
                            at = end;
                        }
                        "nextdl" if words[1] != "-1" => {
                            let number: usize = words[1].parse().unwrap();
                            let mut c = Writer::new();
                            c.raw(&OUT_OF_BAND);
                            c.raw(b"n\\chunk");
                            c.i32(words[3].parse().unwrap());
                            c.u8(DOWNLOAD);
                            c.i32(number as i32);
                            let part = map[number * svc::CHUNK_SIZE..].iter().copied();
                            let full = part.chain(std::iter::repeat(0));
                            c.buf.extend(full.take(svc::CHUNK_SIZE));
                            say(&c.buf);
                        }
                        _ => {}
                    }
                    let known = ["download", "stopdownload", "nextdl", "prespawn"];
                    if known.contains(&words[0]) {
                        heard.push(line);
                    }
                }
                say(&w.buf);
                if heard.last().is_some_and(|l| l.starts_with("prespawn")) {
                    break;
                }
            }
            heard
        };
        (address, std::thread::spawn(run))
    }

    fn join(
        way: Way,
        base: &Scratch,
        map: &[u8],
        mirrors: Vec<String>,
    ) -> (Session, JoinHandle<Vec<String>>) {
        let (server, thread) = server(way, map.to_vec());
        let options = Options {
            server,
            base: base.0.clone(),
            mirrors,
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
            let (mut session, thread) = join(way, &base, &map, Vec::new());
            let mut seen = None;
            while !thread.is_finished() {
                session.step(Duration::from_millis(5)).unwrap();
                seen = session.download().or(seen);
            }
            let heard = thread.join().unwrap();
            assert_eq!(heard[0], "download maps/a.bsp");
            let last = heard.last().unwrap();
            assert!(last.starts_with("prespawn 7 0 "), "{last}");
            assert_eq!(
                heard.iter().any(|l| l == "stopdownload"),
                way == Way::Chunked
            );
            assert_eq!(seen.unwrap().name, "maps/a.bsp");
            assert_eq!(session.download(), None);
            let saved = std::fs::read(base.0.join("mod/maps/a.bsp")).unwrap();
            assert!(saved == map);
        }
    }

    #[test]
    fn a_map_that_nobody_has_ends_the_session() {
        let base = Scratch::new("refused");
        let (mut session, _) = join(Way::Refused, &base, &tiny_map(0), Vec::new());
        let end = loop {
            if let Err(e) = session.step(Duration::from_millis(5)) {
                break e;
            }
        };
        let why =
            matches!(end, Error::MissingMap(ref m, download::Error::NotFound) if m == "maps/a.bsp");
        assert!(why, "{end}");
    }

    #[test]
    fn the_web_has_what_the_server_does_not_give() {
        use std::io::{Read, Write};
        let base = Scratch::new("web");
        let map = tiny_map(5000);
        let site = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", site.local_addr().unwrap());
        let body = map.clone();
        std::thread::spawn(move || {
            let (mut to, _) = site.accept().unwrap();
            _ = to.read(&mut [0; 2048]).unwrap();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            to.write_all(head.as_bytes()).unwrap();
            to.write_all(&body).unwrap();
        });
        let (mut session, thread) = join(Way::Refused, &base, &map, vec![address]);
        while !thread.is_finished() {
            session.step(Duration::from_millis(5)).unwrap();
        }
        assert!(
            thread
                .join()
                .unwrap()
                .last()
                .unwrap()
                .starts_with("prespawn")
        );
        assert!(std::fs::read(base.0.join("qw/maps/a.bsp")).unwrap() == map);
    }
}
