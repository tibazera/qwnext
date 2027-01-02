//! A game on this computer: cargo run -p qwserver --example local --locked --offline -j 4 -- BASEDIR MAP [GAMEDIR [COMMAND...]]
//!
//! With a native module in GAMEDIR (qwprogs.dll or .so, as KTX has) it makes the rules. Otherwise qwprogs.dat does.
//! Each COMMAND runs when the map starts, such as "set k_defmode ffa".
use qwcore::{fs::Vfs, net::udp::UdpSocket};
use qwserver::{Event, Game, Host, Server, Setup};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

type Failure = Box<dyn std::error::Error>;

/// Plays until the rules ask for another map.
fn play<G: Game>(
    map: &str,
    server: Server<G>,
    socket: &UdpSocket,
) -> Result<(Host<G>, String), Failure> {
    let mut host = Host::new(server);
    println!("{map} on {}", socket.local_addr()?);
    let mut last = Instant::now();
    loop {
        host.poll(socket)?;
        let elapsed = last.elapsed();
        if elapsed >= Duration::from_millis(13) {
            last = Instant::now();
            host.frame(elapsed.as_secs_f64())?;
            for event in host.server.world.events.drain(..) {
                if let Event::Print(text) = event {
                    eprint!("{}", String::from_utf8_lossy(&text))
                }
            }
            if let Some(next) = host.server.world.next_map.take() {
                return Ok((host, String::from_utf8(next)?));
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let base = args.first().ok_or("missing game directory")?;
    let mut map = args.get(1).ok_or("missing map name")?.clone();
    let game = args.get(2).map_or("qw", String::as_str);
    let fs = Arc::new(Vfs::new(base, game));
    let library = ["qwprogs.dll", "qwprogs.so"]
        .map(|name| Path::new(base).join(game).join(name))
        .into_iter()
        .find(|p| p.exists());
    let commands = args.get(3..).unwrap_or_default().join("\n").into_bytes();
    let socket = UdpSocket::bind_loopback(0)?;
    let mut kept = None;
    loop {
        let bsp = fs
            .read(&format!("maps/{map}.bsp"), false, 0)
            .ok_or("missing BSP")?;
        map = match &library {
            Some(library) => {
                let setup = Setup {
                    files: Some(fs.clone()),
                    commands: if kept.is_none() {
                        commands.clone()
                    } else {
                        Vec::new()
                    },
                    seed: 1,
                    kept,
                };
                let (host, next) = play(&map, Server::open(&map, &bsp, library, setup)?, &socket)?;
                kept = Some(host.server.close()?);
                next
            }
            None => {
                let progs = fs
                    .read("qwprogs.dat", false, 0)
                    .ok_or("missing qwprogs.dat")?;
                play(&map, Server::spawn(&map, &bsp, &progs)?, &socket)?.1
            }
        }
    }
}
