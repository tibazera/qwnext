//! Packet history and the two r_netgraph layouts.
use super::{Draw, Overlay, Vertex};
use std::collections::VecDeque;

#[derive(Default)]
struct Flow {
    since: Option<f64>,
    count: [i32; 2],
    last: [i32; 2],
}
impl Flow {
    fn add(&mut self, bytes: i32, now: f64) {
        if self.since.is_none_or(|t| now - t >= 1.) {
            self.last = if self.since.is_some_and(|t| now - t < 2.) {
                self.count
            } else {
                [0; 2]
            };
            self.count = [0; 2];
            self.since = Some(now);
        }
        self.count[0] = self.count[0].wrapping_add(1);
        self.count[1] = self.count[1].wrapping_add(bytes);
    }
    fn read(&self, now: f64) -> [f32; 2] {
        if self.since.is_some_and(|t| now - t < 2.5) {
            self.last.map(|x| x as f32)
        } else {
            [0.; 2]
        }
    }
}
enum Sample {
    Answer(f32, f32),
    Skipped,
    Choked,
}
#[derive(Default)]
pub struct Trace {
    ring: VecDeque<(f64, Sample)>,
    last: f64,
    incoming: Flow,
    outgoing: Flow,
}
#[derive(Default, Debug)]
pub struct Summary {
    pub ping: f32,
    pub least: f32,
    pub most: f32,
    pub jitter: f32,
    pub worst_gap: f32,
    pub silence: f32,
    pub skipped: f32,
    pub choked: f32,
    pub incoming: [f32; 2],
    pub outgoing: [f32; 2],
}
#[derive(Default)]
pub struct Extra {
    pub fps: f32,
    pub worst_frame: f32,
    pub send_wait: f32,
    pub server_loss: i32,
}
impl Trace {
    pub fn came(&mut self, ping: f32, bytes: i32, skipped: i32, choked: i32, now: f64) {
        for k in 0..skipped.clamp(0, 32) {
            self.ring.push_front((
                now,
                if k < choked {
                    Sample::Choked
                } else {
                    Sample::Skipped
                },
            ));
        }
        let gap = if self.last > 0. {
            ((now - self.last) * 1000.) as f32
        } else {
            0.
        };
        self.ring.push_front((now, Sample::Answer(ping, gap)));
        self.ring.truncate(256);
        self.last = now;
        self.incoming.add(bytes, now);
    }
    pub fn sent(&mut self, bytes: i32, now: f64) {
        self.outgoing.add(bytes, now)
    }
    pub fn summary(&self, now: f64) -> Summary {
        let mut s = Summary {
            incoming: self.incoming.read(now),
            outgoing: self.outgoing.read(now),
            ..Summary::default()
        };
        let (mut sum, mut moved, mut before) = (0_f64, 0_f64, 0_f32);
        let (mut answers, mut all) = (0, 0);
        for (at, p) in &self.ring {
            if now - at >= 2. {
                break;
            }
            all += 1;
            match *p {
                Sample::Skipped => s.skipped += 1.,
                Sample::Choked => s.choked += 1.,
                Sample::Answer(ping, gap) => {
                    s.least = if answers > 0 { s.least.min(ping) } else { ping };
                    s.most = s.most.max(ping);
                    s.worst_gap = s.worst_gap.max(gap);
                    if answers > 0 {
                        moved += f64::from((ping - before).abs())
                    }
                    before = ping;
                    sum += f64::from(ping);
                    answers += 1;
                }
            }
        }
        if answers > 0 {
            s.ping = (sum / f64::from(answers)) as f32
        }
        if answers > 1 {
            s.jitter = (moved / f64::from(answers - 1)) as f32
        }
        if all > 0 {
            s.skipped = 100. * s.skipped / all as f32;
            s.choked = 100. * s.choked / all as f32;
        }
        if self.last > 0. {
            s.silence = ((now - self.last) * 1000.) as f32
        }
        s
    }
}

type Color = [u8; 4];
const TEXT: Color = [244, 246, 250, 255];
const DIM: Color = [164, 172, 184, 255];
const GOOD: Color = [102, 221, 136, 255];
const WARN: Color = [255, 190, 80, 255];
const BAD: Color = [255, 96, 80, 255];
impl Summary {
    fn verdict(&self) -> (&'static str, Color) {
        if self.silence > 250. {
            ("The server went silent", BAD)
        } else if self.choked >= 2. {
            ("Packets held back: raise the rate", WARN)
        } else if self.skipped >= 3. {
            ("Packets skipped on the way", BAD)
        } else if self.jitter >= 4. || self.worst_gap >= 60. {
            ("The ping swings", WARN)
        } else if self.ping >= 100. {
            ("Far server", WARN)
        } else {
            ("Good connection", GOOD)
        }
    }
}

pub trait Font {
    fn line_height(&self) -> f32;
    fn width(&self, text: &str) -> f32;
    fn draw(&self, out: &mut Overlay, x: f32, y: f32, text: &str, color: Color);
}
pub struct Graph {
    pub mode: i32,
    pub corner: i32,
    pub scale: f32,
    pub width: u32,
    pub height: u32,
}
impl Graph {
    pub fn draw(
        &self,
        out: &mut Overlay,
        font: &impl Font,
        trace: &Trace,
        now: f64,
        extra: &Extra,
        t: impl Fn(&str) -> String,
    ) {
        let s = trace.summary(now);
        let scale = self.scale;
        let line = font.line_height() + 2. * scale;
        let pad = 10. * scale;
        let bar = (2. * scale).round().max(1.);
        let w = bar * 150. + 2. * pad;
        let graph = 46. * scale;
        let (say, mark) = s.verdict();
        let rate = |limit: f32, bad: f32, v: f32| {
            if v >= bad {
                BAD
            } else if v >= limit {
                WARN
            } else {
                TEXT
            }
        };
        let mut rows = vec![];
        if self.mode >= 2 {
            let flow = |[p, b]: [f32; 2]| format!("{p:.0}/s  {:.1} KB/s", b / 1024.);
            rows = vec![
                (
                    "Ping",
                    format!("{:.1} ms  ({:.0} - {:.0})", s.ping, s.least, s.most),
                    rate(60., 100., s.ping),
                ),
                (
                    "Ping change",
                    format!("{:.1} ms", s.jitter),
                    rate(2., 4., s.jitter),
                ),
                (
                    "Longest wait",
                    format!("{:.0} ms", s.worst_gap),
                    rate(35., 60., s.worst_gap),
                ),
                (
                    "Skipped / held back",
                    format!("{:.1}% / {:.1}%", s.skipped, s.choked),
                    rate(1., 3., s.skipped.max(s.choked)),
                ),
                (
                    "Loss counted by the server",
                    format!("{}%", extra.server_loss),
                    rate(1., 3., extra.server_loss as f32),
                ),
                ("Received", flow(s.incoming), TEXT),
                (
                    "Sent",
                    flow(s.outgoing),
                    if s.outgoing[0] > 0. && s.outgoing[0] < 70. {
                        BAD
                    } else {
                        TEXT
                    },
                ),
                (
                    "Your moves leave late by",
                    format!("{:.2} ms", extra.send_wait),
                    rate(2., 5., extra.send_wait),
                ),
                (
                    "Frame, mean / worst",
                    format!(
                        "{:.2} / {:.1} ms",
                        if extra.fps > 0. {
                            1000. / extra.fps
                        } else {
                            0.
                        },
                        extra.worst_frame
                    ),
                    rate(5., 14., extra.worst_frame),
                ),
            ];
        }
        let h = pad * 2. + graph + line * (1. + rows.len() as f32);
        let margin = 12. * scale;
        let x = if self.corner & 1 != 0 {
            margin
        } else {
            self.width as f32 - w - margin
        };
        let y = if self.corner & 2 != 0 {
            90. * scale
        } else {
            self.height as f32 - h - 110. * scale
        };
        let first = out.indices.len() as u32;
        let mut rect = |x: f32, y: f32, w: f32, h: f32, mut c: Color| {
            let base = out.vertices.len() as u32;
            for k in 0..3 {
                c[k] = (u16::from(c[k]) * u16::from(c[3]) / 255) as u8
            }
            for pos in [[x, y], [x + w, y], [x, y + h], [x + w, y + h]] {
                out.vertices.push(Vertex {
                    pos,
                    color: c,
                    ..Vertex::default()
                });
            }
            out.indices
                .extend([0, 1, 2, 2, 1, 3].map(|i| base.wrapping_add(i)));
        };
        rect(x, y, w, h, [8, 10, 14, 205]);
        rect(x, y, 3. * scale, h, mark);
        let top = (s.most * 1.25).max(30.);
        let floor = y + pad + graph;
        rect(
            x + pad,
            floor,
            bar * 150.,
            scale.max(1.),
            [255, 255, 255, 50],
        );
        for (k, (_, sample)) in trace.ring.iter().take(150).enumerate() {
            let at = x + pad + bar * (149 - k) as f32;
            match *sample {
                Sample::Answer(ping, gap) => {
                    let tall = bar.max(graph * (ping / top).min(1.));
                    rect(
                        at,
                        floor - tall,
                        bar,
                        tall,
                        if ping > s.ping + 15. || gap > 40. {
                            WARN
                        } else {
                            [86, 170, 230, 255]
                        },
                    )
                }
                Sample::Choked => rect(at, y + pad, bar, graph, WARN),
                Sample::Skipped => rect(at, y + pad, bar, graph, BAD),
            }
        }
        out.draws.push(Draw {
            first,
            count: (out.indices.len() as u32).wrapping_sub(first),
            ..Draw::default()
        });
        let mut row = floor + 4. * scale;
        font.draw(out, (x + pad).round(), row.round(), &t(say), mark);
        if self.mode < 2 && (s.silence > 250. || s.choked < 2.) {
            let ping = format!("{:.0} ms", s.ping);
            font.draw(
                out,
                (x + w - pad - font.width(&ping)).round(),
                row.round(),
                &ping,
                TEXT,
            );
        }
        for (label, value, color) in rows {
            row += line;
            font.draw(out, (x + pad).round(), row.round(), &t(label), DIM);
            font.draw(
                out,
                (x + w - pad - font.width(&value)).round(),
                row.round(),
                &value,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trace_and_priority() {
        let mut t = Trace::default();
        t.came(20., 100, 2, 1, 1.);
        t.came(30., 120, 0, 0, 1.01);
        let s = t.summary(1.1);
        assert_eq!(
            (s.ping, s.jitter, s.skipped, s.choked),
            (25., 10., 25., 25.)
        );
        assert_eq!(s.verdict().1, WARN);
        assert_eq!(t.summary(1.3).verdict().1, BAD);
        assert_eq!(t.summary(3.1).ping, 0.);
        for _ in 0..10 {
            t.came(0., 100, 100, 0, 5.)
        }
        assert_eq!(t.ring.len(), 256);
    }
}
