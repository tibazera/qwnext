#![allow(clippy::unwrap_used)]
use qwserver::Server;
use session::support::{map, program};
#[test]
fn load() {
    let mut s = Server::spawn("box", &map(), &program()).unwrap();
    assert_eq!(s.world.models[3], b"progs/player.mdl");
    assert_eq!(s.world.baselines[1].model, 3);
    assert_eq!(s.vm.ev(33, s.vm.field(b"angles")).unwrap(), [0., 90., 0.]);
    s.frame(0.05).unwrap();
    assert!((s.world.time - 1.25).abs() < 1e-6);
    assert!(s.frame(f64::NAN).is_err());
    assert!(Server::spawn("box", &map()[..128], &program()).is_err());
    assert!(Server::spawn("box", &map(), &program()[..60]).is_err());
}
use qwcore::csqc::{Context, arg};
#[test]
fn builtins() {
    let mut s = Server::spawn("box", &map(), &program()).unwrap();
    let v = &mut s.vm;
    let mut ctx = Context::new(&mut s.world);
    v.set_i(arg(0), 33).unwrap();
    v.set_v(arg(1), [32., 0., 48.]).unwrap();
    v.set_ef(33, v.field(b"solid"), 2.).unwrap();
    v.set_ev(33, v.field(b"mins"), [-4.; 3]).unwrap();
    v.set_ev(33, v.field(b"maxs"), [4.; 3]).unwrap();
    v.call(&mut ctx, 4, 2).unwrap();
    v.set_v(arg(0), [0., 0., 48.]).unwrap();
    v.set_v(arg(1), [64., 0., 48.]).unwrap();
    v.set_i(arg(3), 1).unwrap();
    v.call(&mut ctx, 5, 4).unwrap();
    assert_eq!(v.i(v.global(b"trace_ent")).unwrap(), 33);
    assert_eq!(v.v(v.global(b"trace_endpos")).unwrap()[0], 27.96875);
    v.set_f(arg(0), 2.).unwrap();
    v.set_s(arg(1), b"abc".to_vec()).unwrap();
    v.call(&mut ctx, 6, 2).unwrap();
    assert_eq!(ctx.host.styles[2], b"abc");
}
#[test]
fn toss_and_bounce() {
    for (kind, expected) in [(6, 0.), (10, 140.), (5, -200.)] {
        let mut s = Server::spawn("box", &map(), &program()).unwrap();
        let v = &mut s.vm;
        v.set_ev(33, v.field(b"origin"), [0., 0., 24.]).unwrap();
        v.set_ev(33, v.field(b"velocity"), [0., 0., -200.]).unwrap();
        v.set_ef(33, v.field(b"movetype"), kind as f32).unwrap();
        s.frame(0.1).unwrap();
        assert_eq!(s.vm.ev(33, s.vm.field(b"velocity")).unwrap()[2], expected)
    }
}
use qwcore::net::{
    netchan::Netchan,
    udp::{Addr, UdpSocket},
};
use qwserver::Host;
fn host() -> Host {
    Host::new(Server::spawn("box", &map(), &program()).unwrap())
}
fn request(h: &mut Host, text: &str) -> Vec<u8> {
    session::request(h, text).unwrap()
}
fn connect(h: &mut Host) -> Netchan {
    session::connect(h).unwrap()
}
#[test]
fn handshake() {
    let mut h = host();
    assert_eq!(request(&mut h, "ping")[4], b'l');
    assert_eq!(request(&mut h, "status")[4], b'n');
    assert_eq!(request(&mut h, "connect 28 297 0 \"\"")[4], b'n');
    let mut ch = connect(&mut h);
    let pkt = ch.transmit(b"\x04new\0");
    let addr = Addr::default();
    assert_eq!(h.receive(addr, &pkt).unwrap().unwrap()[8], 11);
    assert!(h.receive(addr, &pkt).unwrap().is_none());
    assert!(h.receive(addr, &ch.transmit(b"\x04begin 1\0")).is_err());
    assert!(h.allow_download("maps/../x.bsp", vec![]).is_err());
    assert!(h.allow_download("qwprogs.dat", vec![]).is_err());
}
#[test]
fn udp_ping() {
    let mut h = host();
    let socket = UdpSocket::bind_loopback(0).unwrap();
    let client = UdpSocket::bind_loopback(0).unwrap();
    let addr = socket.local_addr().unwrap();
    assert_eq!(addr.ip, [127, 0, 0, 1]);
    client.send(addr, b"\xff\xff\xff\xffping").unwrap();
    let mut reply = vec![];
    for _ in 0..20 {
        h.poll(&socket).unwrap();
        if client.recv(&mut reply, 5).is_some() {
            break;
        }
    }
    assert_eq!(reply, b"\xff\xff\xff\xffl");
}

#[path = "../examples/session.rs"]
#[allow(dead_code)]
mod session;
#[test]
fn play() {
    assert_eq!(session::play().unwrap(), [2., 0., 24.])
}

#[test]
fn delta_add_change_remove() {
    let (mut h, mut ch, mut p) = session::join().unwrap();
    for (model, x) in [(3., 16.), (3., 20.), (0., 20.)] {
        let v = &mut h.server.vm;
        let name = v.new_string(b"progs/x.mdl".to_vec()).unwrap();
        v.set_ei(33, v.field(b"model"), name).unwrap();
        v.set_ef(33, v.field(b"modelindex"), model).unwrap();
        v.set_ev(33, v.field(b"origin"), [x, 0., 64.]).unwrap();
        let base = p.valid_sequence;
        p.frames[ch.outgoing_sequence() as usize % 64].delta_sequence = base;
        session::exchange(&mut h, &mut ch, &mut p, &[5, base as u8]).unwrap();
        assert_eq!(p.valid_sequence, ch.incoming_sequence());
        let ents = &p.frames[p.valid_sequence as usize % 64].entities;
        if model == 0. {
            assert!(ents.is_empty())
        } else {
            assert_eq!(ents.len(), 1);
            assert_eq!(ents[0].number, 33);
            assert_eq!(ents[0].origin, [x, 0., 64.]);
        }
    }
}
#[test]
fn download_and_drop() {
    let mut h = host();
    let mut ch = connect(&mut h);
    h.allow_download("maps/box.bsp", vec![42; 770]).unwrap();
    for (text, len) in [
        ("download maps/private.bsp", -1i16),
        ("download maps/box.bsp", 768),
        ("nextdl", 2),
    ] {
        let mut msg = vec![4];
        msg.extend(text.as_bytes());
        msg.push(0);
        let pkt = h
            .receive(Addr::default(), &ch.transmit(&msg))
            .unwrap()
            .unwrap();
        let at = ch.process(&pkt).unwrap();
        let data = &pkt[at..];
        assert_eq!(data[0], 41);
        assert_eq!(i16::from_le_bytes([data[1], data[2]]), len);
        assert_eq!(&data[4..], vec![42; len.max(0) as usize]);
    }
    let reply = h
        .receive(Addr::default(), &ch.transmit(b"\x04drop\0"))
        .unwrap()
        .unwrap();
    assert_eq!(reply[8], 2);
    assert!(h.server.world.userinfo[0].is_empty());
}
#[test]
fn think_then_impact() {
    let mut h = host();
    let v = &mut h.server.vm;
    let f = v.function(b"record");
    v.set_ei(33, v.field(b"think"), f).unwrap();
    v.set_ef(33, v.field(b"nextthink"), 1.25).unwrap();
    h.frame(0.03).unwrap();
    assert_eq!(h.server.vm.i(113).unwrap(), 33);
    let v = &mut h.server.vm;
    assert_eq!(v.ef(33, v.field(b"nextthink")).unwrap(), 0.);
    v.set_ei(33, v.field(b"touch"), f).unwrap();
    v.set_ef(33, v.field(b"solid"), 2.).unwrap();
    v.set_ef(33, v.field(b"movetype"), 6.).unwrap();
    v.set_ev(33, v.field(b"velocity"), [0., 0., -700.]).unwrap();
    v.set_i(113, 0).unwrap();
    h.frame(0.1).unwrap();
    assert_eq!(h.server.vm.i(113).unwrap(), 33);
    assert_eq!(h.server.vm.i(114).unwrap(), 0);
}
#[test]
fn safestrafe_and_bad_crc() {
    let (mut h, mut ch, _) = session::join().unwrap();
    h.server.world.safe_strafe = 1;
    let cmd = qwcore::proto::protocol::Usercmd {
        side: 320,
        msec: 25,
        ..Default::default()
    };
    let org = h.server.vm.field(b"origin");
    h.server.usercmd(1, cmd).unwrap();
    assert_eq!(h.server.vm.ev(1, org).unwrap()[1], 0.);
    h.server.usercmd(1, cmd).unwrap();
    assert_ne!(h.server.vm.ev(1, org).unwrap()[1], 0.);
    let mut msg = [3, 0, 0, 0, 0, 0, 0, 0, 0];
    msg[1] = qwcore::proto::checksum::sequence_crc(&msg[2..], ch.outgoing_sequence()) ^ 1;
    assert!(h.receive(Addr::default(), &ch.transmit(&msg)).is_err());
    assert!(h.server.world.userinfo[0].is_empty())
}

#[test]
#[ignore = "requires a local id1 installation"]
fn local_dm6() {
    let fs = qwcore::fs::Vfs::new("C:/qwnext", "qw");
    let bsp = fs.read("maps/dm6.bsp", false, 0).unwrap();
    let progs = fs.read("qwprogs.dat", false, 0);
    eprintln!("local qwprogs.dat: {}", progs.is_some());
    let progs = progs.unwrap_or_else(program);
    let mut s = Server::spawn("dm6", &bsp, &progs).unwrap();
    assert!(s.world.sight.is_some());
    s.frame(0.02).unwrap();
}

#[test]
fn platform_carries_player_and_stops_at_think() {
    let (mut h, _, _) = session::join().unwrap();
    let v = &mut h.server.vm;
    v.set_ef(33, v.field(b"movetype"), 7.).unwrap();
    v.set_ef(33, v.field(b"solid"), 4.).unwrap();
    v.set_ef(33, v.field(b"modelindex"), 2.).unwrap();
    v.set_ef(33, v.field(b"nextthink"), 0.05).unwrap();
    v.set_ei(33, v.field(b"think"), v.function(b"record"))
        .unwrap();
    v.set_ev(33, v.field(b"velocity"), [0., 0., 100.]).unwrap();
    v.set_ev(33, v.field(b"origin"), [0.; 3]).unwrap();
    v.set_ef(1, v.field(b"flags"), 512.).unwrap();
    v.set_ei(1, v.field(b"groundentity"), 33).unwrap();
    h.frame(0.1).unwrap();
    let v = &h.server.vm;
    assert_eq!(v.ev(1, v.field(b"origin")).unwrap(), [0., 0., 29.]);
    assert_eq!(v.ev(33, v.field(b"origin")).unwrap(), [0., 0., 5.]);
    assert_eq!(v.i(113).unwrap(), 33);
}

#[test]
fn step_lands_before_thinking() {
    let mut h = host();
    let v = &mut h.server.vm;
    v.set_ef(33, v.field(b"movetype"), 4.).unwrap();
    v.set_ev(33, v.field(b"velocity"), [0., 0., -700.]).unwrap();
    v.set_ef(33, v.field(b"nextthink"), 1.35).unwrap();
    v.set_ei(33, v.field(b"think"), v.function(b"record"))
        .unwrap();
    h.frame(0.1).unwrap();
    let v = &h.server.vm;
    assert_eq!(v.ef(33, v.field(b"flags")).unwrap() as i32 & 512, 512);
    assert_eq!(v.i(113).unwrap(), 33)
}
