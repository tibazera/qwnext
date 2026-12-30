//! The commands servers send as text (`svc_stufftext`), and the hidden messages of an MVD.
//! A line that is not what it should be changes nothing, and the functions return false.

use super::{DamageDone, Parser, TeamInfo, WeaponStat};
use crate::proto::consts::{CLIENT_Z_EXT, MAX_CLIENTS};
use crate::proto::info;
use crate::proto::scan::{Scan, atoi, is_space};

fn slot(number: i32) -> Option<usize> {
    usize::try_from(number).ok().filter(|&n| n < MAX_CLIENTS)
}

fn contains(text: &[u8], part: &[u8]) -> bool {
    text.windows(part.len()).any(|w| w == part)
}

impl Parser {
    /// The `Z_EXT_*` bits both sides know, from `*z_ext` in the serverinfo.
    pub fn zext(&self) -> i32 {
        self.serverinfo
            .get(&b"*z_ext"[..])
            .map_or(0, |v| atoi(v) & CLIENT_Z_EXT)
    }

    /// Our own userinfo changed: a server turns a spectator into a player ("join") without a new signon.
    pub(super) fn own_role(&mut self, slot: usize) {
        if self.mvd || slot != self.playernum {
            return; // an MVD always watches
        }
        let info = [&self.players[slot].userinfo[..], b"\\"].concat();
        if contains(&info, b"\\name\\") {
            // without one the slot is being cleared (ezQuake's CL_ProcessUserInfo)
            self.spectator = contains(&info, b"\\*spectator\\1\\");
        }
    }

    /// `\key\value...`, quoted or not, in place of the whole serverinfo (`CL_FullServerinfo_f`).
    pub fn set_serverinfo(&mut self, text: &[u8]) {
        let text = match text {
            [b'"', inner @ .., b'"'] => inner,
            _ => text,
        };
        self.serverinfo = info::pairs(text)
            .map(|(k, v)| (k.to_vec(), v.to_vec()))
            .collect();
    }

    /// `//vwep vwplayer w_axe w_shot...`
    pub fn read_vwep(&mut self, line: &[u8]) {
        let Some(list) = line.strip_prefix(b"//vwep ") else {
            return;
        };
        let mut names = Vec::new();
        for word in list.split(|&c| is_space(c)).filter(|w| !w.is_empty()) {
            if names.len() == 32 {
                break; // MAX_VWEP_MODELS
            }
            if contains(word, b"..") || word[0] == b'/' || word.iter().any(|c| b"\\:".contains(c)) {
                return;
            }
            let mut name = word.to_vec();
            if word != b"-" {
                if !name.contains(&b'/') {
                    name.splice(..0, *b"progs/");
                }
                if !name.contains(&b'.') {
                    name.extend(b".mdl");
                }
            }
            names.push(name);
        }
        self.vwep = names;
    }

    /// `//tinfo CLIENT X Y Z HEALTH ARMOR ITEMS "NICK" SHELLS NAILS ROCKETS CELLS`
    pub fn read_team_info(&mut self, line: &[u8]) -> bool {
        let read = || {
            let mut s = Scan(line);
            s.literal(b"//tinfo")?;
            let who = s.int()?;
            let at = [s.float()?, s.float()?, s.float()?];
            let (health, armor, items) = (s.int()?, s.int()?, s.int()?);
            s.spaces();
            s.literal(b"\"")?;
            let end = s.0.iter().position(|&c| c == b'"')?;
            let nick = s.0[..end.min(32)].to_vec();
            let mut rest = Scan(&s.0[end + 1..]);
            let mut counts = [0; 4]; // older servers send none
            for count in &mut counts {
                let Some(n) = rest.int() else { break };
                *count = n;
            }
            let info = TeamInfo {
                when: self.now,
                at,
                health,
                armor,
                items,
                counts,
                nick,
            };
            Some((slot(who)?, info))
        };
        let Some((who, info)) = read() else {
            return false;
        };
        self.team_info[who] = info;
        true
    }

    /// `//wps CLIENT WEAPON ATTACKS HITS`
    pub fn read_weapon_stats(&mut self, line: &[u8]) -> bool {
        const NAMES: [&[u8]; 8] = [b"axe", b"sg", b"ssg", b"ng", b"sng", b"gl", b"rl", b"lg"];
        let read = || {
            let mut s = Scan(line);
            s.literal(b"//wps")?;
            let who = slot(s.int()?)?;
            let weapon = s.word(7)?;
            let (attacks, hits) = (s.int()?, s.int()?);
            let index = NAMES.iter().position(|&n| n == weapon)?;
            Some((who, index, WeaponStat { attacks, hits }))
        };
        let Some((who, weapon, stat)) = read() else {
            return false;
        };
        self.weapon_stats[who][weapon] = stat;
        true
    }

    /// `//qul ACTION ID "NAME"`: 1 joined, 2 another name, 3 left, 4 was here already.
    pub fn read_qtv_user(&mut self, line: &[u8]) -> bool {
        let mut s = Scan(line);
        let numbers = s
            .literal(b"//qul")
            .and_then(|()| Some((s.int()?, s.int()?)));
        let Some((action @ 1..=4, id)) = numbers else {
            return false;
        };
        if action == 3 {
            return self.qtv_users.remove(&id).is_some();
        }
        s.spaces();
        let mut name = &s.0[..s.0.len().min(64)];
        if let Some(inner) = name.strip_prefix(b"\"") {
            name = inner.split(|&c| c == b'"').next().unwrap_or_default();
        }
        while let [rest @ .., b'\n' | b'\r'] = name {
            name = rest;
        }
        if name.is_empty() || (self.qtv_users.len() >= 256 && !self.qtv_users.contains_key(&id)) {
            return false;
        }
        self.qtv_users.insert(id, name.to_vec());
        true
    }

    /// `//spi SPECTATOR PLAYER`
    pub fn read_spectator_info(&mut self, line: &[u8]) -> bool {
        let mut s = Scan(line);
        let numbers = s
            .literal(b"//spi")
            .and_then(|()| Some((slot(s.int()?)?, s.int()?)));
        let Some((spectator, player)) = numbers else {
            return false;
        };
        self.following[spectator] = slot(player);
        true
    }

    /// `//ktx di X Y Z DEATHTYPE DAMAGE SPLASH TEAM`
    pub fn read_damage_done(&mut self, line: &[u8]) -> bool {
        let read = || {
            let mut s = Scan(line);
            s.literal(b"//ktx")?;
            s.spaces();
            s.literal(b"di")?;
            let at = [s.float()?, s.float()?, s.float()?];
            let _how = s.int()?;
            Some(DamageDone {
                at,
                damage: s.int()?,
                splash: s.int()? != 0,
                team: s.int()? != 0,
                when: 0.0,
            })
        };
        let Some(damage) = read() else { return false };
        self.add_damage_done(damage);
        true
    }

    /// The payload of a `dem_multiple` to nobody (`CL_ParseHiddenDataMessage`): size, type, payload, again and again.
    pub fn read_hidden(&mut self, mut data: &[u8]) {
        while let [s0, s1, s2, s3, t0, t1, rest @ ..] = data {
            let size = u32::from_le_bytes([*s0, *s1, *s2, *s3]) as usize;
            let Some((payload, next)) = rest.split_at_checked(size) else {
                return; // also -1, the end
            };
            if let (7, &[f0, f1, b0, b1, v0, v1, d0, d1]) =
                (u16::from_le_bytes([*t0, *t1]), payload)
            {
                // mvdhidden_dmgdone
                let by = usize::from(u16::from_le_bytes([b0, b1]));
                let to = usize::from(u16::from_le_bytes([v0, v1]));
                let damage = i16::from_le_bytes([d0, d1]).into();
                let splash = u16::from_le_bytes([f0, f1]) & 0x8000 != 0;
                self.hidden_damage(by, to, damage, splash);
            }
            data = next;
        }
    }

    fn hidden_damage(&mut self, by: usize, to: usize, damage: i32, splash: bool) {
        let Some(watched) = self.watched.filter(|&w| w < MAX_CLIENTS) else {
            return;
        };
        if by != watched + 1 || to == by || !(1..=MAX_CLIENTS).contains(&to) {
            return;
        }
        let team = |slot: usize| info::get(&self.players[slot].userinfo, b"team");
        let teamplay = self
            .serverinfo
            .get(&b"teamplay"[..])
            .is_some_and(|v| atoi(v) != 0);
        let mates = teamplay && !team(watched).is_empty() && team(watched) == team(to - 1);
        self.add_damage_done(DamageDone {
            at: self.player_states[to - 1].origin,
            damage,
            splash,
            team: mates,
            when: 0.0,
        });
    }
}
