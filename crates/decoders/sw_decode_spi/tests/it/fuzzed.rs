//! Any bytes as the lines of a bus, for the fuzz target `spi_lines` and the replay of its corpus.
//!
//! The first byte chooses the parameters. After it, three bytes are a step: what it is, how long after the last one, and the
//! levels, those not known in the upper half. A step of the kind 7 gives the rest of its bytes to the decoder as they are.

use sw_decode_api::{Decoded, Input, NotAnItem, Span};
use sw_decode_spi::{DECODER, LineFilter, SpiMode, SpiParams};
use sw_items::spi::SpiTransferOwned;
use sw_lines::{Levels, LineStep, TimeBase, encode};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::{Count, Nanos};

fn params(byte: u8) -> SpiParams {
    SpiParams {
        mode: [SpiMode::Mode0, SpiMode::Mode1, SpiMode::Mode2, SpiMode::Mode3][usize::from(byte & 3)],
        lsb_first: byte & 4 != 0,
        cs_active_high: byte & 8 != 0,
        word: Count::<_, u8, _>::bounded([1, 8, 12, 32][usize::from((byte >> 4) & 3)]),
        filter: if byte & 0x40 == 0 {
            LineFilter::Auto
        } else {
            LineFilter::Shorter(Nanos::new(3))
        },
        pause: (byte & 0x80 != 0).then_some(Nanos::new(100)),
    }
}

/// Decodes the lines that `data` stands for and returns the transfers.
///
/// # Panics
///
/// When the decoder writes an item that is no transfer, writes them out of order, or ends one before it starts: what the
/// fuzzer looks for.
pub fn decode(data: &[u8]) -> Vec<SpiTransferOwned> {
    let Some((first, mut data)) = data.split_first() else {
        return Vec::new();
    };
    let mut decoder = DECODER.make(&params(*first).encode()).expect("right parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let head = (TimeBase { zero: Nanos::new(-5), num: 7, den: 3 }, 0b1111, Some(1));
    let mut now = 0_i64;
    while let [kind, after, levels, rest @ ..] = data {
        data = rest;
        let from = now;
        now += i64::from(*after);
        let levels = Levels::new(u64::from(levels & 0xF), u64::from(levels >> 4));
        let item = match kind & 7 {
            0 => encode(head, &[], Some(LineStep::Level { at: now, value: levels.value(), other: levels.unknown() })),
            1 => encode(head, &[], Some(LineStep::Gap { from, to: now })),
            2 => encode(head, &[], Some(LineStep::Held { to: now })),
            3 => {
                decoder.gap("lines", None, &mut written);
                continue;
            }
            7 => core::mem::take(&mut data).to_vec(),
            _ => encode(head, &[(now, levels)], None),
        };
        let fed = decoder.feed(Input { port: "lines", span: Span::at(Nanos::new(now)), item: &item }, &mut written);
        assert!(matches!(fed, Ok(()) | Err(NotAnItem)), "a decoder fails on nothing else");
    }
    decoder.finish(&mut written);
    let transfers: Vec<_> = written.iter().filter(|decoded| decoded.port == "transfers").collect();
    assert!(transfers.is_sorted_by_key(|decoded| decoded.span.start), "out of order");
    let read = |decoded: &&Decoded| {
        assert!(decoded.span.start <= decoded.span.end, "it ends before it starts");
        SpiTransferOwned::from_ww_bytes_owned(&decoded.item).expect("a transfer")
    };
    transfers.iter().map(read).collect()
}
