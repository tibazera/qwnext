//! Headless adapter matching tools/compat/svc.cpp; no Quake assets required.
use qwcore::proto::{
    Reader,
    effects::Temporary,
    protocol::Extensions,
    svc::{Event, Parser, ServerData},
};
use std::{
    error::Error,
    io::{self, BufRead},
};
fn main() -> Result<(), Box<dyn Error>> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        let mut fields = line.split_whitespace();
        let mut number = || -> Result<u32, Box<dyn Error>> {
            Ok(fields.next().ok_or("missing field")?.parse()?)
        };
        let ext = Extensions {
            fte: number()?,
            fte2: number()?,
            mvd1: number()?,
        };
        let mvd = number()? != 0;
        let hex = fields.next().ok_or("missing bytes")?;
        let mut bytes = Vec::new();
        if hex != "-" {
            for pair in hex.as_bytes().chunks(2) {
                bytes.push(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?);
            }
        }
        let server = ServerData {
            extensions: ext,
            servercount: 0,
            gamedir: Vec::new(),
            player: 0,
            spectator: false,
            level: Vec::new(),
            movevars: [0.0; 10],
        };
        let mut p = Parser {
            offered: ext,
            mvd,
            incoming_sequence: 1,
            outgoing_sequence: 1,
            server: Some(server),
            ..Parser::default()
        };
        let mut sounds = 0;
        let mut temps = 0;
        let result = p.parse(&mut Reader::new(&bytes), |event| match event {
            Event::Sound(_) => sounds += 1,
            Event::Temporary(Temporary::Particle { .. }) => temps += 1,
            _ => {}
        });
        if result.is_err() {
            println!("error");
            continue;
        }
        let entities = &p.frames[1].entities;
        println!(
            "ok {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            p.stats[0],
            p.frags[0],
            u8::from(p.paused),
            p.models.len(),
            u8::from(p.all_models),
            p.sounds.len(),
            p.server.as_ref().map_or(0, |s| s.servercount),
            p.valid_sequence,
            entities.len(),
            entities.first().map_or(0, |e| e.model),
            entities.first().map_or(0, |e| e.origin[0].to_bits()),
            p.player_model,
            p.players[0].origin[0].to_bits(),
            p.replacement
                .entities
                .iter()
                .filter(|e| e.number != 0)
                .count(),
            sounds,
            temps,
            p.userinfo[0].id,
            p.statics.len(),
            p.damage_count,
            p.set_angle_count,
            p.centerprint_count
        );
    }
    Ok(())
}
