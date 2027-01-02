//! The commands of our player on their way to the server: what is typed, what was sent, and the message that takes it.
//! Matches `setCmd`, `sendMove` and `turnSent` of `src/client/live.cpp`; the socket and the clock are not here.

use crate::client::prediction::{PendingMoves, SafeStrafe, SentMove, slot_of, write_delta_usercmd};
use crate::proto::Writer;
use crate::proto::checksum::sequence_crc;
use crate::proto::protocol::{UPDATE_BACKUP, Usercmd, clc};

#[derive(Clone, Debug)]
pub struct Commands {
    typed: Usercmd, // goes with the next send
    next_impulse: u8,
    tapped: u8, // buttons pressed since the last send
    down: u8,   // held when last typed
    sent: [Usercmd; UPDATE_BACKUP],
    sent_at: [f64; UPDATE_BACKUP],
    strafe: SafeStrafe,
    /// How long each command lasts, in ms.
    pub msec: u8,
}

impl Commands {
    pub fn new(msec: u8) -> Self {
        Self {
            typed: Usercmd::default(),
            next_impulse: 0,
            tapped: 0,
            down: 0,
            sent: [Usercmd::default(); UPDATE_BACKUP],
            sent_at: [0.0; UPDATE_BACKUP],
            strafe: SafeStrafe::default(),
            msec,
        }
    }

    /// What the player does now. A pending impulse survives until it is sent, with the newest one behind it (shoot, then
    /// hide the weapon), and so does a button pressed between two sends, even if let go; one only held till now is not
    /// sent once more, or a short release between two jumps would never reach the server.
    pub fn set(&mut self, c: Usercmd) {
        let waiting = self.typed.impulse;
        if waiting != 0 && c.impulse != 0 {
            self.next_impulse = c.impulse;
        }
        self.tapped |= c.buttons & !self.down;
        self.down = c.buttons;
        self.typed = Usercmd {
            impulse: if waiting != 0 { waiting } else { c.impulse },
            buttons: c.buttons | self.tapped,
            ..c
        };
    }

    /// The command of this sequence, and when it left.
    pub fn sent(&self, sequence: i32) -> (Usercmd, f64) {
        (
            self.sent[slot_of(sequence)],
            self.sent_at[slot_of(sequence)],
        )
    }

    /// `CL_SendCmd`: `clc_move` with the last three commands, each a delta on the one before. Before the game begins
    /// (`active`) they are empty. `least` is the server's or our own safestrafe, 0 for none; `loss` in percent.
    pub fn write_move(
        &mut self,
        w: &mut Writer,
        sequence: i32,
        active: bool,
        least: i32,
        loss: u8,
        now: f64,
    ) {
        let slot = slot_of(sequence);
        self.sent[slot] = if active {
            Usercmd {
                side: self.strafe.next(self.typed.side, least),
                ..self.typed
            }
        } else {
            self.strafe = SafeStrafe::default();
            Usercmd::default()
        };
        self.sent_at[slot] = now;
        self.typed.impulse = std::mem::take(&mut self.next_impulse);
        self.tapped = 0;

        w.bytes.push(clc::CLC_MOVE);
        let checksum = w.bytes.len();
        w.bytes.extend([0, loss.min(100)]);
        let mut before = Usercmd::default();
        for back in [2, 1, 0] {
            let cmd = self.sent[slot_of(sequence.wrapping_sub(back))];
            write_delta_usercmd(w, &before, &cmd, self.msec);
            before = cmd;
        }
        w.bytes[checksum] = sequence_crc(&w.bytes[checksum + 1..], sequence);
    }

    /// The server turned us (`svc_setangle`, lag teleport): the commands it has not answered go the new way.
    /// Returns the yaw to look at from now on.
    pub fn turned(&mut self, yaw: f32, kind: u8, acknowledged: i32, last: i32) -> f32 {
        if last.wrapping_sub(acknowledged) >= UPDATE_BACKUP as i32 {
            return yaw;
        }
        let by = yaw - self.sent[slot_of(acknowledged)].angles[1];
        let (s, c) = (by * std::f32::consts::PI / 180.0).sin_cos();
        for q in acknowledged.wrapping_add(1)..=last {
            let u = &mut self.sent[slot_of(q)];
            if kind == 2 {
                u.angles[1] = yaw;
            } else {
                let (side, forward) = (f32::from(u.side), f32::from(u.forward));
                u.side = (side * c - forward * s) as i16;
                u.forward = (side * s + forward * c) as i16;
            }
        }
        if kind == 1 {
            self.sent[slot_of(last)].angles[1] + by // how far they turned since goes along
        } else {
            yaw
        }
    }

    /// For the prediction. `last`: the newest sequence sent; `ms`: how long ago it was due; `least` as in `write_move`.
    pub fn pending(&self, acknowledged: i32, last: i32, ms: f32, least: i32) -> PendingMoves {
        let mut strafe = self.strafe;
        let first = acknowledged.max(last.saturating_sub(UPDATE_BACKUP as i32 - 2));
        PendingMoves {
            cmds: (first..=last)
                .map(|q| SentMove {
                    cmd: self.sent[slot_of(q)],
                    msec: f32::from(self.msec),
                })
                .collect(),
            held: Usercmd {
                side: strafe.next(self.typed.side, least),
                ..self.typed
            },
            msec: i32::from(self.msec),
            sequence: last,
            ms: ms.max(0.0),
        }
    }
}
