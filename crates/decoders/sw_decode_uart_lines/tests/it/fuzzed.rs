//! Any bytes as the line of a UART, for the fuzz target `uart_lines` and the replay of its corpus.
//!
//! The first byte chooses the parameters. After it, three bytes are a step: what it is, how long after the last one, and the
//! level in bit 0, not known with bit 4. A step of the kind 7 gives the rest of its bytes to the decoder as they are.

use sw_decode_api::{Decoded, Input, NotAnItem, Span};
use sw_decode_uart_lines::{DECODER, Parity, StopBits, UartParams};
use sw_lines::{Levels, LineStep, TimeBase, encode};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::{Count, Fixed, Nanos};
use ww_uart::RxChunkOwned;

fn params(byte: u8) -> UartParams {
    UartParams {
        // the first has 10 ticks in a bit
        baud: Fixed::new([42_857_143, 1, 10_000_000, u32::MAX][usize::from(byte >> 6)]),
        bits: Count::new(5 + (byte & 3)),
        parity: [Parity::None, Parity::Even, Parity::Odd, Parity::None][usize::from((byte >> 2) & 3)],
        stop: if byte & 0x10 == 0 { StopBits::One } else { StopBits::Two },
        inverted: byte & 0x20 != 0,
        filter: (byte & 0x0C == 0x0C).then_some(Nanos::new(0)),
    }
}

/// Decodes the line that `data` stands for and returns the characters.
///
/// # Panics
///
/// When the decoder writes an item that is no character, writes them out of order, or ends one before it starts: what the
/// fuzzer looks for.
pub fn decode(data: &[u8]) -> Vec<RxChunkOwned> {
    let Some((first, mut data)) = data.split_first() else {
        return Vec::new();
    };
    let mut decoder = DECODER.make(&params(*first).encode()).expect("right parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let head = (TimeBase { zero: Nanos::new(-5), num: 7, den: 3 }, 1, Some(1));
    let mut now = 0_i64;
    while let [kind, after, levels, rest @ ..] = data {
        data = rest;
        let from = now;
        now += i64::from(*after);
        let levels = Levels::new(u64::from(levels & 1), u64::from((levels >> 4) & 1));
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
    let characters: Vec<_> = written.iter().filter(|decoded| decoded.port == "characters").collect();
    assert!(characters.is_sorted_by_key(|decoded| decoded.span.start), "out of order");
    let read = |decoded: &&Decoded| {
        assert!(decoded.span.start <= decoded.span.end, "it ends before it starts");
        let chunk = RxChunkOwned::from_ww_bytes_owned(&decoded.item).expect("a chunk");
        assert_eq!(chunk.bytes.len(), 1, "a character is one byte");
        chunk
    };
    characters.iter().map(read).collect()
}
