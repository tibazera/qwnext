//! The game of a QTV: the records of an MVD that are still coming. The player stays some seconds behind the last one, so that
//! a slow moment of the network does not stop the picture.

use super::{DemoPlayer, Error, Format, MvdRecord, Result, mvd_record};
use crate::net::qtv::{self, Stream};

/// Played bytes are thrown away once there are so many.
const PLAYED: usize = 1024 * 1024;
/// What may wait to be played.
const MAX_WAITING: usize = 64 * 1024 * 1024;

pub(super) struct Live {
    pub stream: Option<Stream>,
    /// Seconds that are kept in hand.
    buffer: f64,
    /// Up to where there are whole records, and the time of the last one.
    pub tail: usize,
    tail_time: f64,
    /// Waits until the buffer is full.
    filling: bool,
}

impl Live {
    pub fn new(stream: Option<Stream>, buffer: f64) -> Live {
        Live {
            stream,
            buffer,
            tail: 0,
            tail_time: 0.0,
            filling: true,
        }
    }
}

impl DemoPlayer {
    /// Plays what comes. `buffer`: seconds behind it.
    pub fn live(stream: Stream, buffer: f64) -> DemoPlayer {
        DemoPlayer::live_of(Some(stream), buffer)
    }

    pub(super) fn live_of(stream: Option<Stream>, buffer: f64) -> DemoPlayer {
        let mut player = DemoPlayer::new(Format::Mvd, Vec::new(), super::Layout::Usual);
        let buffer = if buffer.is_finite() { buffer } else { 1.0 };
        player.live = Some(Live::new(stream, buffer.clamp(0.5, 10.0)));
        player.heard.live = true;
        player
    }

    /// A game that is going on: there is no jump and no other speed.
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// Where a live game comes from.
    pub fn address(&self) -> Option<&qtv::Address> {
        Some(self.live.as_ref()?.stream.as_ref()?.address())
    }

    /// The picture waits for the network.
    pub fn is_filling(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.filling)
    }

    /// Seconds that came and were not played.
    pub fn ahead(&self) -> f64 {
        self.live.as_ref().map_or(0.0, |l| l.tail_time - self.clock)
    }

    /// A line of us for those who watch (`say`), or for the players too (`say_game`).
    pub fn say(&self, command: &str, text: &str) {
        let stream = self.live.as_ref().and_then(|l| l.stream.as_ref());
        if let Some(stream) = stream {
            let text = text.replace(['"', '\n', '\r', '\0'], "'");
            let line = crate::client::script::to_bytes(&format!("{command} \"{text}\""));
            stream.tell(&line);
        }
    }

    /// Takes what came, moves the clock and plays what is due. The error of the stream comes when all was played.
    pub(super) fn advance_live(&mut self, dt: f64) -> Result<()> {
        let stream = self.live.as_ref().and_then(|l| l.stream.as_ref());
        let ended = stream.and_then(|s| s.take(&mut self.data));
        self.play_live(dt, ended)
    }

    pub(super) fn play_live(&mut self, dt: f64, ended: Option<qtv::Error>) -> Result<()> {
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        if self.at > PLAYED {
            self.data.drain(..self.at);
            live.tail -= self.at;
            self.at = 0;
        }
        while let Some(MvdRecord { next, .. }) =
            mvd_record(&self.data, live.tail).map_err(|_| Error::NotAGame)?
        {
            live.tail_time += f64::from(self.data[live.tail]) * 0.001;
            live.tail = next;
        }
        if self.data.len() - self.at > MAX_WAITING {
            return Err(Error::Qtv(qtv::Error::TooMuch));
        }
        if let Some(why) = &ended
            && self.at >= live.tail
        {
            return Err(Error::Qtv(why.clone()));
        }
        if !self.paused {
            let off = live.tail_time - self.clock - live.buffer;
            if !live.filling || off >= 0.0 || ended.is_some() {
                live.filling = false;
                // the two clocks drift apart, and a pause leaves a pile: nobody notices 5%
                let pace = match off {
                    _ if ended.is_some() => 1.0,
                    5.0.. => 4.0,
                    _ => 1.0 + (off * 0.1).clamp(-0.05, 0.05),
                };
                self.clock += dt * pace;
            }
            if self.clock >= live.tail_time {
                self.clock = live.tail_time;
                // with nothing that came yet it was not begun
                live.filling = ended.is_none();
            }
        }
        self.read_mvd()
    }

    /// Where the records that can be played end.
    pub(super) fn end(&self) -> usize {
        self.live.as_ref().map_or(self.data.len(), |l| l.tail)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{mvd, mvd_put, print, start};
    use super::*;

    fn feed(d: &mut DemoPlayer, bytes: &[u8]) {
        d.data.extend(bytes);
    }

    #[test]
    fn plays_behind_what_comes() {
        let file = mvd();
        let mut d = DemoPlayer::live_of(None, 1.0);
        assert!(d.is_live() && d.is_filling());
        let mut sent = 0;
        let mut most = 0.0_f64;
        // 10 s of the game come in 9 s, in pieces that cut the records
        for step in 0..=900 {
            let upto = file.len() * step / 900;
            feed(&mut d, &file[sent..upto]);
            sent = upto;
            d.play_live(0.01, None).unwrap();
            most = most.max(d.ahead());
        }
        assert!((1.0..2.5).contains(&most), "{most}");
        assert!(d.is_active() && !d.is_finished());
        let time = d.time();
        assert!((7.9..9.6).contains(&time), "{time}");
        // it dries out and waits, and then the end is told once all was played
        for _ in 0..300 {
            d.play_live(0.01, None).unwrap();
        }
        assert!(d.is_filling() && !d.is_finished());
        assert_eq!(d.parser().player_stats[0][0], 100);
        let end = d.play_live(0.01, Some(qtv::Error::Closed));
        assert!(matches!(end, Err(Error::Qtv(qtv::Error::Closed))));
    }

    #[test]
    fn the_rest_is_played_before_the_end_is_told() {
        let mut d = DemoPlayer::live_of(None, 5.0);
        feed(&mut d, &mvd());
        let mut steps = 0;
        while d.play_live(0.1, Some(qtv::Error::Silent)).is_ok() {
            steps += 1;
            assert!(steps < 200);
        }
        assert!(steps >= 99, "{steps}");
        assert_eq!(d.parser().player_stats[0][0], 100);
    }

    #[test]
    fn a_new_map_goes_on() {
        let mut d = DemoPlayer::live_of(None, 0.5);
        let mut file = mvd();
        mvd_put(&mut file, 0, 6, None, b"\x02EndOfDemo\0");
        mvd_put(&mut file, 10, 6, None, &start(true));
        mvd_put(&mut file, 0, 6, None, &print("new\n"));
        file.extend([255, 2, 0, 0, 0, 0, 0, 0, 0, 0].repeat(4));
        feed(&mut d, &file);
        for _ in 0..200 {
            d.play_live(0.1, None).unwrap();
        }
        assert_eq!((d.maps(), d.is_finished()), (2, false));
        assert!(d.take_prints().iter().any(|p| p.text == "new"));
    }

    #[test]
    fn hostile_streams() {
        let mut d = DemoPlayer::live_of(None, f64::NAN);
        feed(&mut d, &[0, 7, 0, 0, 0, 0]);
        assert!(matches!(d.play_live(0.1, None), Err(Error::NotAGame)));
        let mut d = DemoPlayer::live_of(None, 1.0);
        feed(&mut d, &[0, 6, 255, 255, 255, 255]);
        assert!(matches!(d.play_live(0.1, None), Err(Error::NotAGame)));
        // damaged anywhere: an error or nothing, and never a panic
        let file = mvd();
        let mut dice = 7_u32;
        let mut roll = |most: usize| {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (dice >> 8) as usize % most
        };
        for _ in 0..300 {
            let mut bad = file.clone();
            for _ in 0..3 {
                let at = roll(bad.len());
                bad[at] = roll(256) as u8;
            }
            let mut d = DemoPlayer::live_of(None, 0.5);
            for piece in bad.chunks(1 + roll(3000)) {
                feed(&mut d, piece);
                if d.play_live(0.3, None).is_err() {
                    break;
                }
            }
        }
    }

    #[test]
    fn what_was_played_is_thrown_away() {
        let mut d = DemoPlayer::live_of(None, 0.5);
        let mut record = Vec::new();
        mvd_put(&mut record, 50, 6, None, &[1; 60_000]);
        feed(&mut d, &mvd());
        for _ in 0..200 {
            feed(&mut d, &record);
            d.play_live(0.3, None).unwrap();
        }
        assert!(d.data.len() < 4 * PLAYED, "{}", d.data.len());
    }
}
