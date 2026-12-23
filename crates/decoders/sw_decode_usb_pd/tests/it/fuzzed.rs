//! Any bytes as the log of a device, for the fuzz target `usb_pd` and the replay of its corpus.
//!
//! The bytes are steps: one byte says what happens (its upper three bits) and how many bytes follow (the rest).

use portwright_api::{PdEvent, PdPort, PdRecord, PdSop, PdTxOutcome, Second};
use sw_decode_api::{Decoded, Input, NotAnItem, Span};
use sw_decode_usb_pd::{DECODER, FRAMES};
use sw_items::pd::{PD_FRAME_MAX, PdMessageOwned};
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, RefVec, SerializeShrinkWrap as _};
use ww_si::Nanos;

/// Decodes the log that `data` stands for and returns its messages.
///
/// # Panics
///
/// When the decoder writes an item that is no message, writes them out of order, or more of them than there were
/// records: what the fuzzer looks for.
pub fn decode(mut data: &[u8]) -> Vec<PdMessageOwned> {
    let mut decoder = (DECODER.make)(&[]).expect("no parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let mut records = 0;
    let mut now = Nanos::new(0);
    while let Some((step, rest)) = data.split_first() {
        let (payload, rest) = rest.split_at(usize::from(step & 0b1_1111).min(rest.len()));
        data = rest;
        now = now.saturating_add(Nanos::new(1_000_000));
        let (port, event) = match step >> 5 {
            6 => {
                decoder.gap(FRAMES.name, None, &mut written);
                continue;
            }
            7 => {
                // the payload itself as the record, which may be none
                let fed = decoder.feed(input(now, payload), &mut written);
                assert!(matches!(fed, Ok(()) | Err(NotAnItem)));
                records += 1;
                continue;
            }
            step => event(step, payload),
        };
        let time = Second::micro(0u32);
        let mut buffer = [0; 128];
        let item = PdRecord { time, port, event }.to_ww_bytes(&mut buffer).expect("a record");
        decoder.feed(input(now, item), &mut written).expect("a record");
        records += 1;
    }
    decoder.finish(&mut written);
    assert!(written.len() <= records, "{} messages of {records} records", written.len());
    assert!(written.is_sorted_by_key(|decoded| decoded.span.start), "out of order");
    let read = |decoded: &Decoded| PdMessageOwned::from_ww_bytes_owned(&decoded.item).expect("a message");
    written.iter().map(read).collect()
}

fn input(now: Nanos<i64>, item: &[u8]) -> Input<'_> {
    Input {
        port: FRAMES.name,
        span: Span::at(now),
        item,
    }
}

fn event(step: u8, payload: &[u8]) -> (PdPort, PdEvent<'_>) {
    let frame = &payload[..payload.len().min(PD_FRAME_MAX)];
    let bytes = MaxLen::new_unchecked(RefVec::new_bytes(frame));
    let (outcome, sop) = (PdTxOutcome::Sent, PdSop::Sop);
    match step {
        0 => (PdPort::Plug, PdEvent::Rx { sop, bytes }),
        1 => (PdPort::Plug, PdEvent::Tx { sop, outcome, bytes }),
        2 => (PdPort::Host, PdEvent::Rx { sop, bytes }),
        3 => (PdPort::Plug, PdEvent::Rx { sop: PdSop::SopPrime, bytes }),
        4 => (PdPort::Plug, PdEvent::Detached),
        _ => (PdPort::Plug, PdEvent::HardResetRx),
    }
}
