//! What every step of a script changes in the game, as `tools/compat/server.c` prints it: program, map, script.
//! For rules that are a native module: library, map, script, game directory and the name of the map.
use qwcore::fs::Vfs;
use qwcore::proto::{entities::Frame, protocol::Usercmd};
use qwserver::{Call, Game, Server, Setup};
use std::{fs, io::Write, path::Path, sync::Arc};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Replay<G> {
    s: Server<G>,
    fields: Vec<(i32, bool)>,
    globals: Vec<(i32, bool)>,
    old_fields: Vec<i32>,
    old_globals: Vec<i32>,
    alive: Vec<bool>,
    sounds: bool,
    step: usize,
    result: i32,
    frames: [Option<Frame>; 2],
}

impl<G: Game> Replay<G> {
    fn vm(&mut self) -> &mut G {
        &mut self.s.vm
    }
    fn entity(&mut self, s: &str) -> Result<i32> {
        if s == "r" {
            let at = self.result;
            return Ok(self.vm().i(at)?);
        }
        let n: i32 = s[1..].parse()?;
        let count = self.vm().edict_count();
        Ok(match s.as_bytes()[0] {
            b'e' => n,
            _ if count > 33 => 33 + n % (count - 33),
            _ => 0,
        })
    }
    fn word(&mut self, s: &str) -> Result<i32> {
        Ok(match s.as_bytes()[0] {
            b'x' => u32::from_str_radix(&s[1..], 16)? as i32,
            b'@' => self.vm().function(&s.as_bytes()[1..]),
            _ => self.entity(s)?,
        })
    }
    fn dump(&mut self, out: &mut impl Write) -> Result<()> {
        let v = &self.s.vm;
        let (count, width) = (v.edict_count(), v.field_words());
        writeln!(out, "= step {} {count}", self.step)?;
        self.step += 1;
        self.old_fields.resize((count * width) as usize, 0);
        self.alive.resize(count as usize, false);
        let show = |out: &mut dyn Write, entity: bool, w: i32| {
            if entity {
                writeln!(out, " e{}", v.read(w))
            } else {
                writeln!(out, " {w:08x}")
            }
        };
        for e in 0..count {
            let alive = v.alive(e);
            if std::mem::replace(&mut self.alive[e as usize], alive) != alive {
                writeln!(out, "= {e} {}", if alive { "lives" } else { "dies" })?
            }
            for &(f, entity) in &self.fields {
                let w = v.ei(e, f)?;
                if std::mem::replace(&mut self.old_fields[(e * width + f) as usize], w) != w {
                    write!(out, "= {e}.{f}")?;
                    show(out, entity, w)?
                }
            }
        }
        for &(g, entity) in &self.globals {
            let w = v.i(g)?;
            if std::mem::replace(&mut self.old_globals[g as usize], w) != w {
                write!(out, "= g{g}")?;
                show(out, entity, w)?
            }
        }
        for who in 1..3 {
            let heard = self.s.take_datagram(who);
            if self.sounds && !heard.is_empty() {
                writeln!(out, "= hears {who} {}", hex(&heard))?
            }
        }
        Ok(())
    }
    fn line(&mut self, line: &str, out: &mut impl Write) -> Result<()> {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w[0] {
            "F" => self.fields.push((w[1].parse()?, w[2] == "e")),
            "G" => self.globals.push((w[1].parse()?, w[2] == "e")),
            "R" => self.result = w[1].parse()?,
            "S" => self.sounds = w[1] == "1",
            "w" => {
                let (e, x) = (self.entity(w[1])?, self.word(w[3])?);
                self.vm().set_ei(e, w[2].parse()?, x)?
            }
            "g" => {
                let x = self.word(w[2])?;
                self.vm().set_i(w[1].parse()?, x)?
            }
            "j" => {
                self.s.enter(w[1].parse()?, b"")?;
                self.dump(out)?
            }
            "t" => {
                self.s.frame(w[1].parse()?)?;
                self.dump(out)?
            }
            "c" => {
                let e = self.entity(w[1])?;
                let Server { vm: v, world } = &mut self.s;
                v.set_f(v.global(b"time"), world.time as f32)?;
                v.set_i(v.global(b"self"), e)?;
                v.set_i(v.global(b"other"), 0)?;
                let f = v.function(w[2].as_bytes());
                v.run(world, Call::Think(f))?;
                self.dump(out)?
            }
            "k" => {
                let text = line.splitn(3, ' ').nth(2).unwrap_or_default();
                self.s.typed(w[1].parse()?, text.as_bytes())?;
                self.dump(out)?
            }
            "x" => {
                self.s.world.console(&line.as_bytes()[2..])?;
                self.s.world.console(b"\n")?
            }
            "n" => {
                let info = format!("\\name\\{}", w[2]);
                self.s.world.userinfo[w[1].parse::<usize>()? - 1] = info.into()
            }
            "v" => {
                let who: i32 = w[1].parse()?;
                let old = self.frames[who as usize - 1].take();
                let seq = old.as_ref().map_or(0, |f| f.sequence) + 1;
                let old = old.filter(|_| w[2] == "1");
                let (bytes, frame) = self.s.view(who, seq, old.as_ref())?;
                writeln!(out, "= sees {who} {}", hex(&bytes))?;
                writeln!(
                    out,
                    "= stats {who} {}",
                    hex(&self.s.take_reliable(who).packets().concat())
                )?;
                self.frames[who as usize - 1] = Some(frame);
                self.dump(out)?
            }
            "m" => {
                let mut cmds = vec![];
                for x in w[3..].as_chunks::<8>().0 {
                    let angle = |s: &str| -> Result<f32> {
                        Ok(f32::from_bits(u32::from_str_radix(&s[1..], 16)?))
                    };
                    cmds.push(Usercmd {
                        msec: x[0].parse()?,
                        angles: [angle(x[1])?, angle(x[2])?, 0.],
                        forward: x[3].parse()?,
                        side: x[4].parse()?,
                        up: x[5].parse()?,
                        buttons: x[6].parse()?,
                        impulse: x[7].parse()?,
                    })
                }
                self.s.packet(w[1].parse()?, &cmds)?;
                self.dump(out)?
            }
            _ => return Err("bad script".into()),
        }
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn play<G: Game>(s: Server<G>, globals: usize, script: &str) -> Result<()> {
    let mut replay = Replay {
        s,
        fields: vec![],
        globals: vec![],
        old_fields: vec![],
        old_globals: vec![0; globals],
        alive: vec![],
        sounds: false,
        step: 0,
        result: 0,
        frames: [None, None],
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for line in script.lines() {
        if let Err(e) = replay.line(line, &mut out) {
            out.flush()?;
            return Err(format!("{line}: {e}").into());
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [progs, map, script] => {
            let s = Server::spawn("test", &fs::read(map)?, &fs::read(progs)?)?;
            let globals = s.vm.globals().len();
            play(s, globals, &fs::read_to_string(script)?)
        }
        [library, map, script, base, name] => {
            // The second map of the server, which keeps what the first one set, as the other program does.
            let (files, bsp) = (Arc::new(Vfs::new(base, "qw")), fs::read(map)?);
            let setup = Setup {
                files: Some(files.clone()),
                commands: b"exec server.cfg\n".to_vec(),
                ..Default::default()
            };
            let kept = Server::open(name, &bsp, Path::new(library), setup)?.close()?;
            let setup = Setup {
                files: Some(files),
                kept: Some(kept),
                ..Default::default()
            };
            let s = Server::open(name, &bsp, Path::new(library), setup)?;
            play(s, 86, &fs::read_to_string(script)?)
        }
        _ => Err("arguments: program, map, script".into()),
    }
}
