//! Memory of the card in large blocks. Asking the driver once for each texture took most of a map's loading. Nothing of a
//! block is given back until the last of it goes, so what lives together belongs together ([`Life`]).
#![allow(unsafe_code)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Error, Named, Result, vk};

/// How long something lives: what shares a life shares memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Life {
    /// Memory of its own: the pictures drawn into, and what has the size of the window.
    Own,
    /// Goes with the map.
    Map,
    /// Models and pictures that the next map may still use.
    Long,
    /// On its way to the card.
    Passing,
}

// The first block is small and each one after it four times the last: the driver clears what it gives, 64 MB took 13 to
// 46 ms, and a map of Quake needs less than 10.
const BLOCK: u64 = 64 << 20;
const FIRST_BLOCK: u64 = 8 << 20;
const SPARE_TIME: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub(crate) struct Block {
    pub raw: vk::DeviceMemory,
    map: *mut u8, // null when the processor cannot see it
    size: u64,
    kind: u32,
}

// SAFETY: the pointer is the mapping of `raw`, valid in every thread until `raw` is freed; who writes where is decided by
// `HostBuffer`, which has its part of the block for itself.
unsafe impl Send for Block {}
// SAFETY: as above; nothing of a Block changes after it was made.
unsafe impl Sync for Block {}

/// A part of a block.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub block: Arc<Block>,
    pub at: u64,
}

impl Place {
    /// Where the processor sees it.
    pub fn map(&self) -> Option<*mut u8> {
        // SAFETY: `at` is inside the block (see `Memory::place`), so the sum stays inside the mapping.
        (!self.block.map.is_null()).then(|| unsafe { self.block.map.add(self.at as usize) })
    }
}

struct Open {
    block: Arc<Block>,
    used: u64,
}

pub(crate) struct Memory {
    kinds: Vec<vk::MemoryPropertyFlags>,
    open: HashMap<(u32, Life, bool), Open>,
    /// What a map no longer uses waits for the next one: the driver takes 2 to 9 ms for each block. What nobody took 2 s
    /// later goes back, one a frame.
    spare: Vec<Block>,
    placed: Instant,
}

/// What is asked for.
pub(crate) struct Ask {
    pub need: vk::MemoryRequirements,
    pub want: vk::MemoryPropertyFlags,
    /// Better with these, if there is such a memory.
    pub better: vk::MemoryPropertyFlags,
    pub life: Life,
    /// Buffers and images have blocks apart, so `bufferImageGranularity` never matters.
    pub image: bool,
}

impl Memory {
    pub fn new(properties: &vk::PhysicalDeviceMemoryProperties) -> Self {
        Self {
            kinds: properties
                .memory_types_as_slice()
                .iter()
                .map(|t| t.property_flags)
                .collect(),
            open: HashMap::new(),
            spare: Vec::new(),
            placed: Instant::now(),
        }
    }

    fn kind(&self, bits: u32, want: vk::MemoryPropertyFlags) -> Option<u32> {
        (0..self.kinds.len() as u32)
            .find(|i| bits & 1 << i != 0 && self.kinds[*i as usize].contains(want))
    }

    pub fn place(&mut self, device: &ash::Device, ask: &Ask) -> Result<Place> {
        let bits = ask.need.memory_type_bits;
        let kind = self
            .kind(bits, ask.want | ask.better)
            .or_else(|| self.kind(bits, ask.want))
            .ok_or(Error::Invalid("no memory of this kind"))?;
        let mapped = ask.want.contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
        let size = ask.need.size;
        if ask.life == Life::Own {
            let block = Arc::new(self.allocate(device, size, kind, mapped)?);
            return Ok(Place { block, at: 0 });
        }
        if size > BLOCK / 2 {
            // a block of its own, which the next map may still use again
            let block = Arc::new(self.take_or_allocate(device, size, size, kind, mapped)?);
            return Ok(Place { block, at: 0 });
        }
        let key = (kind, ask.life, ask.image);
        let mut next = FIRST_BLOCK;
        if let Some(open) = self.open.get_mut(&key) {
            let at = open.used.next_multiple_of(ask.need.alignment.max(1));
            if at + size <= open.block.size {
                open.used = at + size;
                return Ok(Place {
                    block: open.block.clone(),
                    at,
                });
            }
            next = open.block.size.saturating_mul(4);
        }
        let grown = next.min(BLOCK).max(size);
        // little is left: its own size may still fit
        let block = match self.take_or_allocate(device, size, grown, kind, mapped) {
            Err(_) => self.allocate(device, size, kind, mapped)?,
            got => got?,
        };
        let block = Arc::new(block);
        if let Some(Open { block, .. }) = self.open.insert(
            key,
            Open {
                block: block.clone(),
                used: size,
            },
        ) {
            self.give_back(block);
        }
        Ok(Place { block, at: 0 })
    }

    fn take_or_allocate(
        &mut self,
        device: &ash::Device,
        least: u64,
        size: u64,
        kind: u32,
        mapped: bool,
    ) -> Result<Block> {
        self.placed = Instant::now();
        let most = BLOCK.max(least.saturating_mul(2));
        let fits = |b: &Block| {
            b.kind == kind && b.map.is_null() != mapped && (least..=most).contains(&b.size)
        };
        if let Some(i) = self.spare.iter().position(fits) {
            return Ok(self.spare.swap_remove(i));
        }
        self.allocate(device, size, kind, mapped)
    }

    fn allocate(
        &mut self,
        device: &ash::Device,
        size: u64,
        kind: u32,
        mapped: bool,
    ) -> Result<Block> {
        let info = vk::MemoryAllocateInfo::default()
            .allocation_size(size)
            .memory_type_index(kind);
        // SAFETY: the kind is one of the card's; what comes back is freed once, by `free`.
        let raw = match unsafe { device.allocate_memory(&info, None) } {
            Err(_) if !self.spare.is_empty() => {
                // a full card: what waits for the next map goes first
                for block in self.spare.drain(..) {
                    free(device, &block);
                }
                // SAFETY: as above.
                unsafe { device.allocate_memory(&info, None) }
            }
            got => got,
        }
        .named("vkAllocateMemory")?;
        let mut block = Block {
            raw,
            map: std::ptr::null_mut(),
            size,
            kind,
        };
        if mapped {
            // SAFETY: fresh, host visible memory, mapped whole and once; unmapped by freeing it.
            let got =
                unsafe { device.map_memory(raw, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty()) };
            match got.named("vkMapMemory") {
                Ok(map) => block.map = map.cast(),
                Err(e) => {
                    free(device, &block);
                    return Err(e);
                }
            }
        }
        Ok(block)
    }

    /// One user of the block less. The caller has destroyed the buffer or image in it.
    pub fn give_back(&mut self, block: Arc<Block>) {
        if let Some(block) = Arc::into_inner(block) {
            self.spare.push(block);
        }
    }

    /// Memory that nobody shares: to the driver at once.
    pub fn free_now(&mut self, device: &ash::Device, block: Arc<Block>) {
        if let Some(block) = Arc::into_inner(block) {
            free(device, &block);
        }
    }

    /// Nothing new goes into the blocks of this life: each is free once what is in it has gone.
    pub fn close(&mut self, life: Life) {
        let done: Vec<_> = self.open.extract_if(|k, _| k.1 == life).collect();
        for (_, open) in done {
            self.give_back(open.block);
        }
    }

    /// Once a frame: one block that nobody took goes back to the driver.
    pub fn tidy(&mut self, device: &ash::Device) {
        if self.placed.elapsed() >= SPARE_TIME
            && let Some(block) = self.spare.pop()
        {
            free(device, &block);
        }
    }

    /// The device goes: everything that used the memory has been destroyed.
    pub fn free_all(&mut self, device: &ash::Device) {
        for life in [Life::Map, Life::Long, Life::Passing] {
            self.close(life);
        }
        for block in self.spare.drain(..) {
            free(device, &block);
        }
    }
}

fn free(device: &ash::Device, block: &Block) {
    // SAFETY: the callers own the block and drop it after this; the buffers and images in it were destroyed before, once
    // the card was done with them (see `device::Life`).
    unsafe { device.free_memory(block.raw, None) }
}
