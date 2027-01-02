use qwcore::{
    net::{
        browser::{ServerInfo, parse_status_reply, words_match},
        netchan::Netchan,
        qtv::{QtvAddress, QtvAnswer},
        route::{ProxyPings, ProxyTo, shortest_route},
        udp::{Addr, choose_route},
    },
    proto::Writer,
};
fn hex(bytes: &[u8]) {
    for byte in bytes {
        print!("{byte:02x}");
    }
    println!();
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for text in [
        "4@host",
        "4@proxy@host:28000",
        "@bad",
        "bad;host",
        "host:28000",
    ] {
        println!(
            "address {}",
            QtvAddress::parse(text)
                .map_or("invalid".into(), |a| format!("{}|{}", a.stream, a.host))
        );
    }
    for packet in [
        b"QTVSV 1\nBEGIN: game\n\n\xff".as_slice(),
        b"QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: 12345678\n\n",
        b"QTVSV 1.2\nBEGIN: x\n\n",
        b"QTVSV 2\n\n",
        b"QTVSV 1\nPERROR: missing\n\n",
    ] {
        for n in 0..=packet.len() {
            print!("answer {n} ");
            if let Some(a) = QtvAnswer::read(&packet[..n]) {
                println!(
                    "{}|{}|{}|{}|{}",
                    a.rest,
                    a.error,
                    a.auth,
                    a.challenge,
                    a.reply("example")
                );
            } else {
                println!("pending");
            }
        }
    }
    for means in [
        &[20.0, 18.9, 18.5][..],
        &[20.0, 19.5, 19.2],
        &[0.0, 25.0],
        &[20.0, 19.0, 19.0],
        &[],
    ] {
        println!("route {}", choose_route(means));
    }
    let mut channel = Netchan::new(12345);
    channel.queue_reliable(b"cmd");
    hex(&channel.transmit(&[1, 2]));
    let mut reply = Writer::default();
    reply.s32(0x80000005_u32 as i32);
    reply.s32(0x80000002_u32 as i32);
    let result = channel.process(&reply.bytes);
    println!(
        "process {} {} {}",
        u8::from(result.is_some()),
        result.unwrap_or(0),
        channel.dropped()
    );
    println!(
        "duplicate {}",
        u8::from(channel.process(&reply.bytes).is_some())
    );
    hex(&channel.transmit(&[3]));
    for body in [b"\\hostname\\local\\map\\dm6\\maxclients\\4\\teamplay\\2\n1 12 10 15 \"&cf00player&r\" \"skin\" 4 13 \"red\"\n2 S 5 20 \"\\s\\&cfa0\" \"skin\" 0 0\n".as_slice(), b"\\hostname\\\xe1\xe2\xe3\\maxclients\\4\n"] {
        let mut wire=b"\xff\xff\xff\xffn".to_vec(); wire.extend_from_slice(body); let mut s=ServerInfo::default(); let ok=parse_status_reply(&wire,&mut s);
        println!("status {}|{}|{}|{}|{}|{}|{}|{}",u8::from(ok),s.name,s.map,s.mode,s.players,s.max_players,s.roster,s.ping_ms);
        for p in s.people { println!("person {}|{}|{}|{}|{}|{}|{}",p.name,p.team,p.frags,p.ping,p.top,p.bottom,u8::from(p.spectator)); }
    }
    println!(
        "search {} {}",
        u8::from(words_match("São Paulo DM6", "sao dm6")),
        u8::from(words_match("São Paulo", "rio"))
    );
    let target = Addr::resolve("1.2.3.4:27500").ok_or("target")?;
    let proxy = Addr::resolve("5.6.7.8:30000").ok_or("proxy")?;
    let route = shortest_route(
        target,
        80.0,
        &[ProxyPings {
            proxy,
            ping: 15.0,
            reach: vec![ProxyTo {
                to: target,
                ms: 20.0,
            }],
        }],
        3.0,
    );
    println!("proxy {} {} {}", route.via.len(), route.direct, route.best);
    Ok(())
}
