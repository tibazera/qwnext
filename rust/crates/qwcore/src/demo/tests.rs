//! Demos made by hand. The comparison with the C++ player on real ones is `rust/parity/demo.sh`.

use super::*;
use crate::proto::consts::svc::*;
use crate::proto::consts::{PROTOCOL_VERSION, Usercmd};
use crate::proto::msg::Writer;
use qwd::QwdWriter;

fn message(write: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::new();
    write(&mut w);
    w.buf
}

pub(super) fn start(mvd: bool) -> Vec<u8> {
    message(|w| {
        w.u8(SERVERDATA);
        w.u32(PROTOCOL_VERSION);
        w.i32(7);
        w.str("qw");
        if mvd {
            w.f32(0.0); // the time in the place of the slot
        } else {
            w.u8(0);
        }
        w.str("Somewhere");
        (0..10).for_each(|_| w.f32(1.0));
        w.raw(&[MODELLIST, 0]);
        for name in ["maps/a.bsp", "progs/player.mdl", ""] {
            w.str(name);
        }
        w.u8(0);
        for (slot, info) in [
            (0, "\\name\\me"),
            (1, "\\name\\you"),
            (2, "\\name\\tv\\*spectator\\1"),
        ] {
            w.raw(&[UPDATEUSERINFO, slot]);
            w.i32(5);
            w.str(info);
        }
    })
}

fn entity(x: i16) -> Vec<u8> {
    message(|w| {
        w.u8(PACKETENTITIES);
        w.u16(9 | 1 << 15 | 1 << 9);
        w.raw(&[4, 2]);
        w.i16(x);
        w.u16(0);
    })
}

pub(super) fn print(text: &str) -> Vec<u8> {
    message(|w| {
        w.raw(&[PRINT, 2]);
        w.str(text);
    })
}

/// Ten seconds, ten packets a second: health goes up by one in each.
fn qwd() -> Vec<u8> {
    let mut file = Vec::new();
    let mut out = QwdWriter::new(&mut file);
    let mut packet = |time: f32, sequence: i32, message: &[u8]| {
        let mut w = Writer::new();
        w.i32(sequence);
        w.i32(sequence);
        w.raw(message);
        out.write(
            time,
            Record::Command {
                msec: 13,
                command: Usercmd::default(),
                view: [time, 0.0, 0.0],
            },
        );
        out.write(time, Record::Packet(&w.buf));
    };
    packet(50.0, 1, &start(false));
    for i in 1..=100u8 {
        let mut m = vec![UPDATESTAT, 0, i];
        m.extend(entity(i16::from(i) * 8));
        m.extend(print(&format!("n{i}\n")));
        packet(50.0 + f32::from(i) * 0.1, i32::from(i) + 1, &m);
    }
    drop(out);
    file
}

pub(super) fn mvd_put(file: &mut Vec<u8>, ms: u8, kind: u8, to: Option<u32>, message: &[u8]) {
    file.extend([ms, kind]);
    if let Some(to) = to {
        file.extend(to.to_le_bytes());
    }
    file.extend((message.len() as u32).to_le_bytes());
    file.extend(message);
}

pub(super) fn mvd() -> Vec<u8> {
    let mut file = Vec::new();
    mvd_put(&mut file, 0, 6, None, &start(true));
    file.extend([0, DEM_SET, 0, 0, 0, 0, 0, 0, 0, 0]);
    for i in 1..=100u8 {
        mvd_put(&mut file, 100, DEM_STATS, None, &[UPDATESTAT, 0, i]);
        mvd_put(
            &mut file,
            0,
            DEM_STATS | 1 << 3,
            None,
            &[UPDATESTAT, 0, 200 - i],
        );
        mvd_put(&mut file, 0, 6, None, &entity(i16::from(i) * 8));
    }
    file
}

/// What tells two moments apart.
fn state(d: &DemoPlayer) -> (i32, i32, [f32; 3], [f32; 3], bool) {
    let p = d.parser();
    let frame = &p.frames[p.valid_sequence as usize & 63];
    let origin = frame.entities.first().map_or([0.0; 3], |e| e.origin);
    (
        p.valid_sequence,
        p.stats[0],
        origin,
        p.player_states[0].viewangles,
        d.is_finished(),
    )
}

#[test]
fn formats_by_name() {
    assert_eq!(Format::of("a/B.QWD"), Some(Format::Qwd));
    assert_eq!(Format::of("a.mvd.gz"), Some(Format::Mvd));
    assert_eq!(Format::of("a.dem"), None);
    assert_eq!(Format::of("mvd"), None);
    let open = |name: &str, data: &[u8]| DemoPlayer::open(name, data.to_vec());
    assert!(matches!(open("a.dem", b"x"), Err(Error::UnknownFormat(_))));
    assert!(matches!(open("a.qwd", b""), Err(Error::Empty)));
    assert!(matches!(
        open("a.qwd.gz", b"\x1f\x8b\x08junk"),
        Err(Error::Gzip)
    ));
}

#[test]
fn the_clock_pauses_and_runs_faster() {
    let mut d = DemoPlayer::open("a.qwd", qwd()).unwrap();
    assert!((d.duration() - 10.0).abs() < 1e-3 && !d.is_active());
    d.advance(1.05).unwrap();
    assert!(d.is_active());
    assert_eq!((d.map_name(), d.parser().stats[0]), ("a".to_owned(), 10));
    assert_eq!(d.players(), [(0, "me".to_owned()), (1, "you".to_owned())]);
    let said: Vec<_> = d.take_prints().into_iter().map(|p| p.text).collect();
    assert_eq!((said.len(), &said[9][..]), (10, "n10"));
    d.pause(true);
    d.advance(5.0).unwrap();
    assert_eq!((d.time(), d.parser().stats[0]), (1.05, 10));
    d.pause(false);
    d.set_speed(4.0);
    d.advance(1.0).unwrap();
    assert_eq!(d.parser().stats[0], 50);
    d.set_speed(f64::NAN);
    d.set_speed(1000.0);
    assert_eq!(d.speed(), 16.0);
    d.advance(100.0).unwrap();
    assert!(d.is_finished());
    assert_eq!(d.parser().stats[0], 100);
}

#[test]
fn a_seek_ends_where_playing_does() {
    for (name, file) in [("a.qwd", qwd()), ("a.mvd", mvd())] {
        let mut played = DemoPlayer::open(name, file.clone()).unwrap();
        played.watch(Some(0));
        let mut moments = Vec::new();
        for _ in 0..40 {
            played.advance(0.25).unwrap();
            moments.push((played.time(), state(&played)));
        }
        let mut sought = DemoPlayer::open(name, file).unwrap();
        sought.watch(Some(0));
        for i in [30, 5, 39, 0, 20] {
            sought.seek(moments[i].0).unwrap();
            assert_eq!(state(&sought), moments[i].1, "{name} {i}");
            assert!(sought.take_prints().is_empty());
        }
        assert_eq!(sought.seeks(), 5);
        sought.seek(1e9).unwrap();
        sought.seek(-1.0).unwrap();
        assert_eq!(sought.time(), 0.0);
        assert!(!sought.is_finished());
    }
}

#[test]
fn an_mvd_shows_the_stats_of_the_watched_player() {
    let mut d = DemoPlayer::open("a.mvd", mvd()).unwrap();
    d.watch(Some(1));
    d.advance(2.05).unwrap();
    assert_eq!(d.parser().stats[0], 180);
    d.watch(Some(0));
    d.advance(0.0).unwrap();
    assert_eq!(d.parser().stats[0], 20);
    assert_eq!(d.parser().player_stats[1][0], 180);
    d.seek(1.05).unwrap(); // the player watched stays
    assert_eq!(d.parser().stats[0], 10);
}

#[test]
fn an_mvd_shows_the_messages_of_the_watched_player_once() {
    let mut file = mvd();
    file.truncate(start(true).len() + 6);
    mvd_put(
        &mut file,
        0,
        DEM_MULTIPLE,
        Some(0),
        b"hidden, and not to be read as messages",
    );
    mvd_put(&mut file, 0, DEM_SINGLE, None, &print("to 0\n"));
    mvd_put(&mut file, 0, DEM_SINGLE | 1 << 3, None, &print("to 1\n"));
    mvd_put(&mut file, 0, DEM_MULTIPLE, Some(2), &print("team\n"));
    mvd_put(&mut file, 0, DEM_MULTIPLE, Some(2), &print("team\n"));
    let said = |watched| {
        let mut d = DemoPlayer::open("a.mvd", file.clone()).unwrap();
        d.watch(watched);
        d.advance(0.1).unwrap();
        d.take_prints()
            .into_iter()
            .map(|p| p.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(said(Some(1)), ["to 1", "team"]);
    assert_eq!(said(Some(0)), ["to 0"]);
    assert_eq!(said(None), ["to 0", "to 1", "team"]);
}

#[test]
fn a_file_cut_short_plays_up_to_there() {
    let whole = mvd();
    let mut d = DemoPlayer::open("a.mvd", whole[..whole.len() - 5].to_vec()).unwrap();
    d.advance(100.0).unwrap();
    assert!(d.is_finished());
    assert_eq!(d.parser().player_stats[0][0], 100);
}

#[test]
fn damage_is_an_error_and_never_a_panic() {
    let mut dice = 12345u32;
    let mut roll = |most: usize| {
        dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (dice >> 8) as usize % most
    };
    for (name, file) in [("a.qwd", qwd()), ("a.mvd", mvd())] {
        let mut failed = 0;
        for _ in 0..400 {
            let mut bad = file.clone();
            for _ in 0..3 {
                let at = roll(bad.len());
                bad[at] = roll(256) as u8;
            }
            let Ok(mut d) = DemoPlayer::open(name, bad) else {
                continue;
            };
            if d.advance(1e6).is_err() {
                failed += 1;
                assert!(d.is_finished());
                d.advance(1.0).unwrap(); // told once
            }
            _ = d.seek(1.0);
            _ = d.players();
        }
        assert!(failed > 0);
    }
}

#[test]
fn commands_with_antilag_are_longer() {
    let mut long = Vec::new();
    let file = qwd();
    let mut at = 0;
    while let Some((record, next)) = qwd::read(&file, at, Layout::Usual).unwrap() {
        if matches!(record.what, Record::Command { .. }) {
            long.extend(&file[at..next - 12]);
            long.extend([1, 2, 3, 4]);
            long.extend(&file[next - 12..next]);
        } else {
            long.extend(&file[at..next]);
        }
        at = next;
    }
    assert_eq!(qwd::layout_of(&file), Layout::Usual);
    assert_eq!(qwd::layout_of(&long), Layout::Antilag);
    let [a, b] = [file, long].map(|f| {
        let mut d = DemoPlayer::open("a.qwd", f).unwrap();
        d.advance(3.0).unwrap();
        state(&d)
    });
    assert_eq!(a, b);
}

#[test]
fn the_report_tells_the_map_and_the_players() {
    let mut d = DemoPlayer::open("a.qwd", qwd()).unwrap();
    let mut out = Vec::new();
    report(&mut d, 1.0, &mut out).unwrap().unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.contains(" map a (Somewhere)\n") && text.contains("print 2 n100\n"),
        "{text}"
    );
    assert!(
        text.contains("Qwd, 10.000 s, 1 maps, ends in a, 0 marks\n     0 me\n"),
        "{text}"
    );
}

#[test]
fn gzip_is_unpacked_under_any_name() {
    let plain = qwd();
    let mut packed = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 0];
    packed.extend(b"a.qwd\0");
    packed.extend(miniz_oxide::deflate::compress_to_vec(&plain, 6));
    packed.extend([0; 4]); // the sum is not looked at
    packed.extend((plain.len() as u32).to_le_bytes());
    for name in ["a.qwd.gz", "a.qwd"] {
        let d = DemoPlayer::open(name, packed.clone()).unwrap();
        assert!((d.duration() - 10.0).abs() < 1e-3);
    }
    let cut = packed[..packed.len() / 2].to_vec();
    assert!(matches!(DemoPlayer::open("a.qwd", cut), Err(Error::Gzip)));
}
