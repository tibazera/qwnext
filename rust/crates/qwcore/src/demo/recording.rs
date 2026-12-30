//! Parses an in-band server packet once and produces its safe QWD representation.
use super::{DemoError, stuff_filter::StuffFilter};
use crate::proto::{
    Reader, Writer,
    svc::{Event, Parser},
};
pub fn record_packet(
    packet: &[u8],
    parser: &mut Parser,
    filter: &mut StuffFilter,
    mut event: impl FnMut(&mut Parser, Event),
) -> Result<Vec<u8>, DemoError> {
    if packet.len() < 8 {
        return Err(DemoError::new(
            "recording requires an in-band packet header",
        ));
    }
    let mut header = Reader::new(packet);
    let sequence = header.s32().map_err(|e| DemoError::new(e.to_string()))?;
    if sequence == -1 {
        return Err(DemoError::new(
            "connectionless packet cannot use the recording filter",
        ));
    }
    parser.incoming_sequence = sequence & 0x7fffffff;
    let payload = &packet[8..];
    let mut r = Reader::new(payload);
    let mut kept = packet[..8].to_vec();
    while !r.eof() {
        let start = r.position();
        let opcode = payload[start];
        let mut events = Vec::new();
        parser.parse_one(&mut r, |e| events.push(e))?;
        let mut replacement = None;
        let mut disconnected = false;
        for item in events {
            if let Event::Stufftext { text, .. } = &item {
                let safe = filter.feed(text);
                if filter.overflow() {
                    return Err(DemoError::new("demo stuffed-command buffer overflow"));
                }
                if safe != *text {
                    let mut w = Writer::default();
                    if !safe.is_empty() {
                        w.u8(9);
                        w.string(&safe);
                    }
                    replacement = Some(w.bytes);
                }
            }
            if matches!(item, Event::Disconnect(_)) {
                disconnected = true;
            }
            event(parser, item);
        }
        if opcode != 41 {
            kept.extend_from_slice(
                replacement
                    .as_deref()
                    .unwrap_or(&payload[start..r.position()]),
            );
        }
        if disconnected {
            kept.extend_from_slice(&payload[r.position()..]);
            break;
        }
        if r.position() <= start {
            return Err(DemoError::new("recording parser made no progress"));
        }
    }
    Ok(kept)
}
