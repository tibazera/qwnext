//! The messages of a packet, one after the other.

use super::entities::{read_baseline, read_delta};
use super::replacement::check_edict;
use super::*;
use crate::proto::consts::*;
use crate::proto::info;
use crate::scan::is_space;

/// The only sounds a server may play by command, the cues of KTX. Never run a command of a server or a recording.
const CUES: [&str; 3] = [
    "items/protect2.wav",
    "buttons/switch04.wav",
    "ca/sffight.wav",
];
/// The most models, or sounds, of a list; the numbers stay below it.
const MAX_LIST: usize = 4096;

fn skip_coords(r: &mut Reader<'_>, count: usize) -> Result<()> {
    (0..count).try_for_each(|_| r.coord().map(|_| ()))?;
    Ok(())
}

fn read_coords(r: &mut Reader<'_>) -> Result<[f32; 3]> {
    Ok([r.coord()?, r.coord()?, r.coord()?])
}

fn volume(byte: u8) -> f32 {
    f32::from(byte) / 255.0
}

fn attenuation(byte: u8) -> f32 {
    f32::from(byte) / 64.0
}

fn need(on: bool, what: &'static str) -> Result<()> {
    if on {
        return Ok(());
    }
    Err(Error::NotNegotiated(what))
}

fn listed(sound: usize) -> Result<usize> {
    if sound < MAX_LIST {
        return Ok(sound);
    }
    Err(Error::OutOfRange {
        what: "sound",
        value: sound as i64,
    })
}

impl Parser {
    /// Decodes one packet of the server: what follows the header of the netchan. `outgoing` is the number of our newest
    /// packet.
    pub fn parse(
        &mut self,
        r: &mut Reader<'_>,
        incoming: i32,
        outgoing: i32,
        host: &mut dyn Host,
    ) -> Result<()> {
        r.wide = self.ext.fte & FTE_FLOAT_COORDS != 0;
        self.last_sequence = incoming;
        self.stuffs.clear();
        self.downloads.clear();
        while !r.eof() {
            let start = r.pos();
            let id = r.u8()?;
            self.counts[usize::from(id)] += 1;
            if id == svc::DISCONNECT {
                let why = if r.eof() { Vec::new() } else { r.str()? };
                host.disconnect(self, &why);
                return Ok(());
            }
            self.message(r, id, incoming, outgoing, host)?;
            match id {
                svc::SERVERDATA => r.wide = self.ext.fte & FTE_FLOAT_COORDS != 0,
                svc::DOWNLOAD => self.downloads.push(start..r.pos()),
                _ => {}
            }
        }
        Ok(())
    }

    fn message(
        &mut self,
        r: &mut Reader<'_>,
        id: u8,
        incoming: i32,
        outgoing: i32,
        host: &mut dyn Host,
    ) -> Result<()> {
        let fte = |bit| self.ext.fte & bit != 0;
        match id {
            svc::NOP | svc::KILLEDMONSTER | svc::FOUNDSECRET | svc::SELLSCREEN => {}
            svc::NQ_TIME => r.skip(4)?,
            svc::PRINT => {
                let level = r.u8()?;
                let text = r.str()?;
                if !self.for_others {
                    host.print(self, level, &text);
                }
            }
            svc::CENTERPRINT => {
                let text = r.str()?;
                if !self.for_others {
                    self.centerprint = text;
                    self.centerprint_count += 1;
                }
            }
            svc::STUFFTEXT => {
                let start = r.pos() - 1;
                let text = r.str()?;
                self.stuffs.push((start..r.pos(), text.clone()));
                self.read_stufftext(&text);
                host.stufftext(self, &text);
            }
            svc::DAMAGE => {
                let (armor, blood) = (r.u8()?, r.u8()?);
                if !self.for_others {
                    self.damage_armor = armor;
                    self.damage_blood = blood;
                    self.damage_count += 1;
                }
                for i in 0..3 {
                    let at = r.coord()?;
                    if !self.for_others {
                        self.damage_from[i] = at;
                    }
                }
            }
            svc::SERVERDATA => self.read_serverdata(r, host)?,
            svc::SETANGLE => {
                // MVD, and MVD_LAG_TELEPORT: the player it is for, or the reason, comes first
                let first = if self.mvd || self.ext.mvd1 & MVD_LAG_TELEPORT != 0 {
                    r.u8()?
                } else {
                    0
                };
                let to = [r.angle()?, r.angle()?, r.angle()?];
                if self.mvd || !host.game().is_some_and(|g| g.turned(self, to)) {
                    self.set_angles = to;
                    self.turn_kind = if self.mvd { 0 } else { first };
                    self.set_angle_count += 1;
                }
            }
            svc::LIGHTSTYLE => {
                let index = usize::from(r.u8()?);
                let pattern = r.str()?;
                if let Some(style) = self.lightstyles.get_mut(index) {
                    *style = pattern;
                }
            }
            svc::SOUND => self.read_sound(r)?,
            svc::FTE_SOUNDEXTENDED => {
                need(fte(FTE_SOUND_DBL) || self.rd(), "extended sound")?;
                self.read_extended_sound(r)?;
            }
            svc::STOPSOUND => {
                let v = r.i16()?;
                self.add_sound_event(SoundEvent {
                    entity: (v >> 3).into(),
                    channel: (v & 7) as u8,
                    sound: Sound::Stop,
                    volume: 1.0,
                    attenuation: 1.0,
                    at: [0.0; 3],
                });
            }
            svc::SPAWNSTATICSOUND => self.read_static_sound(r, false)?,
            svc::FTE_SPAWNSTATICSOUND2 => {
                let flags = r.u8()?;
                if flags & !1 != 0 {
                    return Err(Error::Invalid("flags of a static sound"));
                }
                self.read_static_sound(r, flags & 1 != 0)?;
            }
            svc::UPDATEFRAGS => {
                let slot = self.client(r)?;
                self.players[slot].frags = r.i16()?.into();
            }
            svc::UPDATEPING => {
                let slot = self.client(r)?;
                self.players[slot].ping = r.i16()?.into();
            }
            svc::UPDATEPL => {
                let slot = self.client(r)?;
                self.players[slot].pl = r.u8()?.into();
            }
            svc::UPDATEENTERTIME => {
                let slot = self.client(r)?;
                // the wire has how many seconds ago
                self.players[slot].entered = self.now - f64::from(r.f32()?);
            }
            svc::UPDATEUSERINFO => {
                let slot = self.client(r)?;
                self.players[slot].userid = r.i32()?;
                self.players[slot].userinfo = r.str()?;
                self.own_role(slot);
            }
            svc::SETINFO => {
                let slot = self.client(r)?;
                let (key, value) = (r.str()?, r.str()?);
                info::set(&mut self.players[slot].userinfo, &key, &value);
                self.own_role(slot);
            }
            svc::SERVERINFO => {
                let (key, value) = (r.str()?, r.str()?);
                self.serverinfo.insert(key, value);
            }
            svc::PLAYERINFO => self.read_playerinfo(r)?,
            svc::MUZZLEFLASH => {
                let number = self.entity_ref(r)?;
                let slot = usize::try_from(number).ok().and_then(|n| n.checked_sub(1));
                if let Some(time) = slot.and_then(|s| self.muzzle_flash.get_mut(s)) {
                    *time = self.now;
                }
            }

            svc::SPAWNBASELINE => {
                let number = r.i16()?;
                let slot = usize::try_from(number).ok();
                let Some(e) = slot.and_then(|n| self.baselines.get_mut(n)) else {
                    return Err(Error::OutOfRange {
                        what: "baseline",
                        value: number.into(),
                    });
                };
                read_baseline(r, e)?;
            }
            svc::FTE_SPAWNBASELINE2 if self.rd() => {
                let number = self.entity_ref(r)?;
                check_edict(number.into())?;
                let number = number as usize; // 23 bits, never below 0
                if number == 0 {
                    return Err(Error::Invalid("baseline of the world"));
                }
                let e = self.read_rd_state(r, None, None, number)?;
                if self.rd_baselines.len() <= number {
                    self.rd_baselines.resize(number + 1, RdEntity::default());
                }
                self.rd_baselines[number] = e;
            }
            svc::FTE_SPAWNBASELINE2 => {
                need(fte(FTE_SPAWN_STATIC2), "baseline as a delta")?;
                let word = r.u16()?;
                let e = read_delta(r, self.ext, &EntityState::default(), word)?;
                self.baselines[e.number] = e;
            }
            svc::SPAWNSTATIC => {
                let mut e = EntityState::default();
                read_baseline(r, &mut e)?;
                self.add_static(e)?;
            }
            svc::FTE_SPAWNSTATIC2 if self.rd() => {
                let e = self.read_rd_state(r, None, None, 0)?;
                self.add_static(EntityState {
                    modelindex: e.modelindex,
                    frame: e.frame,
                    colormap: e.colormap,
                    skinnum: e.skinnum,
                    effects: e.effects.cast_signed(),
                    origin: e.origin,
                    angles: e.angles,
                    ..Default::default()
                })?;
            }
            svc::FTE_SPAWNSTATIC2 => {
                need(fte(FTE_SPAWN_STATIC2), "static entity as a delta")?;
                let word = r.u16()?;
                let e = read_delta(r, self.ext, &EntityState::default(), word)?;
                self.add_static(e)?;
            }
            svc::PACKETENTITIES => self.read_packet_entities(r, false, incoming, outgoing)?,
            svc::DELTAPACKETENTITIES => self.read_packet_entities(r, true, incoming, outgoing)?,
            svc::FTE_UPDATEENTITIES => {
                need(self.rd(), "replacement deltas")?;
                self.read_rd_entities(r, incoming)?;
            }

            svc::TEMP_ENTITY => self.read_temp_entity(r, host)?,
            svc::FTE_TEMP_ENTITY_SIZED => {
                let end = usize::from(r.u16()?) + r.pos();
                self.read_temp_entity(r, host)?;
                r.seek(end)?;
            }
            svc::FTE_CSQCENTITIES | svc::FTE_CSQCENTITIES_SIZED => {
                need(fte(FTE_CSQC), "client-side entities")?;
                self.read_game_entities(r, id == svc::FTE_CSQCENTITIES_SIZED, host)?;
            }
            svc::FTE_CGAMEPACKET => {
                need(fte(FTE_CSQC), "game packet")?;
                if !host.game().is_some_and(|g| g.event(self, r)) {
                    r.seek_end(); // no length: nothing after it can be found
                }
            }
            svc::FTE_CGAMEPACKET_SIZED => {
                let end = usize::from(r.u16()?) + r.pos();
                if let Some(game) = host.game() {
                    game.event(self, r);
                }
                r.seek(end)?;
            }
            svc::FTE_PRECACHE if self.ext.mvd1 & MVD_EZCSQC == 0 => {
                r.u16()?;
                r.str()?;
            }
            // with that extension the number is svc_ezcsqc_setup
            svc::FTE_PRECACHE => {
                if !host.game().is_some_and(|g| g.setup(self, r)) {
                    r.seek_end();
                }
            }

            svc::UPDATESTAT => {
                let index = r.u8()?;
                let v = r.u8()?;
                self.set_stat(index, v.into(), v.into());
            }
            svc::UPDATESTATLONG => {
                let index = r.u8()?;
                let v = r.i32()?;
                self.set_stat(index, v as f32, v);
            }
            svc::FTE_UPDATESTATFLOAT => {
                let index = r.u8()?;
                let v = r.f32()?;
                let whole = if v > -2e9 && v < 2e9 { v as i32 } else { 0 };
                self.set_stat(index, v, whole);
            }
            svc::FTE_UPDATESTATSTRING => {
                let index = r.u8()?;
                self.stat_texts.insert(index, r.str()?);
            }
            svc::SMALLKICK | svc::BIGKICK => {
                if !self.for_others {
                    self.kick_count += 1;
                    self.kick_big = id == svc::BIGKICK;
                }
            }
            svc::INTERMISSION => {
                for v in &mut self.intermission_origin {
                    *v = r.coord()?;
                }
                for v in &mut self.intermission_angles {
                    *v = r.angle()?;
                }
                self.intermission = true;
            }
            svc::CHOKECOUNT => self.choked += u64::from(r.u8()?),
            svc::MAXSPEED => self.movevars[2] = r.f32()?, // ours alone, not everyone's
            svc::ENTGRAVITY => self.movevars[9] = r.f32()?,
            svc::SETPAUSE => self.paused = r.u8()? != 0,

            svc::MODELLIST => self.read_list(r, true, false, host)?,
            svc::SOUNDLIST => self.read_list(r, false, false, host)?,
            svc::FTE_MODELLISTSHORT => {
                need(fte(FTE_MODEL_DBL) || self.rd(), "long model list")?;
                self.read_list(r, true, true, host)?;
            }
            svc::FTE_SOUNDLISTSHORT => {
                need(fte(FTE_SOUND_DBL) || self.rd(), "long sound list")?;
                self.read_list(r, false, true, host)?;
            }
            svc::DOWNLOAD => self.read_download(r, host)?,

            // read, and of no use to us
            svc::CDTRACK => r.skip(1)?,
            svc::FINALE => {
                r.str()?;
            }
            svc::NAILS => {
                let count = usize::from(r.u8()?);
                r.skip(count * 6)?;
            }
            svc::FTE_EFFECT => {
                skip_coords(r, 3)?;
                r.skip(4)?;
            }
            svc::FTE_EFFECT2 => {
                skip_coords(r, 3)?;
                r.skip(6)?;
            }
            svc::FTE_TRAILPARTICLES => {
                self.entity_ref(r)?;
                r.skip(2)?;
                skip_coords(r, 6)?;
            }
            svc::FTE_POINTPARTICLES => {
                r.skip(2)?;
                skip_coords(r, 6)?;
                r.skip(2)?;
            }
            svc::FTE_POINTPARTICLES1 => {
                r.skip(2)?;
                skip_coords(r, 3)?;
            }
            svc::FTE_VOICECHAT => {
                // never announced; MVDs may still carry it: sender, generation, sequence, size, sound
                r.skip(3)?;
                let size = usize::from(r.u16()?);
                r.skip(size)?;
            }
            _ => {
                return Err(Error::UnknownMessage {
                    id,
                    offset: r.pos() - 1,
                });
            }
        }
        Ok(())
    }

    /// The slot of a player, from the wire.
    pub(super) fn client(&self, r: &mut Reader<'_>) -> Result<usize> {
        let slot = usize::from(r.u8()?);
        if slot < MAX_CLIENTS {
            return Ok(slot);
        }
        Err(Error::OutOfRange {
            what: "player",
            value: slot as i64,
        })
    }

    fn set_stat(&mut self, index: u8, value: f32, whole: i32) {
        let index = usize::from(index);
        if let Some(stat) = self
            .stats_of
            .and_then(|who| self.player_stats.get_mut(who)?.get_mut(index))
        {
            *stat = whole;
        }
        if self.stats_of.is_some() && self.stats_of != self.watched {
            return;
        }
        self.stat_numbers[index] = value;
        if let Some(stat) = self.stats.get_mut(index) {
            *stat = whole;
        }
    }

    /// The commands the parser itself knows.
    fn read_stufftext(&mut self, text: &[u8]) {
        if let Some(rest) = text.strip_prefix(b"play ")
            && !self.for_others
        {
            let mut words = rest.split(|&c| is_space(c)).filter(|w| !w.is_empty());
            let cue = words
                .next()
                .and_then(|file| CUES.into_iter().find(|c| c.as_bytes() == file));
            if let (Some(cue), None) = (cue, words.next()) {
                self.add_sound_event(SoundEvent {
                    entity: -1,
                    channel: 0,
                    sound: Sound::Local(cue),
                    volume: 1.0,
                    attenuation: 0.0,
                    at: [0.0; 3],
                });
            }
        }
        if !self.for_others && matches!(text, b"bf" | b"bf\n") {
            self.bonus_count += 1;
        }
        self.read_vwep(text);
    }

    fn read_serverdata(&mut self, r: &mut Reader<'_>, host: &mut dyn Host) -> Result<()> {
        self.ext = Extensions::default();
        loop {
            match r.u32()? {
                PROTO_FTE => self.ext.fte = r.u32()?,
                PROTO_FTE2 => self.ext.fte2 = r.u32()?,
                PROTO_MVD1 => self.ext.mvd1 = r.u32()?,
                PROTOCOL_VERSION => break,
                other => return Err(Error::WrongProtocol(other)),
            }
        }
        let extra = Extensions {
            fte: self.ext.fte & !self.announced.fte,
            fte2: self.ext.fte2 & !self.announced.fte2,
            mvd1: self.ext.mvd1 & !self.announced.mvd1,
        };
        if extra != Extensions::default() {
            return Err(Error::NotAnnounced(extra));
        }
        self.servercount = r.i32()?;
        self.gamedir = r.str()?;
        if self.mvd {
            // an MVD has the demo time here and watches as the last slot (ezQuake's CL_ParseServerData)
            r.skip(4)?;
            self.playernum = MAX_CLIENTS - 1;
            self.spectator = true;
        } else {
            let byte = r.u8()?;
            self.spectator = byte & 128 != 0;
            self.playernum = usize::from(byte & 127);
        }
        if self.playernum >= MAX_CLIENTS {
            return Err(Error::OutOfRange {
                what: "our own slot",
                value: self.playernum as i64,
            });
        }
        self.levelname = r.str()?;
        for v in &mut self.movevars {
            *v = r.f32()?;
        }
        self.clear_map();
        host.serverdata(self);
        Ok(())
    }

    /// `CL_ClearState`: the new map sends its own of all this.
    fn clear_map(&mut self) {
        let new = Parser {
            announced: self.announced,
            ext: self.ext,
            mvd: self.mvd,
            now: self.now,
            stats_of: self.stats_of,
            for_others: self.for_others,
            servercount: self.servercount,
            playernum: self.playernum,
            spectator: self.spectator,
            gamedir: std::mem::take(&mut self.gamedir),
            levelname: std::mem::take(&mut self.levelname),
            movevars: self.movevars,
            qtv_users: std::mem::take(&mut self.qtv_users),
            centerprint: std::mem::take(&mut self.centerprint),
            centerprint_count: self.centerprint_count,
            damage_armor: self.damage_armor,
            damage_blood: self.damage_blood,
            damage_from: self.damage_from,
            damage_count: self.damage_count,
            bonus_count: self.bonus_count,
            kick_count: self.kick_count,
            kick_big: self.kick_big,
            damage_done: std::mem::take(&mut self.damage_done),
            damage_done_count: self.damage_done_count,
            choked: self.choked,
            set_angles: self.set_angles,
            turn_kind: self.turn_kind,
            set_angle_count: self.set_angle_count,
            intermission_origin: self.intermission_origin,
            intermission_angles: self.intermission_angles,
            temp_event_count: self.temp_event_count,
            sound_events: std::mem::take(&mut self.sound_events),
            sound_event_count: self.sound_event_count,
            rd_time: self.rd_time,
            rd_resets: self.rd_resets,
            counts: self.counts,
            entity_flushes: self.entity_flushes,
            last_sequence: self.last_sequence,
            stuffs: std::mem::take(&mut self.stuffs),
            downloads: std::mem::take(&mut self.downloads),
            watched: self.watched,
            ..Parser::default()
        };
        *self = new;
        if self.mvd {
            // a recording has every weapon in its stats
            self.read_vwep(
                b"//vwep vwplayer w_axe w_shot w_shot2 w_nail w_nail2 w_rock w_rock2 w_light",
            );
        }
    }

    fn read_list(
        &mut self,
        r: &mut Reader<'_>,
        models: bool,
        short: bool,
        host: &mut dyn Host,
    ) -> Result<()> {
        let mut n = usize::from(if short { r.u16()? } else { r.u8()?.into() });
        let what = if models { "models" } else { "sounds" };
        if n >= MAX_LIST {
            return Err(Error::TooMany(what));
        }
        let wide =
            self.rd() || self.ext.fte & if models { FTE_MODEL_DBL } else { FTE_SOUND_DBL } != 0;
        let list = if models {
            &mut self.models
        } else {
            &mut self.sounds
        };
        loop {
            let name = r.str()?;
            if name.is_empty() {
                break;
            }
            n += 1;
            if n >= MAX_LIST || (n >= 256 && !wide) {
                return Err(Error::TooMany(what));
            }
            if list.len() <= n {
                list.resize(n + 1, Vec::new());
            }
            if models && name == b"progs/player.mdl" {
                self.player_model = n as i32;
            }
            list[n] = name;
        }
        // only the low byte comes
        let next = match r.u8()? {
            0 => 0,
            low => (n & 0xff00) + usize::from(low),
        };
        if models {
            host.modellist_done(self, next);
        } else {
            host.soundlist_done(self, next);
        }
        Ok(())
    }

    fn add_static(&mut self, e: EntityState) -> Result<()> {
        if self.statics.len() >= MAX_STATIC_ENTITIES {
            return Err(Error::TooMany("static entities"));
        }
        self.statics.push(e);
        Ok(())
    }

    /// Also the body of the connectionless `\chunk` packets.
    pub fn read_download(&mut self, r: &mut Reader<'_>, host: &mut dyn Host) -> Result<()> {
        let message = if self.ext.fte & FTE_CHUNKED_DOWNLOADS != 0 {
            let number = r.i32()?;
            if number < 0 {
                Download::Announced {
                    total: r.i32()?,
                    name: r.str()?,
                }
            } else {
                let data = r.bytes(CHUNK_SIZE)?;
                Download::Chunk { number, data }
            }
        } else {
            let (size, percent) = (r.i16()?, r.u8()?);
            if size < -1 || percent > 100 {
                return Err(Error::Invalid("size or percent of a download"));
            }
            let data = r.bytes(size.max(0).cast_unsigned().into())?;
            Download::Classic {
                size,
                percent,
                data,
            }
        };
        host.download(self, &message);
        Ok(())
    }

    /// `CL_ParseStartSoundPacket`.
    fn read_sound(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let word = r.u16()?;
        let mut e = SoundEvent {
            entity: (word >> 3 & 1023).into(),
            channel: (word & 7) as u8,
            sound: Sound::Stop,
            volume: 1.0,
            attenuation: 1.0,
            at: [0.0; 3],
        };
        if word & 1 << 15 != 0 {
            e.volume = volume(r.u8()?);
        }
        if word & 1 << 14 != 0 {
            e.attenuation = attenuation(r.u8()?);
        }
        e.sound = Sound::Listed(r.u8()?.into());
        e.at = read_coords(r)?;
        self.add_sound_event(e);
        Ok(())
    }

    fn read_extended_sound(&mut self, r: &mut Reader<'_>) -> Result<()> {
        const VOLUME: u32 = 1;
        const ATTENUATION: u32 = 2;
        const MORE: u32 = 4; // with replacement deltas, as all from TIME up but LARGE_SOUND
        const LARGE_ENTITY: u32 = 8;
        const LARGE_SOUND: u32 = 16;
        const TIME: u32 = 64;
        const PITCH: u32 = 128;
        const VELOCITY: u32 = 256;
        const UNUSED: u32 = 512 | 1024 | 8192 | 16384 | 32768;
        let bad = Error::Invalid("flags of a sound");
        let rd = self.rd();
        let mut flags = u32::from(r.u8()?);
        if rd && flags & MORE != 0 {
            // the high flags: the ones at the top of the first byte say how many more follow
            let first = r.u8()?;
            let count = first.leading_ones();
            let mut more = u32::from(first) & (0xff >> count);
            for _ in 0..count {
                let next = r.u8()?;
                if more > 255 {
                    return Err(bad);
                }
                more = more << 8 | u32::from(next);
            }
            flags |= more << 8;
        }
        let mut allowed = VOLUME | ATTENUATION | LARGE_ENTITY | LARGE_SOUND;
        if rd {
            allowed |= MORE | TIME | PITCH | VELOCITY | UNUSED;
        }
        if flags & !allowed != 0 {
            return Err(bad);
        }
        let on = |bit| flags & bit != 0;
        let mut loud = 1.0;
        if on(VOLUME) {
            loud = volume(r.u8()?);
        }
        let mut fades = 1.0;
        if on(ATTENUATION) {
            fades = attenuation(r.u8()?);
        }
        if on(PITCH) {
            r.skip(1)?;
        }
        if on(TIME) {
            r.skip(2)?;
        }
        if on(VELOCITY) {
            r.skip(6)?;
        }
        let (entity, channel) = if on(LARGE_ENTITY) {
            let entity = if rd {
                self.entity_ref(r)?
            } else {
                r.u16()?.into()
            };
            (entity, r.u8()?)
        } else {
            let word = r.u16()?;
            (i32::from(word >> 3), (word & 7) as u8)
        };
        let sound = if on(LARGE_SOUND) {
            r.u16()?.into()
        } else {
            usize::from(r.u8()?)
        };
        let at = read_coords(r)?;
        check_edict(entity.into())?;
        self.add_sound_event(SoundEvent {
            entity,
            channel,
            sound: Sound::Listed(listed(sound)?),
            volume: loud,
            attenuation: fades,
            at,
        });
        Ok(())
    }

    fn read_static_sound(&mut self, r: &mut Reader<'_>, short: bool) -> Result<()> {
        const MOST: usize = 1024; // far above any real map
        let at = read_coords(r)?;
        let sound = if short {
            r.u16()?.into()
        } else {
            usize::from(r.u8()?)
        };
        let s = StaticSound {
            at,
            sound: listed(sound)?,
            volume: volume(r.u8()?),
            attenuation: attenuation(r.u8()?),
        };
        if self.static_sounds.len() < MOST {
            self.static_sounds.push(s);
        }
        Ok(())
    }

    /// Every type ezQuake's `CL_ParseTEnt` takes; the QW, FTE and DarkPlaces ones need no negotiation.
    fn read_temp_entity(&mut self, r: &mut Reader<'_>, host: &mut dyn Host) -> Result<()> {
        if host.game().is_some_and(|g| g.temp_entity(self, r)) {
            return Ok(());
        }
        let kind = r.u8()?;
        match kind {
            // TE_LIGHTNING1..3
            5 | 6 | 9 => {
                let beam = Beam {
                    entity: self.entity_ref(r)?,
                    kind: if kind == 9 { 3 } else { kind - 4 },
                    start: read_coords(r)?,
                    end: read_coords(r)?,
                    end_time: self.now + 0.2,
                };
                if !host.game().is_some_and(|g| g.own_beam(self, &beam)) {
                    self.add_beam(beam);
                }
            }
            // TE_GUNSHOT, TE_BLOOD
            2 | 12 => {
                let count = r.u8()?;
                let at = read_coords(r)?;
                self.add_temp_event(TempEvent {
                    kind: Some(kind),
                    count,
                    at,
                    time: self.now,
                });
            }
            // The other Quake ones are a position, and get drawn.
            0..=13 => {
                let at = read_coords(r)?;
                let shown =
                    kind == TE_EXPLOSION && host.game().is_some_and(|g| g.exploded(self, at));
                if !shown {
                    self.add_effect(kind, at, self.now);
                }
            }
            // FTE and DarkPlaces, a position too
            14 | 15 | 20 | 21 | 57..=59 | 70 | 72 | 75 | 78 => skip_coords(r, 3)?,
            17 => skip_coords(r, 6)?, // TEQW_RAILTRAIL
            18 => {
                // TEQW_BEAM
                self.entity_ref(r)?;
                skip_coords(r, 6)?;
            }
            19 => {
                // TEQW_EXPLOSION2: palette start, length
                skip_coords(r, 3)?;
                r.skip(2)?;
            }
            50 | 51 => {
                // TEDP_BLOOD, SPARK: velocity as chars, count
                skip_coords(r, 3)?;
                r.skip(4)?;
            }
            52 => {
                // TEDP_BLOODSHOWER: mins, maxs, speed, count
                skip_coords(r, 7)?;
                r.skip(2)?;
            }
            53 => {
                // TEDP_EXPLOSIONRGB
                skip_coords(r, 3)?;
                r.skip(3)?;
            }
            54 => {
                // TEDP_PARTICLECUBE
                skip_coords(r, 9)?;
                r.skip(4)?;
                skip_coords(r, 1)?;
            }
            55 | 56 => {
                // TEDP_PARTICLERAIN, SNOW
                skip_coords(r, 9)?;
                r.skip(3)?;
            }
            73 => {
                // TEDP_CUSTOMFLASH
                skip_coords(r, 3)?;
                r.skip(5)?;
            }
            74 | 77 | 79 => {
                // TEDP_FLAMEJET, SMOKE, TEI_PLASMAHIT
                skip_coords(r, 6)?;
                r.skip(1)?;
            }
            76 => skip_coords(r, 9)?, // TEDP_TEI_G3: start, end, angles
            _ => return Err(Error::UnknownTempEntity(kind)),
        }
        Ok(())
    }

    /// `svc_fte_csqcentities`: numbers, each to remove or with a payload that only the module can read.
    fn read_game_entities(
        &mut self,
        r: &mut Reader<'_>,
        sized: bool,
        host: &mut dyn Host,
    ) -> Result<()> {
        loop {
            let word = r.u16()?;
            let number = usize::from(word & 0x7fff);
            if word == 0 {
                return Ok(());
            }
            if word & 0x8000 != 0 {
                if number == 0 {
                    return Err(Error::Invalid("removal of the world"));
                }
                if let Some(game) = host.game() {
                    game.remove_entity(self, number);
                }
                continue;
            }
            let size = if sized { r.u16()?.into() } else { 0 };
            let end = r.pos() + size;
            let read = host
                .game()
                .is_some_and(|g| g.update_entity(self, number, r));
            if sized {
                r.seek(end)?;
            } else if !read {
                r.seek_end(); // no length: the rest of the packet cannot be read
                return Ok(());
            }
        }
    }
}
