//! The channel to a server: numbers the packets both ways and repeats what must arrive until it does.

use std::collections::VecDeque;

use crate::proto::msg::Writer;

/// The largest message, without the header of its packet.
pub const MAX_MESSAGE: usize = 1450;
const HEADER: usize = 10;
/// The top bit of both numbers of a header is about the reliable part.
const RELIABLE: u32 = 1 << 31;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueError {
    Empty,
    /// It can never fit in a packet.
    TooLong,
}

pub struct Netchan {
    /// Tells our packets from those of others behind the same router.
    qport: u16,
    outgoing: i32,
    incoming: i32,
    acknowledged: i32,
    /// These flip with each reliable message: ours, the server's, and ours as the server last had it.
    reliable: bool,
    their_reliable: bool,
    acknowledged_reliable: bool,
    /// The packet after the last that carried our reliable message.
    last_reliable: i32,
    dropped: i32,
    /// On its way until the server says it has it.
    sending: Vec<u8>,
    /// Whole commands: one is never split across packets.
    waiting: VecDeque<Vec<u8>>,
}

impl Netchan {
    pub fn new(qport: u16) -> Netchan {
        Netchan {
            qport,
            outgoing: 1,
            incoming: 0,
            acknowledged: 0,
            reliable: false,
            their_reliable: false,
            acknowledged_reliable: false,
            last_reliable: 0,
            dropped: 0,
            sending: Vec::new(),
            waiting: VecDeque::new(),
        }
    }

    /// The number of the next packet we send.
    pub fn outgoing(&self) -> i32 {
        self.outgoing
    }

    /// The number of the newest packet that came.
    pub fn incoming(&self) -> i32 {
        self.incoming
    }

    /// The newest of our packets that the server had when it sent that one.
    pub fn acknowledged(&self) -> i32 {
        self.acknowledged
    }

    /// How many packets are missing just before the newest one.
    pub fn dropped(&self) -> i32 {
        self.dropped
    }

    /// Sends a whole command in the next packets until it arrives.
    pub fn queue(&mut self, command: Vec<u8>) -> Result<(), QueueError> {
        if command.is_empty() {
            return Err(QueueError::Empty);
        }
        if command.len() > MAX_MESSAGE {
            return Err(QueueError::TooLong);
        }
        self.waiting.push_back(command);
        Ok(())
    }

    /// Builds the next packet. `unreliable` goes along if there is room.
    pub fn transmit(&mut self, unreliable: &[u8]) -> Vec<u8> {
        let lost =
            self.acknowledged > self.last_reliable && self.acknowledged_reliable != self.reliable;
        let mut send_reliable = lost;
        if self.sending.is_empty() && !self.waiting.is_empty() {
            while let Some(next) = self.waiting.front()
                && self.sending.len() + next.len() <= MAX_MESSAGE
            {
                self.sending.extend(next);
                self.waiting.pop_front();
            }
            self.reliable = !self.reliable;
            send_reliable = true;
        }
        let bit = |on: bool| if on { RELIABLE } else { 0 };
        let mut w = Writer::new();
        w.u32(self.outgoing as u32 | bit(send_reliable));
        w.u32(self.incoming as u32 | bit(self.their_reliable));
        w.u16(self.qport);
        self.outgoing += 1;
        if send_reliable {
            w.raw(&self.sending);
            self.last_reliable = self.outgoing;
        }
        if w.buf.len() + unreliable.len() <= HEADER + MAX_MESSAGE {
            w.raw(unreliable);
        }
        w.buf
    }

    /// Reads the header of a packet and returns the message after it. `None` = one that is late or came before: drop it.
    pub fn process<'a>(&mut self, packet: &'a [u8]) -> Option<&'a [u8]> {
        let (sequence, rest) = packet.split_first_chunk()?;
        let (acknowledged, message) = rest.split_first_chunk()?;
        let sequence = u32::from_le_bytes(*sequence);
        let acknowledged = u32::from_le_bytes(*acknowledged);
        let number = |n: u32| (n & !RELIABLE) as i32;
        if number(sequence) <= self.incoming {
            return None;
        }
        self.dropped = number(sequence) - self.incoming - 1;
        self.incoming = number(sequence);
        self.acknowledged = number(acknowledged);
        self.acknowledged_reliable = acknowledged & RELIABLE != 0;
        if self.acknowledged_reliable == self.reliable {
            self.sending.clear();
        }
        if sequence & RELIABLE != 0 {
            self.their_reliable = !self.their_reliable;
        }
        Some(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_server(sequence: u32, acknowledged: u32) -> Vec<u8> {
        [sequence, acknowledged]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect()
    }

    fn sequence(packet: &[u8]) -> u32 {
        u32::from_le_bytes(*packet.first_chunk().unwrap())
    }

    #[test]
    fn a_command_goes_once_when_it_arrives() {
        let mut c = Netchan::new(1234);
        c.queue(b"\x04new\0".to_vec()).unwrap();
        assert_eq!(c.queue(vec![1; 2000]), Err(QueueError::TooLong));
        let first = c.transmit(b"");
        assert_eq!(sequence(&first), 1 | RELIABLE);
        assert_eq!(&first[8..], b"\xd2\x04\x04new\0");
        let answer = from_server(1, 1 | RELIABLE);
        assert_eq!(c.process(&answer), Some(&b""[..]));
        assert_eq!(c.process(&answer), None);
        assert_eq!(sequence(&c.transmit(b"")), 2);
    }

    #[test]
    fn a_lost_command_goes_again() {
        let mut c = Netchan::new(7);
        c.queue(b"\x04new\0".to_vec()).unwrap();
        let first = c.transmit(b"");
        c.transmit(b"");
        c.transmit(b"");
        c.process(&from_server(1, 3)).unwrap(); // it has our third packet, and not what the first carried
        let again = c.transmit(b"");
        assert_eq!(sequence(&again), 4 | RELIABLE);
        assert_eq!(again[10..], first[10..]);
    }

    #[test]
    fn counts_what_is_missing() {
        let mut c = Netchan::new(7);
        c.process(&from_server(5, 0)).unwrap();
        assert_eq!((c.incoming(), c.dropped()), (5, 4));
        assert_eq!(c.process(&[1, 2, 3]), None);
    }

    /// The largest numbers a server can send are only numbers.
    #[test]
    fn extreme_numbers() {
        let mut c = Netchan::new(7);
        assert!(c.process(&from_server(u32::MAX, u32::MAX)).is_some());
        assert_eq!(c.incoming(), i32::MAX);
        c.transmit(b"");
    }
}
