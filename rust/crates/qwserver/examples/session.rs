//! Play a synthetic game through the same packet interface used by UDP.
#[path = "../tests/support/mod.rs"]
pub mod support;
use qwcore::net::{netchan::Netchan, udp::Addr};
use qwserver::{Host, Server};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub fn request(h: &mut Host, text: &str) -> Result<Vec<u8>> {
    let mut b = vec![255; 4];
    b.extend(text.as_bytes());
    h.receive(Addr::default(), &b)?.ok_or("no reply".into())
}
pub fn connect(h: &mut Host) -> Result<Netchan> {
    let b = request(h, "getchallenge")?;
    let challenge = std::str::from_utf8(b.get(5..).ok_or("bad challenge")?)?
        .strip_suffix('\0')
        .ok_or("a challenge without its end")?;
    if request(h, &format!("connect 28 297 {challenge} \"\\name\\player\""))?.get(4) != Some(&b'j')
    {
        return Err("connection refused".into());
    }
    Ok(Netchan::new(297))
}
use qwcore::{
    client::prediction::{self, PendingMoves, SentMove, Solids},
    proto::{Reader, Writer, checksum::sequence_crc, protocol::Usercmd, svc::Parser},
};
pub fn exchange(h: &mut Host, ch: &mut Netchan, p: &mut Parser, bytes: &[u8]) -> Result<()> {
    let pkt = ch.transmit(bytes);
    let reply = h.receive(Addr::default(), &pkt)?.ok_or("no packet")?;
    let at = ch.process(&reply).ok_or("bad sequence")?;
    p.incoming_sequence = ch.incoming_sequence();
    p.outgoing_sequence = ch.outgoing_sequence();
    p.parse(&mut Reader::new(&reply[at..]), |_| {})?;
    Ok(())
}
pub fn join() -> Result<(Host, Netchan, Parser)> {
    let bsp = support::map();
    let checksum = qwcore::fs::map_checksums(&bsp).ok_or("bad map")?.checksum2;
    let prespawn = format!("prespawn 1 0 {}", checksum as i32);
    let mut h = Host::new(Server::spawn("box", &bsp, &support::program())?);
    let mut ch = connect(&mut h)?;
    let mut p = Parser::default();
    for text in [
        "new",
        "soundlist 1 0",
        "modellist 1 0",
        &prespawn,
        "spawn 1 0",
        "begin 1",
    ] {
        let mut b = Writer::default();
        b.u8(4);
        b.string(text.as_bytes());
        exchange(&mut h, &mut ch, &mut p, &b.bytes)?
    }
    if p.stats[0] != 100 || p.players[0].origin != [0., 0., 24.] {
        return Err("bad spawn".into());
    }
    Ok((h, ch, p))
}
pub fn play() -> Result<[f32; 3]> {
    let (mut h, mut ch, mut p) = join()?;
    let cmd = Usercmd {
        forward: 320,
        msec: 25,
        ..Default::default()
    };
    let moves = PendingMoves {
        cmds: vec![SentMove::default(), SentMove { cmd, msec: 25. }],
        ..Default::default()
    };
    let predicted = prediction::predict_own(
        &p,
        &h.server.world.collision,
        &Solids::of(&p),
        &moves,
        &mut [0.; 64],
    );
    let mut b = Writer::default();
    b.bytes
        .extend([5, p.valid_sequence as u8, 3, 0, 0, 0, 0, 0, 0]);
    prediction::write_delta_usercmd(&mut b, &Usercmd::default(), &cmd, 25);
    b.bytes[3] = sequence_crc(&b.bytes[4..], ch.outgoing_sequence());
    p.frames[ch.outgoing_sequence() as usize % 64].delta_sequence = p.valid_sequence;
    h.frame(0.025)?;
    exchange(&mut h, &mut ch, &mut p, &b.bytes)?;
    if p.players[0].origin != predicted.origin
        || p.players[0].velocity != predicted.velocity
        || p.valid_sequence != p.incoming_sequence
    {
        return Err("prediction mismatch".into());
    }
    Ok(p.players[0].origin)
}
fn main() -> Result<()> {
    println!("Predicted and received {:?}", play()?);
    Ok(())
}
