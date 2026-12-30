//! Our own player, moved at once by the commands that the server has not answered yet (`CL_PredictMove`).

use crate::proto::consts::*;
use crate::proto::svc::{PF_DEAD, PF_ON_GROUND, PF_PMC_MASK, PF_PMC_SHIFT, Parser, PlayerState};
use crate::scan::{Scan, atoi};
use crate::world::Vec3;
use crate::world::collision::{Collision, Physent, Shape};
use crate::world::pmove::{Command, Movevars, PmType, State, player_move};

/// What blocks a player (`CL_SetSolidEntities`): the world first, as entity 0, then the brush models of the newest packet.
#[derive(Clone, Debug, PartialEq)]
pub struct Solids {
    pub ents: Vec<Physent>,
    /// The entity number of each.
    pub numbers: Vec<usize>,
}

pub fn solids(p: &Parser) -> Solids {
    let mut s = Solids {
        ents: vec![Physent::WORLD],
        numbers: vec![0],
    };
    let mut add = |number: usize, model: i32, origin: Vec3| {
        let name = usize::try_from(model).ok().and_then(|m| p.models.get(m));
        if let Some([b'*', rest @ ..]) = name.map(Vec::as_slice)
            && !rest.is_empty()
            && let Ok(model) = usize::try_from(atoi(rest))
        {
            let shape = Shape::Model(model);
            s.ents.push(Physent { shape, origin });
            s.numbers.push(number);
        }
    };
    if p.valid_sequence != 0 {
        for e in &p.frames[slot(p.valid_sequence)].entities {
            add(e.number, e.modelindex, e.origin);
        }
    }
    if p.rd_valid {
        for e in p.rd_entities.iter().filter(|e| e.number > MAX_CLIENTS) {
            add(e.number, e.modelindex, e.origin);
        }
    }
    s
}

/// The place of a packet in the rings of the last [`UPDATE_BACKUP`].
pub(super) fn slot(sequence: i32) -> usize {
    sequence as usize % UPDATE_BACKUP
}

/// What the server told of how its game moves (`CL_ProcessServerInfo`).
pub fn movevars(p: &Parser) -> Movevars {
    let key = |name: &[u8], none: f32| {
        let value = p.serverinfo.get(name).filter(|v| !v.is_empty());
        value.map_or(none, |v| Scan(v).leading_float().unwrap_or(0.0))
    };
    let on = |name: &[u8]| key(name, 0.0) != 0.0;
    let v = p.movevars;
    Movevars {
        gravity: v[0],
        stopspeed: v[1],
        maxspeed: v[2],
        spectatormaxspeed: v[3],
        accelerate: v[4],
        airaccelerate: v[5],
        wateraccelerate: v[6],
        friction: v[7],
        waterfriction: v[8],
        entgravity: v[9],
        bunnyspeedcap: key(b"pm_bunnyspeedcap", 0.0),
        ktjump: key(
            b"pm_ktjump",
            if p.gamedir == b"fortress" { 0.0 } else { 1.0 },
        ),
        slidefix: on(b"pm_slidefix"),
        airstep: on(b"pm_airstep"),
        pground: on(b"pm_pground") && p.zext() & Z_EXT_PF_ON_GROUND != 0,
        rampjump: on(b"pm_rampjump"),
    }
}

/// Where a move of this player starts.
pub fn state(p: &Parser, s: &PlayerState) -> State {
    let code = if p.zext() & Z_EXT_PM_TYPE != 0 {
        (s.flags >> PF_PMC_SHIFT) & PF_PMC_MASK
    } else {
        0
    };
    State {
        origin: s.origin,
        velocity: s.velocity,
        kind: match code {
            4 => PmType::Fly,
            2.. => PmType::None,
            _ if s.flags & PF_DEAD != 0 => PmType::Dead,
            _ => PmType::Normal,
        },
        jump_held: code == 1,
        onground: p.zext() & Z_EXT_PF_ON_GROUND != 0 && s.flags & PF_ON_GROUND != 0,
        ..Default::default()
    }
}

pub fn command(u: &Usercmd, msec: f32) -> Command {
    Command {
        angles: u.angles,
        forward: u.forward.into(),
        side: u.side.into(),
        up: u.up.into(),
        buttons: u.buttons,
        msec,
    }
}

/// The commands on their way.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    /// The one that the newest frame of the server answers, then every one sent after it.
    pub commands: Vec<Usercmd>,
    /// The one held now, which goes with the next move.
    pub held: Usercmd,
    /// How long each lasts.
    pub msec: u8,
    /// The packet of the last.
    pub sequence: i32,
}

/// Keeps what the server does not tell: how long a jump out of the water still lasts, by packet.
pub struct Predictor {
    water_jumps: [f32; UPDATE_BACKUP],
}

impl Default for Predictor {
    fn default() -> Self {
        Predictor {
            water_jumps: [0.0; UPDATE_BACKUP],
        }
    }
}

impl Predictor {
    /// Our player as the server will have it once all the pending commands arrive.
    pub fn own(
        &mut self,
        p: &Parser,
        map: &Collision,
        solids: &Solids,
        pending: &Pending,
    ) -> State {
        let mut s = state(p, &p.player_states[p.playernum]);
        let [answered, rest @ ..] = &pending.commands[..] else {
            return s;
        };
        if p.zext() & Z_EXT_PM_TYPE == 0 {
            s.jump_held = answered.buttons & 2 != 0;
        }
        let first = pending.sequence - rest.len() as i32;
        s.waterjumptime = self.water_jumps[slot(first)];
        let vars = movevars(p);
        for (sequence, u) in (first + 1..).zip(rest) {
            let c = command(u, pending.msec.into());
            player_move(map, &solids.ents, &vars, &c, &mut s);
            self.water_jumps[slot(sequence)] = s.waterjumptime;
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::svc::EntityState;
    use crate::world::collision::tests::box_map;

    #[test]
    fn doors_block_and_items_do_not() {
        let mut p = Parser::new();
        p.models = [&b""[..], b"maps/a.bsp", b"*1", b"progs/armor.mdl", b"*"]
            .map(<[u8]>::to_vec)
            .to_vec();
        p.valid_sequence = 65;
        for (number, modelindex) in [(40, 2), (41, 3), (42, 4), (43, 99), (44, -1)] {
            p.frames[1].entities.push(EntityState {
                number,
                modelindex,
                ..Default::default()
            });
        }
        let s = solids(&p);
        assert_eq!(s.numbers, [0, 40]);
        assert_eq!(s.ents[1].shape, Shape::Model(1));
    }

    #[test]
    fn the_pending_commands_move_us() {
        let map = Collision::load(&box_map(&[29, 0, 0, 0])).unwrap();
        let mut p = Parser::new();
        p.player_states[0].origin = [0.0, 0.0, 24.0];
        let run = Usercmd {
            forward: 400,
            ..Default::default()
        };
        let mut pending = Pending {
            commands: vec![run; 11],
            held: run,
            msec: 13,
            sequence: 70,
        };
        let mut predictor = Predictor::default();
        let far = predictor.own(&p, &map, &solids(&p), &pending).origin[0];
        assert!(far > 5.0);
        pending.commands.truncate(1);
        assert_eq!(
            predictor.own(&p, &map, &solids(&p), &pending).origin[0],
            0.0
        );
    }

    #[test]
    fn the_server_says_how_its_game_moves() {
        let mut p = Parser::new();
        p.set_serverinfo(b"\\pm_ktjump\\0.5\\pm_airstep\\1\\pm_pground\\1\\*z_ext\\1");
        let v = movevars(&p);
        assert_eq!((v.ktjump, v.airstep, v.pground), (0.5, true, false));
        p.gamedir = b"fortress".to_vec();
        p.set_serverinfo(b"\\pm_pground\\1\\*z_ext\\64");
        assert_eq!((movevars(&p).ktjump, movevars(&p).pground), (0.0, true));
    }
}
