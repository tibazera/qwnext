use qwcore::net::{
    browser::{ServerInfo, parse_status_reply},
    browser_query::ServerBrowser,
    probe::{best_ports, find_proxy_route},
    qtv::{QtvAddress, QtvAnswer},
    qtv_stream::QtvStream,
    udp::{Addr, choose_route},
};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
#[allow(clippy::unwrap_used)] // Test-only fixture: fail immediately if the mock connection breaks.
fn header(stream: &mut TcpStream) -> Vec<u8> {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut out = Vec::new();
    let mut byte = [0];
    while !out.ends_with(b"\n\n") {
        stream.read_exact(&mut byte).unwrap();
        out.push(byte[0]);
        assert!(out.len() <= 16384);
    }
    out
}
fn wait_for(mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(3);
    while !done() {
        assert!(Instant::now() < until, "network fixture timed out");
        thread::sleep(Duration::from_millis(5));
    }
}
#[test]
fn qtv_tcp_fragmented_header_payload_and_command_framing() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let hello = header(&mut stream);
        assert!(hello.starts_with(b"QTV\nVERSION: 1\nSOURCE: 4\n"));
        assert!(!hello.windows(6).any(|p| p == b"inject"));
        stream.write_all(b"QTVS").unwrap();
        thread::sleep(Duration::from_millis(5));
        stream
            .write_all(b"V 1\nBEGIN: game\n\n\xff\x00\x80")
            .unwrap();
        let mut size = [0; 2];
        stream.read_exact(&mut size).unwrap();
        let mut command = vec![0; usize::from(u16::from_le_bytes(size)) - 2];
        stream.read_exact(&mut command).unwrap();
        assert_eq!(command, b"\x01say hi\0");
    });
    let stream = QtvStream::connect(
        QtvAddress::parse(&format!("4@{address}")).unwrap(),
        "player".into(),
        String::new(),
    )
    .unwrap();
    let mut bytes = Vec::new();
    wait_for(|| {
        stream.take(&mut bytes);
        bytes.len() == 3
    });
    assert_eq!(bytes, [255, 0, 128]);
    stream.tell(b"say hi");
    wait_for(|| stream.over());
    assert_eq!(stream.error(), "");
    server.join().unwrap();
}
#[test]
fn qtv_tcp_challenge_response_and_byte_offsets() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        header(&mut stream);
        stream
            .write_all(b"QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: 12345678\n\n")
            .unwrap();
        let proof = header(&mut stream);
        let expected = QtvAnswer {
            auth: "SHA3_512".into(),
            challenge: "12345678".into(),
            ..QtvAnswer::default()
        }
        .reply("example");
        assert!(
            String::from_utf8(proof)
                .unwrap()
                .contains(&format!("PASSWORD: \"{expected}\""))
        );
        stream
            .write_all(b"QTVSV 1\nBEGIN: game\n\n\xff\xfe")
            .unwrap();
    });
    let stream = QtvStream::connect(
        QtvAddress::parse(&address.to_string()).unwrap(),
        "player".into(),
        "example".into(),
    )
    .unwrap();
    wait_for(|| stream.over());
    let mut bytes = Vec::new();
    stream.take(&mut bytes);
    assert_eq!(bytes, [255, 254]);
    assert!(stream.error().is_empty());
    server.join().unwrap();
    let bytes = b"QTVSV 1\nBEGIN: game\n\n\xff\xfe";
    assert_eq!(QtvAnswer::read(bytes).unwrap().rest, bytes.len() - 2);
    for value in [
        b"\xff".as_slice(),
        b"QTVSV \xc3",
        b"QTVSV 1\nPERROR: \xff\n\n",
    ] {
        let _ = QtvAnswer::read(value);
    }
}
#[test]
fn browser_queries_local_favourites_and_rejects_spoofed_status() {
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let address = server.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut bytes = [0; 128];
        let (len, from) = server.recv_from(&mut bytes).unwrap();
        assert_eq!(&bytes[..len], b"\xff\xff\xff\xffstatus 55\n");
        let spoof = UdpSocket::bind("127.0.0.1:0").unwrap();
        spoof
            .send_to(b"\xff\xff\xff\xffn\\hostname\\spoof\\maxclients\\4\n", from)
            .unwrap();
        thread::sleep(Duration::from_millis(5));
        server
            .send_to(
                b"\xff\xff\xff\xffn\\hostname\\local\\map\\dm6\\maxclients\\4\\teamplay\\2\n",
                from,
            )
            .unwrap();
    });
    let mut browser = ServerBrowser::default();
    browser
        .refresh(Vec::new(), vec![address.to_string()])
        .unwrap();
    let now = Instant::now();
    wait_for(|| {
        browser.poll(now.elapsed().as_secs_f64() * 1000.0).unwrap();
        browser.servers().first().is_some_and(|s| s.ping_ms > 0)
    });
    assert_eq!(browser.servers()[0].name, "local");
    assert_eq!(browser.servers()[0].map, "dm6");
    browser.poll(20000.0).unwrap();
    assert!(!browser.busy());
    worker.join().unwrap();
}
#[test]
fn loopback_port_measurement_cancel_and_route_selection() {
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let address = server.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut bytes = [0; 64];
        for _ in 0..2 {
            let (_, from) = server.recv_from(&mut bytes).unwrap();
            server.send_to(b"\xff\xff\xff\xffl", from).unwrap();
        }
    });
    let mut socket = qwcore::net::udp::UdpSocket::new().unwrap();
    let target = Addr::resolve(&address.to_string()).unwrap();
    let cancel = AtomicBool::new(false);
    let result = best_ports(&mut socket, target, 1, 1, &cancel).unwrap();
    assert_eq!(result.answered, 1);
    assert!(result.before > 0.0);
    worker.join().unwrap();
    cancel.store(true, Ordering::Relaxed);
    assert_eq!(
        best_ports(&mut socket, target, 1, 1, &cancel)
            .unwrap()
            .answered,
        0
    );
    let result = find_proxy_route(target, &mut Vec::new(), &[], &cancel).unwrap();
    assert!(result.via.is_empty());
    assert_eq!(result.direct, -1.0);
    assert_eq!(choose_route(&[20.0, 18.9, 18.5]), 2);
    assert_eq!(Addr::resolve("127.0.0.1").unwrap().port_host(), 27500);
}
#[test]
fn coloured_names_and_arbitrary_byte_status_do_not_panic() {
    let mut info = ServerInfo::default();
    assert!(parse_status_reply(
        b"\xff\xff\xff\xffn\\hostname\\\xe1\xe2\xe3\\maxclients\\4\n",
        &mut info
    ));
    assert_eq!(info.name, "abc");
    for byte in 0..=255 {
        let mut packet =
            b"\xff\xff\xff\xffn\\hostname\\name\\maxclients\\4\n1 2 3 4 \"name\" \"skin\" 4 13 \""
                .to_vec();
        packet.extend([byte; 20]);
        packet.extend_from_slice(b"\"\n");
        let _ = parse_status_reply(&packet, &mut info);
    }
}

#[test]
fn unknown_proxy_defaults_and_manual_qtv_addresses_are_safe() {
    use qwcore::net::route::{ProxyPings, ProxyRoute};
    assert_eq!(ProxyPings::default().ping, -1.0);
    assert_eq!(ProxyRoute::default().direct, -1.0);
    let address = QtvAddress {
        host: "127.0.0.1:1".into(),
        stream: "bad\nHEADER: injected".into(),
    };
    assert!(QtvStream::connect(address, "name".into(), String::new()).is_err());
}

#[test]
fn status_strips_color_codes_after_spectator_prefix() {
    let mut info = ServerInfo::default();
    assert!(parse_status_reply(b"\xff\xff\xff\xffn\\hostname\\local\\maxclients\\4\n1 12 10 15 \"&cf00ti&rba\" \"skin\" 4 13\n2 S 5 20 \"\\s\\&cf00\" \"skin\" 0 0\n",&mut info));
    assert_eq!(info.people[0].name, "tiba");
    assert!(info.people[1].spectator);
    assert_eq!(info.people[1].name, "unnamed");
}
