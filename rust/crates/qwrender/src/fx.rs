//! The pieces of the effects on the GPU: a ring that they are written to once. The shader moves them by the clock, until they
//! have lived their time.

use ash::vk;
use qwcore::client::effects::Piece;

use crate::Error;
use crate::gpu::{Buffer, Gpu, Store};
use crate::pipeline::piece_bytes;
use crate::target::FRAMES;

/// How many there may be at once.
const MOST: usize = 32768;

/// `PC` of `fx.vert`, after the matrix.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Seen {
    pub right: [f32; 3],
    pub clock: f32,
    pub up: [f32; 3],
    /// The eye is under water.
    pub wet: f32,
    pub eye: [f32; 3],
    /// From the depth of the picture to a distance.
    pub depth: [f32; 2],
    /// How much brighter the hot parts are, for the bloom.
    pub boost: f32,
    /// Half of one, a unit away.
    pub pixel: f32,
    /// How much light the surface of the water lets by.
    pub through: f32,
}

impl Seen {
    pub fn bytes(&self, matrix: &[f32; 16]) -> Vec<u8> {
        let [r, u, e] = [self.right, self.up, self.eye];
        let rest = [
            [r[0], r[1], r[2], self.clock],
            [u[0], u[1], u[2], self.wet],
            [e[0], e[1], e[2], self.depth[0]],
            [self.depth[1], self.boost, self.pixel, self.through],
        ];
        let all = matrix.iter().chain(rest.iter().flatten());
        all.flat_map(|v| v.to_ne_bytes()).collect()
    }
}

#[derive(Default)]
pub(crate) struct Ring {
    buffer: Option<Buffer>,
    /// When each dies.
    dies: Vec<f32>,
    /// The next one to write and the oldest that may live, counted from the first ever.
    head: u64,
    tail: u64,
    /// The oldest that each frame on its way still draws.
    drawn: [u64; FRAMES],
    clock: f32,
}

impl Ring {
    /// Those that begin now, on their clock. `clear`: the ones that are there go first, as the clock is another.
    pub fn add(
        &mut self,
        gpu: &Gpu,
        store: &mut Store,
        pieces: &[Piece],
        clock: f32,
        clear: bool,
    ) -> Result<(), Error> {
        self.clock = clock;
        if clear {
            self.tail = self.head;
        }
        let place = |n: u64| (n % MOST as u64) as usize;
        while self.tail < self.head && self.dies[place(self.tail)] <= clock {
            self.tail += 1;
        }
        if pieces.is_empty() {
            return Ok(());
        }
        let buffer = match self.buffer {
            Some(buffer) => buffer,
            None => {
                let usage = vk::BufferUsageFlags::VERTEX_BUFFER;
                let made = store.buffer(gpu, (MOST * size_of::<Piece>()) as u64, usage, true)?;
                self.dies = vec![0.0; MOST];
                *self.buffer.insert(made)
            }
        };
        let held = self.drawn.iter().fold(self.tail, |a, &b| a.min(b));
        let room = MOST - (self.head - held) as usize;
        let mut new = &pieces[..pieces.len().min(room)];
        while !new.is_empty() {
            let at = place(self.head);
            let (part, rest) = new.split_at(new.len().min(MOST - at));
            // no frame on its way draws these places: `held` is the oldest of theirs
            buffer.write((at * size_of::<Piece>()) as u64, piece_bytes(part));
            for (dies, p) in self.dies[at..].iter_mut().zip(part) {
                *dies = p.born + p.life;
            }
            self.head += part.len() as u64;
            new = rest;
        }
        Ok(())
    }

    /// A frame begins: what it draws must stay until it is over.
    pub fn hold(&mut self, which: usize) {
        self.drawn[which] = self.tail;
    }

    pub fn is_empty(&self) -> bool {
        self.head == self.tail
    }

    pub fn clock(&self) -> f32 {
        self.clock
    }

    pub fn buffer(&self) -> Option<Buffer> {
        self.buffer
    }

    /// The first and the count of each part to draw: the ring may go around.
    pub fn parts(&self) -> [(u32, u32); 2] {
        let first = (self.tail % MOST as u64) as u32;
        let count = (self.head - self.tail) as u32;
        let part = count.min(MOST as u32 - first);
        [(first, part), (0, count - part)]
    }
}
