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
