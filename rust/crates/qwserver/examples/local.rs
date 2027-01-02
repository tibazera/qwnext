//! cargo run -p qwserver --example local --locked --offline -j 4 -- BASEDIR MAP
use qwcore::{fs::Vfs, net::udp::UdpSocket};
use qwserver::{Event, Host, Server};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let fs = Vfs::new(args.next().ok_or("missing game directory")?, "qw");
    let mut map = args.next().ok_or("missing map name")?;
    let progs = fs
        .read("qwprogs.dat", false, 0)
        .ok_or("missing qwprogs.dat")?;
    let socket = UdpSocket::bind_loopback(0)?;
    loop {
        let bsp = fs
            .read(&format!("maps/{map}.bsp"), false, 0)
            .ok_or("missing BSP")?;
        let mut host = Host::new(Server::spawn(&map, &bsp, &progs)?);
        println!("{} on {}", map, socket.local_addr()?);
        let mut last = Instant::now();
        loop {
            host.poll(&socket)?;
            let now = Instant::now();
            let elapsed = now.duration_since(last);
            if elapsed >= Duration::from_millis(13) {
                host.frame(elapsed.as_secs_f64())?;
                last = now;
                for event in host.server.world.events.drain(..) {
                    if let Event::Print(text) = event {
                        eprint!("{}", String::from_utf8_lossy(&text))
                    }
                }
                if let Some(next) = host.server.world.next_map.take() {
                    map = String::from_utf8(next)?;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
