//! The last seconds of the connection, packet by packet, and what they mean: for the graph of `r_netgraph`.

use std::collections::VecDeque;

/// Over three seconds of answers.
const SIZE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Answer,
    /// Lost on the way, or two of our packets reached the server together and got one answer: nobody can tell from here.
    Skipped,
    /// The server held it back, for our rate.
    Choked,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub what: What,
    /// Milliseconds from our move to its answer.
    pub ping: f32,
    /// Since the answer before.
    pub gap: f32,
    pub at: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub ping: f32,
    pub least: f32,
    pub most: f32,
    /// How much the ping changes from one answer to the next, on average.
    pub jitter: f32,
    pub worst_gap: f32,
    pub silence: f32,
    /// Percents of the answers.
    pub skipped: f32,
    pub choked: f32,
    /// In a second: packets and bytes in, and out.
    pub came: [u32; 2],
    pub went: [u32; 2],
}

/// What passed in this second and in the one before.
#[derive(Clone, Copy, Debug, Default)]
struct Flow {
    since: Option<f64>,
    now: [u32; 2],
    last: [u32; 2],
}

impl Flow {
    fn add(&mut self, bytes: usize, now: f64) {
        let past = self.since.map_or(f64::MAX, |s| now - s);
        if past >= 1.0 {
            self.last = if past < 2.0 { self.now } else { [0; 2] };
            self.now = [0; 2];
            self.since = Some(now);
        }
        self.now[0] = self.now[0].saturating_add(1);
        self.now[1] = self.now[1].saturating_add(bytes as u32);
    }

    fn read(&self, now: f64) -> [u32; 2] {
        let fresh = self.since.is_some_and(|s| now - s < 2.5);
        if fresh { self.last } else { [0; 2] }
    }
}

#[derive(Clone, Debug, Default)]
pub struct NetTrace {
    samples: VecDeque<Sample>,
    last: Option<f64>,
    came: Flow,
    went: Flow,
}

impl NetTrace {
    fn push(&mut self, sample: Sample) {
        if self.samples.len() == SIZE {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    /// An answer. `skipped`: the numbers missing before it, of which `choked` the server says that it held back.
    pub fn came(&mut self, ping: f32, bytes: usize, skipped: i32, choked: i32, now: f64) {
        for k in 0..skipped.clamp(0, 32) {
            let what = if k < choked {
                What::Choked
            } else {
                What::Skipped
            };
            let (ping, gap) = (0.0, 0.0);
            self.push(Sample {
                what,
                ping,
                gap,
                at: now,
            });
        }
        let gap = self.last.map_or(0.0, |l| (now - l) * 1000.0) as f32;
        let what = What::Answer;
        self.push(Sample {
            what,
            ping,
            gap,
            at: now,
        });
        self.last = Some(now);
        self.came.add(bytes, now);
    }

    pub fn went(&mut self, bytes: usize, now: f64) {
        self.went.add(bytes, now);
    }

    /// The newest first.
    pub fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.samples.iter().rev()
    }

    /// Of the last two seconds.
    pub fn summary(&self, now: f64) -> Summary {
        let mut s = Summary::default();
        let (mut answers, mut skips, mut chokes) = (0_u32, 0_u32, 0_u32);
        let (mut sum, mut moved, mut before) = (0.0, 0.0, None::<f32>);
        for p in self.samples().take_while(|p| now - p.at < 2.0) {
            match p.what {
                What::Choked => chokes += 1,
                What::Skipped => skips += 1,
                What::Answer => {
                    s.least = before.map_or(p.ping, |_| s.least.min(p.ping));
                    s.most = s.most.max(p.ping);
                    s.worst_gap = s.worst_gap.max(p.gap);
                    moved += before.map_or(0.0, |b| (p.ping - b).abs());
                    before = Some(p.ping);
                    sum += p.ping;
                    answers += 1;
                }
            }
        }
        let share = |n: u32, of: u32| if of > 0 { n as f32 / of as f32 } else { 0.0 };
        if answers > 0 {
            s.ping = sum / answers as f32;
        }
        if answers > 1 {
            s.jitter = moved / (answers - 1) as f32;
        }
        let all = answers + skips + chokes;
        s.skipped = 100.0 * share(skips, all);
        s.choked = 100.0 * share(chokes, all);
        s.silence = self.last.map_or(0.0, |l| (now - l) * 1000.0) as f32;
        s.came = self.came.read(now);
        s.went = self.went.read(now);
        s
    }
}

/// The worst thing about a connection, the first that a player should look at; and whether it is one.
pub fn judge(s: &Summary) -> (&'static str, bool) {
    if s.silence > 250.0 {
        ("The server went silent", true)
    } else if s.choked >= 2.0 {
        ("Packets held back: raise the rate", true)
    } else if s.skipped >= 3.0 {
        ("Packets skipped on the way", true)
    } else if s.jitter >= 4.0 || s.worst_gap >= 60.0 {
        ("The ping swings", true)
    } else if s.ping >= 100.0 {
        ("Far server", true)
    } else {
        ("Good connection", false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wrong() {
        let mut t = NetTrace::default();
        for k in 0..100 {
            t.came(30.0, 100, 0, 0, f64::from(k) * 0.013);
            t.went(50, f64::from(k) * 0.013);
        }
        let s = t.summary(1.3);
        assert_eq!((s.ping, s.jitter, s.skipped), (30.0, 0.0, 0.0));
        assert_eq!((s.came, s.went), ([77, 7700], [77, 3850]));
        assert_eq!(judge(&s).0, "Good connection");
        assert_eq!(judge(&t.summary(2.0)).0, "The server went silent");
        t.came(30.0, 100, 9, 9, 1.31);
        assert!(judge(&t.summary(1.32)).0.starts_with("Packets held"));
        t.came(30.0, 100, i32::MAX, 0, 1.33);
        assert!(judge(&t.summary(1.34)).1);
        assert_eq!(t.samples().count(), 100 + 10 + 33);
    }
}
