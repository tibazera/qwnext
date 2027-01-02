use qwcore::proto::{
    Reader, Writer,
    entities::{Entity, Player},
    protocol::Extensions,
    svc::{Download, Event, Parser, ProtocolError, ServerData},
};

fn run(p: &mut Parser, bytes: &[u8]) -> Result<Vec<Event>, ProtocolError> {
    let mut events = Vec::new();
    p.parse(&mut Reader::new(bytes), |e| events.push(e))?;
    Ok(events)
}
fn extensions(p: &mut Parser, fte: u32) {
    p.server = Some(ServerData {
        extensions: Extensions {
            fte,
            ..Extensions::default()
        },
        servercount: 0,
        gamedir: Vec::new(),
        player: 0,
        spectator: false,
        level: Vec::new(),
        movevars: [0.0; 10],
    });
}
#[test]
fn precache_lists_preserve_index_cursor_and_player_model() {
    let mut p = Parser::default();
    let events = run(&mut p, b"\x2d\x00progs/player.mdl\0next.mdl\0\0\x02").unwrap();
    assert_eq!(p.player_model, 1);
    assert!(!p.all_models);
    run(&mut p, b"\x2d\x02\0\0").unwrap();
    assert!(p.all_models);
    run(&mut p, b"\x2e\x00\0\x01").unwrap();
    assert!(p.all_models);
    assert_eq!(p.models[2], b"next.mdl");
    assert_eq!(
        events,
        [Event::ListDone {
            models: true,
            next: 2
        }]
    );
    assert!(run(&mut p, b"\x2d\xfftoo-many\0\0\0").is_err());
    extensions(&mut p, 0x1000);
    run(&mut p, b"\x3c\xff\x00wide.mdl\0\0\x01").unwrap();
    assert_eq!(p.models[256], b"wide.mdl");
}
#[test]
fn classic_and_chunked_download_bounds() {
    let mut p = Parser::default();
    let bytes = [41, 3, 0, 50, 1, 2, 3];
    assert_eq!(
        run(&mut p, &bytes).unwrap(),
        [Event::Download(Download::Classic {
            size: 3,
            percent: 50,
            data: vec![1, 2, 3]
        })]
    );
    for end in 1..bytes.len() {
        assert!(run(&mut p, &bytes[..end]).is_err());
    }
    for invalid in [[41, 254, 255, 0], [41, 0, 0, 101]] {
        assert!(run(&mut p, &invalid).is_err());
    }
    extensions(&mut p, 0x20000000);
    let mut w = Writer::default();
    w.u8(41);
    w.s32(-1);
    w.s32(2048);
    w.string(b"maps/example.bsp");
    assert!(matches!(
        run(&mut p, &w.bytes).unwrap()[0],
        Event::Download(Download::Announcement { total: 2048, .. })
    ));
    w.bytes.clear();
    w.u8(41);
    w.s32(0);
    w.bytes.extend([42; 1024]);
    assert!(run(&mut p, &w.bytes).is_ok());
    w.bytes.pop();
    assert!(run(&mut p, &w.bytes).is_err());
}
#[test]
fn full_delta_and_expired_frames() {
    let mut p = Parser {
        incoming_sequence: 1,
        outgoing_sequence: 1,
        ..Parser::default()
    };
    p.baselines[1] = Entity {
        model: 7,
        ..Entity::default()
    };
    run(&mut p, &[47, 1, 2, 8, 0, 0, 0]).unwrap();
    assert_eq!(p.frames[1].entities[0].origin[0], 1.0);
    assert_eq!(p.frames[1].entities[0].model, 7);
    p.incoming_sequence = 2;
    p.outgoing_sequence = 2;
    p.frames[2].delta_sequence = 1;
    run(&mut p, &[48, 1, 1, 4, 16, 0, 0, 0]).unwrap();
    assert_eq!(p.frames[2].entities[0].origin, [1.0, 2.0, 0.0]);
    p.incoming_sequence = 3;
    p.frames[3].delta_sequence = -1;
    run(&mut p, &[48, 1, 1, 2, 8, 0, 0, 0]).unwrap();
    assert!(!p.frames[3].valid);
    assert_eq!(p.valid_sequence, 0);
}
#[test]
fn playerinfo_live_and_mvd_deltas() {
    let mut p = Parser {
        incoming_sequence: 1,
        player_model: 7,
        ..Parser::default()
    };
    let bytes = [42, 1, 0, 0, 8, 0, 248, 255, 0, 0, 3];
    run(&mut p, &bytes).unwrap();
    assert_eq!(p.players[1].origin, [1.0, -1.0, 0.0]);
    assert_eq!(p.players[1].model, 7);
    for end in 1..bytes.len() {
        assert!(run(&mut p, &bytes[..end]).is_err());
    }
    p.mvd = true;
    p.incoming_sequence = 2;
    run(&mut p, &[42, 1, 1, 0, 4, 16, 0]).unwrap();
    assert_eq!(p.players[1].origin, [2.0, -1.0, 0.0]);
    assert_eq!(p.players[1].frame, 4);
    p.incoming_sequence = 100;
    run(&mut p, &[42, 1, 0, 0, 5]).unwrap();
    assert_eq!(p.players[1].origin, [0.0; 3]);
    assert_eq!(p.players[1].model, 7);
    assert_eq!(Player::default().alpha, 255);
}

#[test]
fn sound_and_temporary_packets_validate_all_prefixes() {
    let bytes = [6, 9, 0, 2, 8, 0, 16, 0, 24, 0];
    let mut p = Parser::default();
    let events = run(&mut p, &bytes).unwrap();
    assert!(
        matches!(&events[0], Event::Sound(s) if s.entity == 1 && s.channel == 1 && s.sound == 2 && s.position == [1.0, 2.0, 3.0])
    );
    for end in 1..bytes.len() {
        assert!(run(&mut p, &bytes[..end]).is_err());
    }
    let bytes = [23, 2, 5, 8, 0, 16, 0, 24, 0];
    assert!(matches!(
        run(&mut p, &bytes).unwrap()[0],
        Event::Temporary(_)
    ));
    for end in 1..bytes.len() {
        assert!(run(&mut p, &bytes[..end]).is_err());
    }
    assert!(run(&mut p, &[23, 255]).is_err());
}

#[test]
fn userinfo_role_and_mvd_stats_are_kept_separate() {
    let mut p = Parser::default();
    extensions(&mut p, 0);
    run(
        &mut p,
        b"\x28\x00\x01\x00\x00\x00\\name\\test\\*spectator\\1\0",
    )
    .unwrap();
    assert!(p.server.as_ref().unwrap().spectator);
    run(&mut p, b"\x33\x00*spectator\x001\x00").unwrap();
    assert!(p.server.as_ref().unwrap().spectator);
    run(&mut p, b"\x33\x00*spectator\x00\x00").unwrap();
    assert!(!p.server.as_ref().unwrap().spectator);
    p.mvd = true;
    p.stats_of = Some(1);
    p.watch(Some(0)).unwrap();
    run(&mut p, &[3, 0, 99]).unwrap();
    assert_eq!(p.stats[0], 0);
    assert_eq!(p.player_stats[1][0], 99);
    p.watch(Some(1)).unwrap();
    assert_eq!(p.stats[0], 99);
    assert!(p.watch(Some(32)).is_err());
    p.stats_of = Some(32);
    assert!(run(&mut p, &[3, 0, 99]).is_err());
}

#[test]
fn sized_csqc_handler_cannot_read_into_next_message() {
    use qwcore::proto::svc::GameStream;
    struct Overreader;
    impl GameStream for Overreader {
        fn update_entity(&mut self, _: u16, r: &mut Reader<'_>) -> Result<bool, ProtocolError> {
            r.s32()?;
            Ok(true)
        }
        fn remove_entity(&mut self, _: u16) {}
        fn event(&mut self, r: &mut Reader<'_>) -> Result<bool, ProtocolError> {
            r.s32()?;
            Ok(true)
        }
    }
    let mut p = Parser {
        game: Some(Box::new(Overreader)),
        ..Parser::default()
    };
    extensions(&mut p, 0x40000000);
    assert!(run(&mut p, &[90, 1, 0, 42, 1, 1, 1, 1]).is_err());
    assert!(run(&mut p, &[92, 1, 0, 1, 0, 42, 0, 0]).is_err());
    p.game = None;
    run(&mut p, &[90, 1, 0, 42, 24, 1]).unwrap();
    assert!(p.paused);
    assert!(run(&mut p, &[92, 0, 128]).is_err());
}

#[test]
fn full_serverinfo_replaces_keys_and_zext_matches_atoi_prefix() {
    let mut p = Parser::default();
    p.set_serverinfo(b"\"\\hostname\\first\\hostname\\last\\*z_ext\\  +639junk\"");
    assert_eq!(p.serverinfo[b"hostname".as_slice()], b"last");
    assert_eq!(p.zext(), 127);
    p.set_serverinfo(b"\\*z_ext\\-1");
    assert_eq!(p.zext(), 511);
    assert!(!p.serverinfo.contains_key(b"hostname".as_slice()));
}

#[test]
fn quake_names_keep_original_bytes_and_limit_team_nicks_before_stripping() {
    use qwcore::proto::plain_name;
    assert_eq!(plain_name(b"&cf00ti&cfffba&r"), b"tiba");
    assert_eq!(plain_name(b"{ra} b&w &cx"), b"{ra} b&w &cx");
    assert_eq!(plain_name(b"&cf00"), b"unnamed");
    assert!(plain_name(b"").is_empty());
    assert_eq!(plain_name(b"\xa6\xe3\xe6\xb0\xb0\xf4ib"), b"\xf4ib");
    let mut p = Parser::default();
    assert!(p.read_team_info(
        br#"//tinfo 2 1 2 3 100 50 9 "&cf00abcdefghijklmnopqrstuvwxyz123" 1 2 3 4"#
    ));
    let team = p.team_info[2].as_ref().unwrap();
    assert_eq!(team.nick, b"abcdefghijklmnopqrstuvwxyz1");
    assert_eq!(team.counts, [1, 2, 3, 4]);
    assert!(!p.read_team_info(br#"//tinfo 32 1 2 3 100 50 9 "bad""#));
    let mut data = vec![11, 28, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    data.extend([0; 40]);
    p.all_models = true;
    run(&mut p, &data).unwrap();
    assert!(!p.all_models && p.team_info[2].is_none());
}
