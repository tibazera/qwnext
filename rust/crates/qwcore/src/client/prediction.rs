//! Our own player ahead of the server: the commands it has not answered, replayed from its newest state.
//! Matches the last part of `src/client/live.cpp` (`solidsOf`, `movevars`, `pmoveState`, `predictOwn`) and `SafeStrafe`.

use crate::client::number::real_of;
use crate::proto::Writer;
use crate::proto::entities::Player;
use crate::proto::protocol::{MAX_CLIENTS, UPDATE_BACKUP, UPDATE_MASK, Usercmd};
use crate::proto::svc::Parser;
use crate::world::collision::{Collision, Physent, Vec3};
use crate::world::pmove::{Movevars, PmType, PmoveCmd, PmoveState, player_move};

const ZEXT_PM_TYPE: u32 = 1; // the server says PMC codes in the player's flags
const ZEXT_PF_ONGROUND: u32 = 1 << 6;
const ZEXT_PF_SOLID: u32 = 1 << 8;
const PF_DEAD: u32 = 1 << 9;
const PF_PMC_SHIFT: u32 = 11;
const PF_PMC_MASK: u32 = 7;
const PF_ONGROUND: u32 = 1 << 22;
const PF_SOLID: u32 = 1 << 23;

/// What blocks a player (`CL_SetSolidEntities`): the world first, then the brush models of the newest packet.
#[derive(Clone, Debug, PartialEq)]
pub struct Solids {
    pub ents: Vec<Physent>,
    /// The entity number of each; 0 for the world and for players.
    pub numbers: Vec<usize>,
}

impl Solids {
    pub fn of(p: &Parser) -> Self {
        let mut s = Self {
            ents: vec![Physent::default()],
            numbers: vec![0],
        };
        let mut add = |number: usize, model: i32, origin: Vec3| {
            let name = usize::try_from(model).ok().and_then(|m| p.models.get(m));
            let Some([b'*', digits @ ..]) = name.map(Vec::as_slice) else {
                return;
            };
            if model > 0 && !digits.is_empty() {
                let model = real_of(&String::from_utf8_lossy(digits)) as i32;
                s.ents.push(Physent {
                    model,
                    origin,
                    ..Physent::default()
                });
                s.numbers.push(number);
            }
        };
        if p.valid_sequence != 0 {
            for e in &p.frames[slot_of(p.valid_sequence)].entities {
                add(e.number, e.model, e.origin);
            }
        }
        if p.replacement.valid {
            for e in &p.replacement.entities {
                if e.number > MAX_CLIENTS {
                    add(e.number, i32::from(e.model), e.origin);
                }
            }
        }
        s
    }
}

/// Where a sequence is in the rings of 64.
pub(crate) fn slot_of(sequence: i32) -> usize {
    sequence as usize & UPDATE_MASK
}

/// The slot of our own player.
pub fn own_slot(p: &Parser) -> usize {
    p.server.as_ref().map_or(0, |s| usize::from(s.player))
}

/// The movement rules of the server (`CL_ProcessServerInfo`).
pub fn movevars(p: &Parser) -> Movevars {
    let key = |name: &str, none: f32| match p.serverinfo.get(name.as_bytes()) {
        Some(v) if !v.is_empty() => real_of(&String::from_utf8_lossy(v)),
        _ => none,
    };
    let (numbers, fortress) = p.server.as_ref().map_or(([0.0; 10], false), |s| {
        (s.movevars, s.gamedir == b"fortress")
    });
    Movevars {
        bunnyspeedcap: key("pm_bunnyspeedcap", 0.0),
        ktjump: key("pm_ktjump", if fortress { 0.0 } else { 1.0 }),
        slidefix: key("pm_slidefix", 0.0) != 0.0,
        airstep: key("pm_airstep", 0.0) != 0.0,
        pground: key("pm_pground", 0.0) != 0.0 && p.zext() & ZEXT_PF_ONGROUND != 0,
        rampjump: key("pm_rampjump", 0.0) != 0.0,
        ..Movevars::from(numbers)
    }
}

/// Where a move of this player starts.
pub fn pmove_state(p: &Parser, s: &Player) -> PmoveState {
    let code = if p.zext() & ZEXT_PM_TYPE != 0 {
        s.flags >> PF_PMC_SHIFT & PF_PMC_MASK
    } else {
        0
    };
    PmoveState {
        origin: s.origin,
        velocity: s.velocity,
        kind: match code {
            4 => PmType::Fly,
            2.. => PmType::None,
            _ if s.flags & PF_DEAD != 0 => PmType::Dead,
            _ => PmType::Normal,
        },
        jump_held: code == 1,
        onground: p.zext() & ZEXT_PF_ONGROUND != 0 && s.flags & PF_ONGROUND != 0,
        ..PmoveState::default()
    }
}

pub fn pmove_cmd(u: &Usercmd, msec: f32) -> PmoveCmd {
    PmoveCmd {
        angles: u.angles,
        forward: f32::from(u.forward),
        side: f32::from(u.side),
        up: f32::from(u.up),
        buttons: u.buttons,
        msec,
    }
}

/// Whether the newest packet has this player's body (spectators have none).
pub fn player_current(p: &Parser, slot: usize) -> bool {
    current_at(p, slot, newest_player_sequence(p))
}

pub(super) fn current_at(p: &Parser, slot: usize, newest: i32) -> bool {
    let spectator = b"\\*spectator\\1";
    newest != 0
        && p.players.get(slot).is_some_and(|s| s.sequence == newest)
        && !p.userinfo[slot]
            .info
            .windows(spectator.len())
            .any(|w| w == spectator)
}

pub fn newest_player_sequence(p: &Parser) -> i32 {
    p.players.iter().map(|s| s.sequence).fold(0, i32::max)
}

/// Whether the server lets this player stop others.
pub fn player_solid(p: &Parser, s: &Player) -> bool {
    if p.zext() & ZEXT_PF_SOLID != 0 {
        s.flags & PF_SOLID != 0
    } else {
        s.flags & PF_DEAD == 0
    }
}

/// A command as it was sent, or played back: with how long it lasts, in ms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SentMove {
    pub cmd: Usercmd,
    pub msec: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingMoves {
    /// The command the newest server frame answers, then every one sent after it.
    pub cmds: Vec<SentMove>,
    /// The one being typed: it goes with the next send.
    pub held: Usercmd,
    /// How long each command lasts.
    pub msec: i32,
    /// Of the newest one sent.
    pub sequence: i32,
    /// How many ms ago that one was due.
    pub ms: f32,
}

impl Default for PendingMoves {
    fn default() -> Self {
        Self {
            cmds: Vec::new(),
            held: Usercmd::default(),
            msec: 13,
            sequence: 0,
            ms: 0.0,
        }
    }
}

/// By command, how long a jump out of the water still lasts: the server does not say.
pub type WaterJumps = [f32; UPDATE_BACKUP];

/// `CL_PredictMove`: our own player from the newest server state, moved by the commands it has not answered.
pub fn predict_own(
    p: &Parser,
    world: &Collision,
    solids: &Solids,
    moves: &PendingMoves,
    waterjump: &mut WaterJumps,
) -> PmoveState {
    let mut s = pmove_state(p, &p.players[own_slot(p)]);
    let Some((answered, later)) = moves.cmds.split_first() else {
        return s;
    };
    let mut sequence = moves.sequence.wrapping_sub(later.len() as i32);
    if p.zext() & ZEXT_PM_TYPE == 0 {
        s.jump_held = answered.cmd.buttons & 2 != 0;
    }
    s.waterjumptime = waterjump[slot_of(sequence)];
    let mv = movevars(p);
    for m in later {
        let cmd = pmove_cmd(&m.cmd, m.msec);
        player_move(world, &solids.ents, &mv, &cmd, &mut s);
        sequence = sequence.wrapping_add(1);
        waterjump[slot_of(sequence)] = s.waterjumptime;
    }
    s
}

/// `MSG_WriteDeltaUsercmd`: what changed since the command before.
pub fn write_delta_usercmd(w: &mut Writer, from: &Usercmd, to: &Usercmd, msec: u8) {
    let angle = |a: f32| ((a * 65536.0 / 360.0) as i32 & 65535) as u16;
    let changed = [
        to.angles[0] != from.angles[0],
        to.angles[2] != from.angles[2],
        to.forward != from.forward,
        to.side != from.side,
        to.up != from.up,
        to.buttons != from.buttons,
        to.impulse != from.impulse,
        to.angles[1] != from.angles[1],
    ];
    w.bytes
        .push((0..8).fold(0, |bits, i| bits | u8::from(changed[i]) << i));
    for (is, value) in [
        (changed[0], angle(to.angles[0])),
        (changed[7], angle(to.angles[1])),
        (changed[1], angle(to.angles[2])),
        (changed[2], to.forward.cast_unsigned()),
        (changed[3], to.side.cast_unsigned()),
        (changed[4], to.up.cast_unsigned()),
    ] {
        if is {
            w.bytes.extend(value.to_le_bytes());
        }
    }
    if changed[5] {
        w.bytes.push(to.buttons);
    }
    if changed[6] {
        w.bytes.push(to.impulse);
    }
    w.bytes.push(msec);
}

/// `sv_safestrafe` and `cl_safestrafe`: a strafe starts only after `least` commands without one, as ezquakesv counts them
/// (`SV_ApplySafestrafe`). The server cuts the others; cutting them here too keeps the prediction right.
#[derive(Clone, Copy, Debug, Default)]
pub struct SafeStrafe {
    still: i32, // commands without a strafe since the last one
    dir: i16,   // the side it went to, 0 once stopped
}

impl SafeStrafe {
    pub fn next(&mut self, side: i16, least: i32) -> i16 {
        let to = side.signum();
        if to != 0 && (least <= 0 || to == self.dir || (self.dir == 0 && self.still >= least)) {
            self.dir = to;
            return side;
        }
        if self.dir != 0 {
            self.still = 0;
        }
        self.dir = 0;
        self.still = self.still.saturating_add(1);
        0
    }
}
