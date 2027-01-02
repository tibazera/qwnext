use qwcore::{
    client::script::StatusSearch,
    demo::{
        item_clock::ItemClock,
        moments::{Death, MomentFinder},
        mvd,
        player::DemoPlayer,
        qwd::{Kind, QwdReader, QwdWriter},
        stuff_filter::StuffFilter,
    },
    net::qtv_stream::QtvStream,
    proto::{Writer, entities::Entity, protocol::Usercmd, svc::Parser},
};
use std::{io::Cursor, sync::atomic::AtomicBool};
fn packet(payload: &[u8], sequence: i32) -> Vec<u8> {
    let mut w = Writer::default();
    w.s32(sequence);
    w.s32(0);
    w.bytes.extend_from_slice(payload);
    w.bytes
}
fn server(mvd: bool) -> Vec<u8> {
    let mut w = Writer::default();
    w.u8(11);
    w.s32(28);
    w.s32(7);
    w.string(b"qw");
    if mvd {
        w.f32(0.0);
    } else {
        w.u8(0);
    }
    w.string(b"synthetic");
    for _ in 0..10 {
        w.f32(1.0);
    }
    w.bytes
}
fn record(delta: u8, tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut w = Writer::default();
    w.u8(delta);
    w.u8(tag);
    w.s32(payload.len() as i32);
    w.bytes.extend_from_slice(payload);
    w.bytes
}
#[allow(clippy::unwrap_used)] // Synthetic in-memory fixture; construction failures should fail the test.
fn qwd() -> Vec<u8> {
    let mut w = QwdWriter::new(Vec::new());
    w.set(0.0, 1, 2).unwrap();
    let mut sv = server(false);
    sv.extend_from_slice(&[3, 0, 100, 9]);
    sv.extend_from_slice(b"//demomark\n\0");
    w.packet(0.0, &packet(&sv, 1)).unwrap();
    w.command(
        0.05,
        10,
        Usercmd {
            angles: [10.0, 20.0, 30.0],
            ..Usercmd::default()
        },
    )
    .unwrap();
    w.packet(0.2, &packet(&[3, 0, 50, 8, 1, b'h', b'i', 0], 2))
        .unwrap();
    w.finish(0.5).unwrap()
}
#[test]
fn qwd_layout_roundtrip_and_cut_records() {
    let command = Usercmd {
        angles: [-180.0, 1.5, 90.0],
        forward: -1234,
        side: 8,
        up: -1,
        buttons: 3,
        impulse: 7,
        ..Usercmd::default()
    };
    let mut w = QwdWriter::new(Vec::new());
    w.set(1.0, 4, 9).unwrap();
    w.command(1.25, 13, command).unwrap();
    let bytes = w.finish(1.5).unwrap();
    assert_eq!(&bytes[19..22], &[0; 3]);
    let mut r = QwdReader::new(Cursor::new(&bytes));
    assert_eq!(
        r.next_record().unwrap().unwrap().kind,
        Kind::Set {
            outgoing: 9,
            incoming: 4
        }
    );
    assert_eq!(
        r.next_record().unwrap().unwrap().kind,
        Kind::Command {
            msec: 13,
            command,
            view: command.angles
        }
    );
    assert!(matches!(
        r.next_record().unwrap().unwrap().kind,
        Kind::Packet(_)
    ));
    assert!(r.next_record().unwrap().is_none());
    for end in 0..bytes.len() {
        let mut r = QwdReader::new(Cursor::new(&bytes[..end]));
        for _ in 0..4 {
            if !matches!(r.next_record(), Ok(Some(_))) {
                break;
            }
        }
    }
    assert!(
        QwdWriter::new(Vec::new())
            .packet(0.0, &vec![0; 65537])
            .is_err()
    );
    let mut bytes = 0.0_f32.to_le_bytes().to_vec();
    bytes.extend([1, 255, 255, 255, 255]);
    assert!(QwdReader::new(Cursor::new(bytes)).next_record().is_err());
}
#[test]
fn filtering_fragmented_commands_quotes_comments_and_overflow() {
    let mut f = StuffFilter::default();
    assert_eq!(f.feed(b"say keep;pa"), b"say keep;");
    assert!(f.feed(b"cket host hi\n").is_empty());
    assert_eq!(
        f.feed(b"say \"a;b\";\"packet\" host hi\n//comment;packet bad\n"),
        b"say \"a;b\";//comment;packet bad\n"
    );
    assert!(
        f.feed(b"p\ra\rc\rk\re\rt host hi\n$name value\n")
            .is_empty()
    );
    let mut f = StuffFilter::default();
    assert!(f.feed(&[b'x'; 8192]).is_empty());
    assert!(!f.overflow());
    assert!(f.feed(b"x").is_empty());
    assert!(f.overflow());
}
#[test]
fn qwd_playback_pause_view_seek_and_status_search() {
    let mut d = DemoPlayer::from_qwd(qwd());
    assert!((d.length().unwrap() - 0.5).abs() < 1e-6);
    d.advance(0.0).unwrap();
    assert_eq!(d.serverdata_count(), 1);
    assert_eq!(d.marks(), 1);
    assert_eq!(d.parser.stats[0], 100);
    d.set_paused(true);
    d.advance(10.0).unwrap();
    assert_eq!(d.time(), 0.0);
    d.set_paused(false);
    d.advance(0.21).unwrap();
    assert_eq!(d.parser.stats[0], 50);
    assert_eq!(d.parser.players[0].angles, [10.0, 20.0, 30.0]);
    assert_eq!(d.take_prints()[0].text, "hi");
    d.seek(0.0).unwrap();
    assert_eq!(d.parser.stats[0], 100);
    assert_eq!(d.time(), 0.0);
    let search = StatusSearch::parse(&["demo_jump_status".into(), "h<60".into()]).unwrap();
    assert!(
        d.seek_status(&search, 1.0, &AtomicBool::new(false))
            .unwrap()
    );
    assert_eq!(d.parser.stats[0], 50);
    d.advance(1.0).unwrap();
    assert!(d.finished());
    assert!(d.advance(1.0).is_ok());
    let mut bad = DemoPlayer::from_qwd(qwd());
    assert!(bad.advance(f64::NAN).is_err());
    assert!(bad.error().is_some());
}
#[test]
fn mvd_directed_stats_deduplication_and_partial_records() {
    let mut bytes = record(0, 6, &server(true));
    bytes.extend(record(0, 5, &[3, 0, 100]));
    bytes.extend(record(0, 5 | (1 << 3), &[3, 0, 50]));
    bytes.extend(record(0, 6, b"\x08\x03same\0"));
    bytes.extend(record(0, 6, b"\x08\x03same\0"));
    bytes.extend(record(0, 4 | (1 << 3), b"\x08\x03other\0"));
    bytes.extend(record(50, 6, &[3, 0, 90]));
    let mut d = DemoPlayer::from_mvd(bytes.clone());
    d.watch(Some(0)).unwrap();
    d.advance(0.0).unwrap();
    assert_eq!(d.parser.stats[0], 100);
    assert_eq!(d.parser.player_stats[1][0], 50);
    assert_eq!(d.take_prints().len(), 1);
    assert!((d.next_time() - 0.05).abs() < 1e-6);
    d.advance(0.051).unwrap();
    assert!(d.finished());
    assert_eq!(d.parser.stats[0], 90);
    for end in 0..bytes.len() {
        let mut d = DemoPlayer::from_mvd(bytes[..end].to_vec());
        for _ in 0..3 {
            if d.finished() || d.advance(1.0).is_err() {
                break;
            }
        }
        assert!(d.finished() || d.error().is_some());
    }
    let mut invalid = DemoPlayer::from_mvd(vec![0, 0]);
    assert!(invalid.advance(1.0).is_err());
}
#[test]
fn qtv_playback_stops_at_match_end_and_drains_final_bytes() {
    let mut bytes = record(0, 6, &server(true));
    let mut status = Writer::default();
    status.u8(9);
    status.string(b"fullserverinfo \"\\status\\5 min left\"");
    bytes.extend(record(0, 6, &status.bytes));
    let mut status = Writer::default();
    status.u8(52);
    status.string(b"status");
    status.string(b"Standby");
    bytes.extend(record(100, 6, &status.bytes));
    bytes.extend(record(100, 6, &[3, 0, 200]));
    let mut d = DemoPlayer::live(QtvStream::from_bytes(bytes), 1.0).unwrap();
    d.advance(1.0).unwrap();
    assert!(d.finished());
    assert_eq!(d.parser.stats[0], 0);
    assert!(d.seek(0.0).is_err());
}
#[test]
fn hidden_damage_is_bounded_and_uses_watched_player() {
    let mut hidden = Writer::default();
    hidden.s32(8);
    hidden.bytes.extend_from_slice(&7_u16.to_le_bytes());
    hidden.s16(i16::MIN);
    hidden.s16(1);
    hidden.s16(2);
    hidden.s16(35);
    let mut bytes = vec![0, 3];
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes.extend_from_slice(&(hidden.bytes.len() as u32).to_le_bytes());
    bytes.extend(hidden.bytes);
    let mut d = DemoPlayer::from_mvd(bytes);
    d.watch(Some(0)).unwrap();
    d.parser.players[1].origin = [1.0, 2.0, 3.0];
    d.parser.userinfo[0].info = b"\\team\\red".to_vec();
    d.parser.userinfo[1].info = b"\\team\\red".to_vec();
    d.parser
        .serverinfo
        .insert(b"teamplay".to_vec(), b"1".to_vec());
    d.advance(0.0).unwrap();
    assert_eq!(d.damage_done_count, 1);
    assert_eq!(d.damage_done[0].damage, 35);
    assert!(d.damage_done[0].splash && d.damage_done[0].team);
}
#[test]
fn item_clock_pickups_backpacks_and_expiration() {
    let mut p = Parser::default();
    p.models.push(b"progs/quaddama.mdl".to_vec());
    p.baselines[9] = Entity {
        model: 1,
        origin: [1.0, 2.0, 3.0],
        ..Entity::default()
    };
    let mut c = ItemClock::default();
    assert!(c.read(b"//ktx took 9 30 1", &p, 10.0));
    assert_eq!(c.due(10.0, 60.0)[0].due, 40.0);
    assert_eq!(c.taken[0].player, 0);
    assert_eq!(c.taken[0].kind, 7);
    assert!(c.due(41.0, 60.0).is_empty());
    assert!(c.read(b"//ktx drop 50 32 1", &p, 11.0));
    assert!(c.due(11.0, 0.0)[0].pack);
    assert!(c.read(b"//ktx bp 50 2", &p, 12.0));
    assert_eq!(c.taken.back().unwrap().player, 1);
    c.clear();
    assert!(c.due(12.0, 60.0).is_empty());
    assert!(!c.read(b"//ktx took -1 30 1", &p, 10.0));
}
#[test]
fn moments_match_reference_powerups_streaks_and_items() {
    let mut f = MomentFinder::default();
    f.powerups(10.0, "ana", 4194304);
    for t in [12.0, 13.0] {
        f.death(
            t,
            Death {
                killer: "ana".into(),
                victim: "caio".into(),
                weapon: "rl".into(),
                ..Death::default()
            },
        );
    }
    f.powerups(40.0, "ana", 0);
    f.death(
        41.0,
        Death {
            killer: "ana".into(),
            ..Death::default()
        },
    );
    for t in [50.0, 54.0, 58.0, 70.0] {
        f.death(
            t,
            Death {
                killer: "bia".into(),
                ..Death::default()
            },
        );
    }
    f.mark(60.0);
    f.powerups(80.0, "bia", 4194304 | 1048576);
    f.items(1.0, "ana", 100, 100, 1 | 8192);
    f.items(2.0, "ana", 100, 200, 1 | 32768 | 32);
    f.items(3.0, "ana", 100, 150, 1 | 32768 | 32);
    f.items(4.0, "ana", 200, 200, 1 | 32768 | 32 | 65536);
    f.place("ana", [1.0; 3]);
    f.place("bia", [1.0; 3]);
    f.place("ana", [1.0; 3]);
    let found = f.finish();
    assert_eq!(
        found
            .moments
            .iter()
            .map(|m| (m.time, m.kind, m.frags))
            .collect::<Vec<_>>(),
        vec![
            (10.0, 'q', 2),
            (50.0, 's', 3),
            (60.0, 'm', 0),
            (80.0, 'q', 0),
            (80.0, 'p', 0)
        ]
    );
    assert_eq!(
        found.taken.iter().map(|t| t.item).collect::<Vec<_>>(),
        vec![4, 11, 11, 12]
    );
    assert_eq!(found.places[2].0, 0);
}
#[test]
fn gzip_optional_headers_and_malformed_inputs() {
    let plain = record(10, 6, &[1]);
    let deflate = miniz_oxide::deflate::compress_to_vec(&plain, 6);
    let mut gzip = vec![31, 139, 8, 30, 0, 0, 0, 0, 0, 0];
    gzip.extend_from_slice(&[2, 0, 1, 2]);
    gzip.extend_from_slice(b"name\0comment\0");
    gzip.extend_from_slice(&[0; 2]);
    gzip.extend(deflate);
    gzip.extend_from_slice(&[0; 4]);
    gzip.extend_from_slice(&(plain.len() as u32).to_le_bytes());
    assert_eq!(mvd::gunzip(gzip.clone()), plain);
    let mut d = DemoPlayer::from_mvd(gzip);
    assert!((d.length().unwrap() - 0.01).abs() < 1e-6);
    d.advance(1.0).unwrap();
    assert!(d.finished());
    let bad = vec![31, 139, 8, 4, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0];
    assert_eq!(mvd::gunzip(bad.clone()), bad);
    assert_eq!(mvd::gunzip(b"not gzip".to_vec()), b"not gzip");
}

#[test]
fn recording_strips_downloads_and_stuffed_packet_commands() {
    use qwcore::demo::recording::record_packet;
    let mut parser = Parser::default();
    let mut filter = StuffFilter::default();
    let mut body = Writer::default();
    body.u8(9);
    body.string(b"say keep;pa");
    body.u8(41);
    body.s16(3);
    body.u8(50);
    body.bytes.extend_from_slice(b"abc");
    body.u8(3);
    body.u8(0);
    body.u8(99);
    let kept = record_packet(&packet(&body.bytes, 1), &mut parser, &mut filter, |_, _| {}).unwrap();
    let mut expected = Writer::default();
    expected.u8(9);
    expected.string(b"say keep;");
    expected.bytes.extend_from_slice(&[3, 0, 99]);
    assert_eq!(kept, packet(&expected.bytes, 1));
    assert_eq!(parser.stats[0], 99);
    let mut body = Writer::default();
    body.u8(9);
    body.string(b"cket host injection\n");
    let kept = record_packet(&packet(&body.bytes, 2), &mut parser, &mut filter, |_, _| {}).unwrap();
    assert_eq!(kept, packet(&[], 2));
    let mut body = Writer::default();
    body.u8(9);
    body.string(b"fullserverinfo \"\\*z_ext\\128\"");
    record_packet(&packet(&body.bytes, 3), &mut parser, &mut filter, |p, e| {
        if let qwcore::proto::svc::Event::Stufftext { text, .. } = e
            && let Some(info) = text.strip_prefix(b"fullserverinfo ")
        {
            p.set_serverinfo(info);
        }
    })
    .unwrap();
    assert_eq!(parser.zext(), 128);
}

#[test]
fn status_search_does_not_skip_submillisecond_qwd_records() {
    let mut w = QwdWriter::new(Vec::new());
    w.packet(0.0, &packet(&[3, 0, 100], 1)).unwrap();
    w.packet(0.0002, &packet(&[3, 0, 50], 2)).unwrap();
    w.packet(0.0004, &packet(&[3, 0, 100], 3)).unwrap();
    let mut d = DemoPlayer::from_qwd(w.finish(0.001).unwrap());
    let search = StatusSearch::parse(&["demo_jump_status".into(), "h<60".into()]).unwrap();
    assert!(
        d.seek_status(&search, 0.01, &AtomicBool::new(false))
            .unwrap()
    );
    assert_eq!(d.parser.stats[0], 50);
    assert!(d.time() < 0.0003);
}
#[test]
fn writer_propagates_io_failure_and_invalid_watch_is_rejected() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }
    let mut writer = QwdWriter::new(Broken);
    assert!(writer.set(0.0, 1, 1).is_err());
    let mut d = DemoPlayer::from_mvd(Vec::new());
    d.parser.watched = Some(32);
    assert!(d.advance(0.0).is_err());
}
#[test]
fn live_qtv_waits_for_whole_records_then_finishes_on_eof() {
    use qwcore::net::qtv::QtvAddress;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (phase_tx, phase_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let (end_tx, end_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\n\n") {
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        let bytes = record(100, 6, &[3, 0, 99]);
        stream.write_all(b"QTVSV 1\nBEGIN: synthetic\n\n").unwrap();
        stream.write_all(&bytes[..4]).unwrap();
        phase_tx.send(()).unwrap();
        resume_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        stream.write_all(&bytes[4..]).unwrap();
        end_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    });
    let stream = QtvStream::connect(
        QtvAddress::parse(&address.to_string()).unwrap(),
        "test".into(),
        String::new(),
    )
    .unwrap();
    let mut d = DemoPlayer::live(stream, 0.05).unwrap();
    phase_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    d.advance(1.0).unwrap();
    assert_eq!(d.time(), 0.0);
    assert_eq!(d.parser.stats[0], 0);
    assert!(!d.finished());
    resume_tx.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while d.parser.stats[0] != 99 {
        assert!(Instant::now() < deadline);
        d.advance(0.01).unwrap();
        thread::sleep(Duration::from_millis(2));
    }
    assert!(!d.finished());
    end_tx.send(()).unwrap();
    while !d.finished() {
        assert!(Instant::now() < deadline);
        d.advance(0.01).unwrap();
        thread::sleep(Duration::from_millis(2));
    }
    worker.join().unwrap();
}

#[test]
fn status_search_finds_state_on_the_last_demo_timestamp() {
    let mut writer = QwdWriter::new(Vec::new());
    writer.packet(0.0, &packet(&[3, 0, 100], 1)).unwrap();
    writer.packet(0.1, &packet(&[3, 0, 0], 2)).unwrap();
    let mut d = DemoPlayer::from_qwd(writer.finish(0.1).unwrap());
    let search = StatusSearch::parse(&["demo_jump_status".into(), "h<1".into()]).unwrap();
    assert!(
        d.seek_status(&search, 1.0, &AtomicBool::new(false))
            .unwrap()
    );
    assert!(d.finished());
    let mut empty = DemoPlayer::from_mvd(Vec::new());
    assert!(
        !empty
            .seek_status(&search, 1.0, &AtomicBool::new(false))
            .unwrap()
    );
}

#[test]
fn unez_commands_keep_alignment_and_prefer_classic_when_ambiguous() {
    assert_eq!(Usercmd::default().msec, -1);
    let mut w = QwdWriter::new(Vec::new());
    // At time zero the start of the second classic command also resembles a header at offset 40.
    for time in [0., 0.5] {
        w.command(
            time,
            7,
            Usercmd {
                angles: [12., -77., 90.],
                msec: 3,
                ..Usercmd::default()
            },
        )
        .unwrap();
    }
    let classic = w.finish(12.).unwrap();
    let mut wide = classic.clone();
    for offset in [41 + 5 + 24, 5 + 24] {
        wide.splice(offset..offset, [1, 2, 3, 4]);
    }
    let mut a = QwdReader::new(classic.as_slice());
    let mut b = QwdReader::new(wide.as_slice());
    for _ in 0..4 {
        assert_eq!(a.next_record().unwrap(), b.next_record().unwrap());
    }
    let mut short = QwdReader::new(&classic[..41]);
    assert!(matches!(
        short.next_record().unwrap().unwrap().kind,
        Kind::Command { msec: 7, .. }
    ));
}
#[test]
fn demo_accepts_recorded_extensions_and_strips_qtv_colors() {
    use qwcore::proto::protocol::{FTE, FTE_CSQC, MVD_EZCSQC, MVD1};
    let mut sv = server(true);
    sv.splice(
        1..1,
        [FTE, FTE_CSQC, MVD1, MVD_EZCSQC]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    sv.extend_from_slice(b"\x09//qul 1 3 \"&cfffana&r\"\n\0");
    let mut d = DemoPlayer::from_mvd(record(0, 6, &sv));
    d.advance(0.).unwrap();
    assert_eq!(d.qtv_users[&3], b"ana");
    assert_eq!(d.parser.extensions().fte, FTE_CSQC);
    assert_eq!(d.parser.extensions().mvd1, MVD_EZCSQC);
}
#[test]
fn player_tally_uses_finished_lives_for_averages() {
    use qwcore::demo::moments::{Moment, Moments, Taken, tally_of};
    let mut d = Moments::default();
    for (time, who, item) in [(5., "a", 11), (6., "b", 11), (70., "a", 11), (80., "a", 12)] {
        d.taken.push(Taken {
            time,
            who: who.into(),
            item,
        });
    }
    for (time, killer, victim) in [
        (10., "a", "b"),
        (20., "b", "a"),
        (30., "a", "b"),
        (60., "", "a"),
        (90., "a", "b"),
    ] {
        d.deaths.push((
            time,
            Death {
                killer: killer.into(),
                victim: victim.into(),
                suicide: killer.is_empty(),
                ..Death::default()
            },
        ));
    }
    for (time, kind, who) in [(15., 'q', "a"), (16., 'q', "b"), (80., 'p', "a")] {
        d.moments.push(Moment {
            time,
            kind,
            who: who.into(),
            frags: 0,
        });
    }
    let t = tally_of(&d, "a", 75.);
    assert_eq!((t.quads, t.pents, t.took[11], t.took[12]), (1, 0, 2, 0));
    assert_eq!((t.deaths, t.frags, t.life_frags), (2, 2, 0));
    assert_eq!((t.life, t.usual_life, t.usual_frags), (15., 30., 1.));
    assert_eq!(tally_of(&d, "a", 95.).life_frags, 1);
    assert_eq!(tally_of(&d, "nobody", 95.).deaths, 0);
}
