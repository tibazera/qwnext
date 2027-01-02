//! QuakeWorld client-side netchan: sequencing, single reliable message in flight, and `qport`
//! matching `src/net/netchan.cpp`.

use crate::proto::Writer;

/// Client-side QuakeWorld network channel.
#[derive(Clone, Debug)]
pub struct Netchan {
    qport: u16,
    outgoing_sequence: i32,
    incoming_sequence: i32,
    incoming_acknowledged: i32,
    incoming_reliable_acknowledged: i32,
    incoming_reliable_sequence: i32,
    reliable_sequence: i32,
    last_reliable_sequence: i32,
    dropped: i32,
    reliable_buf: Vec<u8>,
    pending: Vec<Vec<u8>>,
}

impl Netchan {
    pub const MAX_MSG_LEN: usize = 1450;

    pub fn new(qport: u16) -> Self {
        Self {
            qport,
            outgoing_sequence: 1,
            incoming_sequence: 0,
            incoming_acknowledged: 0,
            incoming_reliable_acknowledged: 0,
            incoming_reliable_sequence: 0,
            reliable_sequence: 0,
            last_reliable_sequence: 0,
            dropped: 0,
            reliable_buf: Vec::new(),
            pending: Vec::new(),
        }
    }

    /// Queues one whole reliable command. Commands are never split across packets.
    /// Returns `false` if empty or larger than [`Self::MAX_MSG_LEN`].
    pub fn queue_reliable(&mut self, command: &[u8]) -> bool {
        if command.is_empty() || command.len() > Self::MAX_MSG_LEN {
            return false;
        }
        self.pending.push(command.to_vec());
        true
    }

    /// Builds one outgoing packet. `unreliable` is appended if it fits.
    pub fn transmit(&mut self, unreliable: &[u8]) -> Vec<u8> {
        self.packet(unreliable, Some(self.qport))
    }

    /// Server packets have no qport and answer the sequence of the client command.
    pub fn reply(&mut self, unreliable: &[u8]) -> Vec<u8> {
        self.packet(unreliable, None)
    }
    fn packet(&mut self, unreliable: &[u8], qport: Option<u16>) -> Vec<u8> {
        let mut send_reliable = self.incoming_acknowledged > self.last_reliable_sequence
            && self.incoming_reliable_acknowledged != self.reliable_sequence;

        if self.reliable_buf.is_empty() && !self.pending.is_empty() {
            let mut used = 0usize;
            while used < self.pending.len()
                && self.reliable_buf.len() + self.pending[used].len() <= Self::MAX_MSG_LEN
            {
                self.reliable_buf.extend_from_slice(&self.pending[used]);
                used += 1;
            }
            self.pending.drain(0..used);
            self.reliable_sequence ^= 1;
            send_reliable = true;
        }

        let mut w = Writer::default();
        let seq = (self.outgoing_sequence as u32) | if send_reliable { 0x8000_0000 } else { 0 };
        let ack =
            (self.incoming_sequence as u32) | ((self.incoming_reliable_sequence as u32) << 31);
        w.s32(seq as i32);
        w.s32(ack as i32);
        if let Some(port) = qport {
            w.s16(port as i16)
        }
        self.outgoing_sequence = self.outgoing_sequence.wrapping_add(1);

        if send_reliable {
            w.bytes.extend_from_slice(&self.reliable_buf);
            self.last_reliable_sequence = self.outgoing_sequence;
        }
        if w.bytes.len() + unreliable.len()
            <= Self::MAX_MSG_LEN + if qport.is_some() { 10 } else { 8 }
        {
            w.bytes.extend_from_slice(unreliable);
        }
        w.bytes
    }

    /// Validates an incoming in-band packet header. Returns `None` for duplicates or out-of-order
    /// packets (which must be dropped). Returns `Some(payload_offset)` (`8`) on acceptance.
    pub fn process(&mut self, pkt: &[u8]) -> Option<usize> {
        if pkt.len() < 8 {
            return None;
        }
        let seq = u32::from_le_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]);
        let ack = u32::from_le_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
        let reliable_message = (seq >> 31) != 0;
        let reliable_ack = (ack >> 31) as i32;
        let s = (seq & 0x7fff_ffff) as i32;
        let a = (ack & 0x7fff_ffff) as i32;

        if s <= self.incoming_sequence {
            return None;
        }
        self.dropped = s - (self.incoming_sequence + 1);

        if reliable_ack == self.reliable_sequence {
            self.reliable_buf.clear();
        }

        self.incoming_sequence = s;
        self.incoming_acknowledged = a;
        self.incoming_reliable_acknowledged = reliable_ack;
        if reliable_message {
            self.incoming_reliable_sequence ^= 1;
        }
        Some(8)
    }

    /// Validate the extra client header and keep server snapshots aligned after loss.
    pub fn process_client(&mut self, pkt: &[u8]) -> Option<usize> {
        if pkt.get(8..10)? != self.qport.to_le_bytes() {
            return None;
        }
        self.process(pkt)?;
        self.outgoing_sequence = self.incoming_sequence;
        Some(10)
    }

    pub fn pending_bytes(&self) -> usize {
        self.pending.iter().map(Vec::len).sum::<usize>() + self.reliable_buf.len()
    }

    pub fn outgoing_sequence(&self) -> i32 {
        self.outgoing_sequence
    }

    pub fn incoming_sequence(&self) -> i32 {
        self.incoming_sequence
    }

    pub fn incoming_acknowledged(&self) -> i32 {
        self.incoming_acknowledged
    }

    pub fn dropped(&self) -> i32 {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reliable_delivery_duplicates_and_reordering() {
        let mut nc = Netchan::new(12345);
        assert!(!nc.queue_reliable(&[]));
        assert!(!nc.queue_reliable(&[0u8; Netchan::MAX_MSG_LEN + 1]));
        assert!(nc.queue_reliable(b"cmd1"));

        let pkt1 = nc.transmit(b"u1");
        let seq1 = u32::from_le_bytes([pkt1[0], pkt1[1], pkt1[2], pkt1[3]]);
        assert_ne!(seq1 & 0x8000_0000, 0); // reliable bit set
        assert_eq!(seq1 & 0x7fff_ffff, 1);

        // Server replies with seq=5, ack=2, reliable_ack=1, reliable_message=true
        let mut reply = Vec::new();
        reply.extend_from_slice(&(5u32 | 0x8000_0000).to_le_bytes());
        reply.extend_from_slice(&(2u32 | 0x8000_0000).to_le_bytes());
        assert_eq!(nc.process(&reply), Some(8));
        assert_eq!(nc.dropped(), 4);
        assert_eq!(nc.incoming_sequence(), 5);
        assert_eq!(nc.incoming_acknowledged(), 2);

        // Duplicate and out-of-order dropped
        assert_eq!(nc.process(&reply), None);
        let mut older = Vec::new();
        older.extend_from_slice(&4u32.to_le_bytes());
        older.extend_from_slice(&2u32.to_le_bytes());
        assert_eq!(nc.process(&older), None);

        // Next transmit clears reliable bit since ack matched
        let pkt2 = nc.transmit(b"u2");
        let seq2 = u32::from_le_bytes([pkt2[0], pkt2[1], pkt2[2], pkt2[3]]);
        assert_eq!(seq2 & 0x8000_0000, 0);
        assert_eq!(seq2 & 0x7fff_ffff, 2);
    }
}
