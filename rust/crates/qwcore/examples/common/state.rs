//! The whole state of a parser as text: the same that `parity/state.h` prints of the C++ one.

use std::fmt::Display;

use qwcore::proto::consts::MAX_CLIENTS;
use qwcore::proto::info;
use qwcore::proto::svc::*;

#[derive(Default)]
pub struct Out(pub String);

impl Out {
    pub fn n(&mut self, v: impl Display) {
        self.0 += &format!("{v} ");
    }
    pub fn b(&mut self, v: bool) {
        self.n(u8::from(v));
    }
    pub fn fs(&mut self, v: &[f32]) {
        for x in v {
            self.n(x.to_bits());
        }
    }
    pub fn d(&mut self, v: f64) {
        self.n(v.to_bits());
    }
    pub fn s(&mut self, v: &[u8]) {
        self.n(v.len());
        for c in v {
            self.0 += &format!("{c:02x}");
        }
        self.0.push(' ');
    }
    pub fn name(&mut self, v: &str) {
        self.0 += &format!("\n{v} ");
    }

    pub fn entity(&mut self, e: &EntityState) {
        self.n(e.number);
        for v in [
            e.flags,
            e.modelindex,
            e.frame,
            e.colormap,
            e.skinnum,
            e.effects,
        ] {
            self.n(v);
        }
        self.fs(&e.origin);
        self.fs(&e.angles);
        self.n(e.trans);
        for c in e.colourmod {
            self.n(c);
        }
    }

    pub fn rd_entity(&mut self, e: &RdEntity) {
        self.n(e.number);
        self.fs(&e.origin);
        self.fs(&e.angles);
        for v in [e.modelindex, e.modelindex2, e.frame, e.skinnum, e.colormap] {
            self.n(v);
        }
        self.n(e.effects);
        self.n(e.pmovetype);
        for k in 0..3 {
            self.n(e.movement[k]);
            self.n(e.velocity[k]);
        }
        self.fs(&e.view);
        self.n(e.msec);
        self.n(e.weaponframe);
        self.n(e.alpha);
        self.b(e.solid);
    }

    pub fn list(&mut self, name: &str, list: &[Vec<u8>]) {
        self.name(name);
        for v in list {
            self.s(v);
        }
    }

    pub fn state(&mut self, p: &Parser) {
        self.name("ext");
        self.n(p.ext.fte);
        self.n(p.ext.fte2);
        self.n(p.ext.mvd1);
        self.n(p.zext());
        self.name("server");
        self.n(p.servercount);
        self.n(p.playernum);
        self.b(p.spectator);
        self.s(&p.gamedir);
        self.s(&p.levelname);
        self.fs(&p.movevars);
        self.list("models", &p.models);
        self.n(p.player_model);
        self.list("sounds", &p.sounds);
        self.list("vwep", &p.vwep);
        self.name("info");
        for (k, v) in &p.serverinfo {
            self.s(k);
            self.s(v);
        }
        self.list("styles", &p.lightstyles);
        for i in 0..MAX_CLIENTS {
            self.player(p, i);
        }
        self.name("stats");
        for v in p.stats {
            self.n(v);
        }
        self.fs(&p.stat_numbers);
        for (k, v) in &p.stat_texts {
            self.n(k);
            self.s(v);
        }
        self.name("qtv");
        for (k, v) in &p.qtv_users {
            self.n(k);
            self.s(v);
        }
        self.name("center");
        self.s(&p.centerprint);
        self.n(p.centerprint_count);
        self.name("damage");
        self.n(p.damage_armor);
        self.n(p.damage_blood);
        self.fs(&p.damage_from);
        self.n(p.damage_count);
        self.n(p.bonus_count);
        self.n(p.kick_count);
        self.b(p.kick_big);
        self.n(p.choked);
        for v in &p.damage_done {
            self.fs(&v.at);
            self.n(v.damage);
            self.b(v.splash);
            self.b(v.team);
            self.d(v.when);
        }
        self.n(p.damage_done_count);
        self.name("view");
        self.fs(&p.set_angles);
        self.n(p.turn_kind);
        self.n(p.set_angle_count);
        self.b(p.paused);
        self.b(p.intermission);
        self.fs(&p.intermission_origin);
        self.fs(&p.intermission_angles);
        self.events(p);
        self.entities(p);
        self.name("counts");
        for v in p.counts {
            self.n(v);
        }
        self.name("stuffs");
        for (at, text) in &p.stuffs {
            self.n(at.start);
            self.n(at.end);
            self.s(text);
        }
        self.name("downloads");
        for at in &p.downloads {
            self.n(at.start);
            self.n(at.end);
        }
    }

    pub fn player(&mut self, p: &Parser, i: usize) {
        let q = &p.players[i];
        self.name("player");
        self.n(i);
        for v in [q.userid, q.frags, q.ping, q.pl] {
            self.n(v);
        }
        self.d(q.entered);
        self.s(&q.userinfo);
        self.s(info::get(&q.userinfo, b"team"));
        let t = &p.player_states[i];
        for v in [
            t.flags,
            t.frame,
            t.msec,
            t.modelindex,
            t.skinnum,
            t.effects,
            t.weaponframe,
        ] {
            self.n(v);
        }
        self.n(t.alpha);
        self.fs(&t.origin);
        self.fs(&t.velocity);
        self.fs(&t.viewangles);
        for v in t.movement {
            self.n(v);
        }
        self.n(t.weapon);
        self.n(t.sequence);
        for v in p.player_stats[i] {
            self.n(v);
        }
        let m = &p.team_info[i];
        self.d(m.when);
        self.fs(&m.at);
        for v in [m.health, m.armor, m.items].into_iter().chain(m.counts) {
            self.n(v);
        }
        self.s(&m.nick);
        for w in p.weapon_stats[i] {
            self.n(w.attacks);
            self.n(w.hits);
        }
        self.n(p.following[i].map_or(-1, |v| v as i64));
        self.d(p.muzzle_flash[i]);
    }

    pub fn events(&mut self, p: &Parser) {
        self.name("beams");
        for b in &p.beams {
            self.n(b.entity);
            self.n(b.kind);
            self.fs(&b.start);
            self.fs(&b.end);
            self.d(b.end_time);
        }
        self.name("explosions");
        for e in &p.explosions {
            self.d(e.start);
            if e.start != -1.0 {
                self.fs(&e.at);
            }
        }
        self.name("temps");
        for e in &p.temp_events {
            self.n(e.kind.unwrap());
            self.n(e.count);
            self.fs(&e.at);
            self.d(e.time);
        }
        self.n(p.temp_event_count);
        self.name("heard");
        for e in &p.sound_events {
            let (sound, local) = match e.sound {
                Sound::Listed(n) => (n as i64, ""),
                Sound::Local(name) => (0, name),
                Sound::Stop => (-1, ""),
            };
            self.n(e.entity);
            self.n(e.channel);
            self.n(sound);
            self.fs(&[e.volume, e.attenuation]);
            self.fs(&e.at);
            self.s(local.as_bytes());
        }
        self.n(p.sound_event_count);
        self.name("loops");
        for e in &p.static_sounds {
            self.n(e.sound);
            self.fs(&[e.volume, e.attenuation]);
            self.fs(&e.at);
        }
    }

    pub fn entities(&mut self, p: &Parser) {
        for v in p.frames.iter().filter(|v| v.valid || v.sequence != 0) {
            self.name("frame");
            self.n(v.delta_sequence);
            self.n(v.sequence);
            self.b(v.valid);
            for e in &v.entities {
                self.entity(e);
            }
        }
        self.name("valid");
        self.n(p.valid_sequence);
        self.n(p.entity_flushes);
        self.n(p.last_sequence);
        for (i, e) in p.baselines.iter().enumerate() {
            if *e != EntityState::default() {
                self.name("baseline");
                self.n(i);
                self.entity(e);
            }
        }
        self.name("statics");
        for e in &p.statics {
            self.entity(e);
        }
        for e in p.rd_entities.iter().filter(|e| e.number != 0) {
            self.name("rd");
            self.rd_entity(e);
        }
        for e in p.rd_baselines.iter().filter(|e| e.number != 0) {
            self.name("rdbase");
            self.rd_entity(e);
        }
        self.name("rdstate");
        self.b(p.rd_valid);
        self.fs(&[p.rd_time]);
        self.n(p.rd_resets);
        self.n(p.rd_live());
    }
}

/// What the C++ side calls `sumOf`.
pub fn sum_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
