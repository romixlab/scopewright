//! Any bytes as the lines of a bus, for the fuzz target `i2c_lines` and the replay of its corpus.
//!
//! The first byte chooses the filter. After it, three bytes are a step: what it is, how long after the last one in ticks of
//! 10 ns, and the levels, those not known in the upper half. A step of the kind 7 gives the rest of its bytes to the decoder
//! as they are.

use sw_decode_api::{Decoded, Input, NotAnItem, Span};
use sw_decode_i2c_lines::{DECODER, I2cParams};
use sw_items::i2c::I2cCallOwned;
use sw_lines::{Levels, LineStep, TimeBase, encode};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::Nanos;

/// The filters a script chooses from, in ns.
const FILTERS: [u64; 4] = [50, 0, 3_000, u64::MAX];

/// Decodes the lines that `data` stands for and returns the calls.
///
/// # Panics
///
/// When the decoder writes an item that is no call, writes them out of order, or ends one before it starts: what the fuzzer
/// looks for.
pub fn decode(data: &[u8]) -> Vec<I2cCallOwned> {
    let Some((first, mut data)) = data.split_first() else {
        return Vec::new();
    };
    let params = I2cParams { filter: Nanos::new(FILTERS[usize::from(first & 3)]) };
    let mut decoder = DECODER.make(&params.encode()).expect("right parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let head = (TimeBase { zero: Nanos::new(-5), num: 10, den: 1 }, 0b11, Some(1));
    let mut now = 0_i64;
    while let [kind, after, levels, rest @ ..] = data {
        data = rest;
        let from = now;
        now += i64::from(*after);
        let levels = Levels::new(u64::from(levels & 3), u64::from((levels >> 4) & 3));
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
    let calls: Vec<_> = written.iter().filter(|decoded| decoded.port == "transactions").collect();
    assert!(calls.is_sorted_by_key(|decoded| decoded.span.start), "out of order");
    let read = |decoded: &&Decoded| {
        assert!(decoded.span.start <= decoded.span.end, "it ends before it starts");
        I2cCallOwned::from_ww_bytes_owned(&decoded.item).expect("a call")
    };
    calls.iter().map(read).collect()
}
