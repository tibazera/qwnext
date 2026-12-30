//! Messages made by hand, with what they must say. The comparison with the C++ parser is `rust/parity/proto.sh`.

use super::*;
use crate::proto::consts::*;
use crate::proto::msg::Writer;

const NO_EXTENSIONS: Extensions = Extensions {
    fte: 0,
    fte2: 0,
    mvd1: 0,
};

fn parse(p: &mut Parser, sequence: i32, write: impl FnOnce(&mut Writer)) -> Result<()> {
    let mut w = Writer::new();
    write(&mut w);
    p.parse(&mut Reader::new(&w.buf), sequence, sequence + 1, &mut ())
}

fn write_serverdata(w: &mut Writer, ext: Extensions) {
    w.u8(svc::SERVERDATA);
    for (name, bits) in [
        (PROTO_FTE, ext.fte),
        (PROTO_FTE2, ext.fte2),
        (PROTO_MVD1, ext.mvd1),
    ] {
        if bits != 0 {
            w.u32(name);
            w.u32(bits);
        }
    }
    w.u32(PROTOCOL_VERSION);
    w.i32(7);
    w.str("qw");
    w.u8(128 | 3); // spectator, slot 3
    w.str("The Dark Zone");
    (0..10).for_each(|_| w.f32(0.0));
}

fn session(ext: Extensions) -> Parser {
    let mut p = Parser::new();
    p.announced = ext;
    parse(&mut p, 1, |w| write_serverdata(w, ext)).unwrap();
    p
}

#[test]
fn serverdata_starts_a_session() {
    let p = session(SUPPORTED);
    assert_eq!((p.servercount, p.playernum, p.spectator), (7, 3, true));
    assert_eq!(p.levelname, b"The Dark Zone");
    assert_eq!(p.ext, SUPPORTED);
}

#[test]
fn serverdata_is_refused() {
    let mut p = Parser::new();
    let extra = Extensions {
        fte: FTE_CSQC,
        ..NO_EXTENSIONS
    };
    let result = parse(&mut p, 1, |w| write_serverdata(w, extra));
    assert_eq!(result, Err(Error::NotAnnounced(extra)));
    let result = parse(&mut p, 1, |w| {
        w.u8(svc::SERVERDATA);
        w.u32(15);
    });
    assert_eq!(result, Err(Error::WrongProtocol(15)));
}

#[test]
fn the_host_sees_the_state_of_that_moment() {
    #[derive(Default)]
    struct Seen(Vec<(Vec<u8>, usize)>);
    impl Host for Seen {
        fn stufftext(&mut self, p: &mut Parser, text: &[u8]) {
            self.0.push((text.to_vec(), p.serverinfo.len()));
            if let Some(info) = text.strip_prefix(b"fullserverinfo ") {
                p.set_serverinfo(info);
            }
        }
    }
    let mut w = Writer::new();
    for text in ["fullserverinfo \"\\map\\dm4\\*z_ext\\128\"", "skins"] {
        w.u8(svc::STUFFTEXT);
        w.str(text);
    }
    let (mut p, mut seen) = (Parser::new(), Seen::default());
    p.parse(&mut Reader::new(&w.buf), 1, 2, &mut seen).unwrap();
    assert_eq!(seen.0[1], (b"skins".to_vec(), 2));
    assert_eq!(p.zext(), Z_EXT_VWEP);
    assert_eq!(p.stuffs[1].0, 38..45);
}

#[test]
fn only_known_cues_are_played() {
    let lines = [
        "play items/protect2.wav\n",
        "play buttons/switch04.wav\n",
        "play ../other.wav\n",
        "play buttons/switch04.wav;quit\n",
        "play ca/sffight.wav x\n",
    ];
    let write = |w: &mut Writer| {
        for line in lines {
            w.u8(svc::STUFFTEXT);
            w.str(line);
        }
    };
    let mut p = Parser::new();
    parse(&mut p, 1, write).unwrap();
    assert_eq!(p.sound_event_count, 2);
    assert_eq!(
        p.sound_events[1].sound,
        Sound::Local("buttons/switch04.wav")
    );
    p.for_others = true;
    parse(&mut p, 2, write).unwrap();
    assert_eq!(p.sound_event_count, 2);
}

#[test]
fn our_own_userinfo_changes_the_role() {
    let mut p = session(NO_EXTENSIONS);
    let mut spectator_after = |slot, text| {
        parse(&mut p, 2, |w| {
            w.u8(svc::UPDATEUSERINFO);
            w.u8(slot);
            w.i32(1);
            w.str(text);
        })
        .unwrap();
        p.spectator
    };
    assert!(spectator_after(4, "\\name\\other"));
    assert!(spectator_after(3, ""));
    assert!(!spectator_after(3, "\\name\\me"));
    assert!(spectator_after(3, "\\*spectator\\1\\name\\me"));
}

/// Each family of float coordinates changes its own fields, and all keep their precision beyond 4096.
#[test]
fn float_coordinates() {
    const ORIGIN: [f32; 3] = [6400.25, -4300.5, 16.125];
    const ALL_ORIGINS: u16 = 1 << 9 | 1 << 10 | 1 << 11;
    for fte in [true, false] {
        let mut p = session(if fte {
            Extensions {
                fte: FTE_FLOAT_COORDS,
                ..NO_EXTENSIONS
            }
        } else {
            Extensions {
                fte: FTE_SPAWN_STATIC2,
                fte2: 0,
                mvd1: MVD_FLOAT_COORDS,
            }
        });
        parse(&mut p, 2, |w| {
            w.u8(svc::SPAWNBASELINE);
            w.i16(5);
            w.raw(&[1, 0, 0, 0]);
            for v in ORIGIN {
                if fte {
                    w.f32(v);
                    w.i16(0x2080);
                } else {
                    w.i16(129); // MVD1 keeps the short coordinates of the classic baseline
                    w.u8(32);
                }
            }
            w.u8(svc::PACKETENTITIES);
            w.u16(5 | ALL_ORIGINS);
            ORIGIN.iter().for_each(|v| w.f32(-v));
            w.u16(0);
            w.u8(svc::PLAYERINFO);
            w.u8(3);
            w.u16(0);
            ORIGIN.iter().for_each(|&v| w.f32(v));
            w.u8(7);
        })
        .unwrap();
        let base = &p.baselines[5];
        assert_eq!(base.origin, if fte { ORIGIN } else { [16.125; 3] });
        assert_eq!(base.angles, [if fte { 45.703_125 } else { 45.0 }; 3]);
        let frame = &p.frames[2];
        assert!(p.valid_sequence == 2 && frame.valid);
        assert_eq!(frame.entities.len(), 1);
        assert_eq!(frame.entities[0].modelindex, 1); // from the baseline
        assert_eq!(frame.entities[0].origin, ORIGIN.map(|v| -v));
        assert_eq!(p.player_states[3].origin, ORIGIN);
        assert_eq!(p.player_states[3].frame, 7);
    }
}

#[test]
fn deltas_build_on_the_frame_we_asked_for() {
    const MODEL: u16 = 1 << 15;
    let mut p = session(NO_EXTENSIONS);
    parse(&mut p, 2, |w| {
        w.u8(svc::PACKETENTITIES);
        for (number, model) in [(4, 40), (9, 90)] {
            w.u16(number | MODEL);
            w.raw(&[4, model]);
        }
        w.u16(0);
    })
    .unwrap();
    let delta = |w: &mut Writer| {
        w.u8(svc::DELTAPACKETENTITIES);
        w.u8(2);
        w.u16(4 | 1 << 14); // gone
        w.u16(6 | MODEL);
        w.raw(&[4, 60]);
        w.u16(0);
    };
    p.frames[3].delta_sequence = 2;
    parse(&mut p, 3, delta).unwrap();
    let models: Vec<_> = p.frames[3]
        .entities
        .iter()
        .map(|e| (e.number, e.modelindex))
        .collect();
    assert_eq!(models, [(6, 60), (9, 90)]);

    parse(&mut p, 4, delta).unwrap(); // not asked for: read away
    assert_eq!((p.valid_sequence, p.entity_flushes), (0, 1));
    assert!(!p.frames[4].valid);
}

/// A replacement-delta session with entity 40 (model 7, frame 1) and player 2 in it.
fn rd_session() -> Parser {
    let mut p = session(Extensions {
        fte: FTE_TE_BULLET,
        fte2: FTE2_REPLACEMENT_DELTAS,
        mvd1: 0,
    });
    parse(&mut p, 2, |w| {
        w.u8(svc::FTE_UPDATEENTITIES);
        w.f32(1.0);
        w.u16(0x8000); // reset-world
        w.u16(2);
        w.raw(&[0b1010, 8, 0, 16, 0, 0, 32]); // origin x and y, pitch and roll
        w.u16(40);
        w.raw(&[0x81, 0x04, 1, 7]); // frame, model
        w.u16(0);
    })
    .unwrap();
    p
}

#[test]
fn replacement_deltas_keep_what_does_not_come() {
    let mut p = rd_session();
    assert_eq!((p.rd_live(), p.valid_sequence, p.rd_resets), (2, 2, 1));
    assert_eq!(p.player_states[1].origin, [1.0, 2.0, 0.0]);
    assert_eq!(p.player_states[1].viewangles[2], 45.0);
    parse(&mut p, 3, |w| {
        w.u8(svc::FTE_UPDATEENTITIES);
        w.f32(2.0);
        w.u16(0x8002);
        w.u16(40);
        w.raw(&[0x01, 9]);
        w.u16(0);
    })
    .unwrap();
    assert_eq!(
        (p.rd_entities[40].frame, p.rd_entities[40].modelindex),
        (9, 7)
    );
    assert_eq!((p.rd_live(), p.player_states[1].sequence), (1, 0));
}

#[test]
fn a_bad_replacement_delta_leaves_the_frame_before() {
    let mut p = rd_session();
    let before = p.rd_entities.clone();
    let result = parse(&mut p, 3, |w| {
        w.u8(svc::FTE_UPDATEENTITIES);
        w.f32(2.0);
        w.u16(40);
        w.raw(&[0x01, 9]);
        w.u16(39);
    });
    assert_eq!(result, Err(Error::Invalid("order of the entity numbers")));
    assert_eq!(p.rd_entities, before);
    assert_eq!((p.valid_sequence, p.rd_time), (2, 1.0));
}

#[test]
fn numbers_past_their_tables_are_refused() {
    let messages: [&[u8]; 8] = [
        &[250],
        &[svc::UPDATEFRAGS, 32, 0, 0],
        &[svc::PLAYERINFO, 200],
        &[svc::SPAWNBASELINE, 0, 8],
        &[svc::SPAWNBASELINE, 0xff, 0xff],
        &[svc::TEMP_ENTITY, 90],
        &[svc::DOWNLOAD, 0xfe, 0xff, 0],
        &[svc::FTE_UPDATEENTITIES],
    ];
    for message in messages {
        let mut p = session(NO_EXTENSIONS);
        assert!(parse(&mut p, 2, |w| w.raw(message)).is_err(), "{message:?}");
    }
}

/// Every message cut at every byte: an error or a shorter packet, never a crash.
#[test]
fn cut_packets() {
    let mut w = Writer::new();
    write_serverdata(&mut w, SUPPORTED);
    w.u8(svc::SETINFO);
    w.u8(1);
    w.str("name");
    w.str("me");
    w.raw(&[svc::TEMP_ENTITY, 5, 1, 0]);
    w.raw(&[0; 24]);
    w.raw(&[svc::FTE_SOUNDEXTENDED, 4, 0xff]);
    w.raw(&[0; 40]);
    for end in 0..w.buf.len() {
        let mut r = Reader::new(&w.buf[..end]);
        _ = Parser::new().parse(&mut r, 1, 2, &mut ());
    }
}

#[test]
fn downloads_of_both_kinds() {
    #[derive(Default)]
    struct Got(Vec<String>);
    impl Host for Got {
        fn download(&mut self, _: &mut Parser, message: &Download<'_>) {
            self.0.push(match message {
                Download::Classic {
                    size,
                    percent,
                    data,
                } => format!("{size} {percent} {data:?}"),
                Download::Announced { total, name } => {
                    format!("{total} {}", String::from_utf8_lossy(name))
                }
                Download::Chunk { number, data } => format!("{number}: {}", data.len()),
            });
        }
    }
    let mut got = Got::default();
    let mut p = session(NO_EXTENSIONS);
    let classic = [svc::DOWNLOAD, 2, 0, 50, 8, 9, svc::DOWNLOAD, 0xff, 0xff, 0];
    p.parse(&mut Reader::new(&classic), 2, 3, &mut got).unwrap();
    assert_eq!(p.downloads, [0..6, 6..10]);

    p = session(SUPPORTED);
    let mut w = Writer::new();
    w.u8(svc::DOWNLOAD);
    w.i32(-1);
    w.i32(5000);
    w.str("maps/x.bsp");
    w.u8(svc::DOWNLOAD);
    w.i32(4);
    w.raw(&[0; CHUNK_SIZE]);
    p.parse(&mut Reader::new(&w.buf), 2, 3, &mut got).unwrap();
    assert_eq!(
        got.0,
        ["2 50 [8, 9]", "-1 0 []", "5000 maps/x.bsp", "4: 1024"]
    );
}

#[test]
fn lines_of_ktx() {
    let mut p = Parser::new();
    assert!(p.read_team_info(b"//tinfo 3 1.5 -200 8 100 50 7 \"nick\" 1 2 3 4\n"));
    let t = &p.team_info[3];
    assert_eq!(
        (t.at, t.health, t.counts),
        ([1.5, -200.0, 8.0], 100, [1, 2, 3, 4])
    );
    assert_eq!(t.nick, b"nick");
    assert!(p.read_team_info(b"//tinfo 3 1 2 3 4 5 6 \"\"")); // an older server
    assert!(!p.read_team_info(b"//tinfo 32 1 2 3 4 5 6 \"\""));
    assert!(p.read_weapon_stats(b"//wps 2 rl 30 12\n"));
    assert_eq!(p.weapon_stats[2][6].hits, 12);
    assert!(!p.read_weapon_stats(b"//wps 2 bfg 30 12\n"));
    assert!(p.read_qtv_user(b"//qul 1 7 \"some one\"\n"));
    assert_eq!(p.qtv_users[&7], b"some one");
    assert!(p.read_qtv_user(b"//qul 3 7") && p.qtv_users.is_empty());
    assert!(p.read_spectator_info(b"//spi 5 2\n") && p.following[5] == Some(2));
    assert!(p.read_spectator_info(b"//spi 5 -1\n") && p.following[5].is_none());
    assert!(p.read_damage_done(b"//ktx di 1 2 3 7 45 1 0\n"));
    assert_eq!(
        (p.damage_done[0].damage, p.damage_done[0].splash),
        (45, true)
    );
}

#[test]
fn hidden_damage_of_the_watched_player() {
    let mut p = Parser::new();
    p.watch(Some(1));
    p.set_serverinfo(b"\\teamplay\\2");
    p.players[1].userinfo = b"\\team\\red".to_vec();
    p.players[3].userinfo = b"\\team\\red".to_vec();
    let mut w = Writer::new();
    for by in [2, 5] {
        w.u32(8);
        [7, 0x8000, by, 4, 30].iter().for_each(|&v| w.u16(v));
    }
    w.u32(u32::MAX);
    w.u16(0);
    p.read_hidden(&w.buf);
    assert_eq!(p.damage_done_count, 1);
    let done = p.damage_done[0];
    assert!(done.damage == 30 && done.splash && done.team);
}
