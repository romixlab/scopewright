//! Calls of an I2C bus from a script of bytes, so that a fuzzer reaches the decoder past the parsing of a call. The
//! fuzz target `bq769x2` and the replay of its corpus both run this file.
//!
//! Each step is a byte, taken modulo 8, and what it needs:
//!
//! | Step | What it does |
//! |---|---|
//! | 0 length bytes | a part that writes the bytes |
//! | 1 length bytes | a part that reads the bytes |
//! | 2 | ends the call: it went well |
//! | 3 byte | ends the call: byte `byte` of its last part was not acknowledged |
//! | 4 | ends the call: the bus failed |
//! | 5 | a gap in the input |
//! | 6 length bytes | an input item of these bytes |
//! | 7 address | ends the call: it went well, with the chip at `address` |

use sw_decode_api::{Decoded, Decoder, Input, Span};
use sw_decode_bq769x2::{DECODER, TRANSACTIONS};
use sw_items::i2c::{I2cCall, I2cOutcome, I2cPart, PARTS_MAX};
use ww_api::prelude::*;
use ww_i2c::I2cAddress;
use ww_si::{Bytes, Nanos};

/// The chip's address on the bus.
pub const CHIP: u8 = 0x08;
/// Room for the longest call: [PARTS_MAX] parts of 512 bytes each, and what surrounds them.
const CALL_MAX: usize = 9 * 1024;

/// A part that writes `data`.
pub fn write(data: &[u8]) -> I2cPart<'_> {
    I2cPart::Write { data: MaxLen::new_unchecked(RefVec::new_bytes(data)) }
}

/// A part that read `data`.
pub fn read(data: &[u8]) -> I2cPart<'_> {
    I2cPart::Read {
        len: Bytes::new(data.len() as u16),
        data: MaxLen::new_unchecked(RefVec::new_bytes(data)),
    }
}

/// A call to the chip at `address`, as the item on the bus's track.
pub fn call(address: u8, parts: &[I2cPart<'_>], outcome: I2cOutcome<'_>) -> Vec<u8> {
    let call = I2cCall {
        start: Nanos::new(0),
        end: Nanos::new(1),
        addr: I2cAddress::seven(address & 0x7f).expect("seven bits"),
        parts: MaxLen::new_unchecked(RefVec::Slice { slice: parts }),
        outcome,
    };
    let mut buf = vec![0; CALL_MAX];
    call.to_ww_bytes(&mut buf).expect("a call within its limits").to_vec()
}

/// A decoder that has seen nothing.
pub fn decoder() -> Box<dyn Decoder> {
    (DECODER.make)(&(DECODER.params)().initial).expect("its own parameters")
}

/// Feeds a decoder the calls of `script` and gives back what it wrote. A call keeps its first [PARTS_MAX] parts.
pub fn run(script: &[u8]) -> Vec<Decoded> {
    let mut decoder = decoder();
    let mut out: Vec<Decoded> = Vec::new();
    let mut parts: Vec<I2cPart<'_>> = Vec::new();
    let mut rest = script;
    while let Some((&step, after)) = rest.split_first() {
        rest = after;
        parts.truncate(PARTS_MAX);
        let ended = match step % 8 {
            0 => {
                parts.push(write(taken(&mut rest)));
                continue;
            }
            1 => {
                parts.push(read(taken(&mut rest)));
                continue;
            }
            2 => call(CHIP, &parts, I2cOutcome::Done),
            3 => {
                let part = parts.len().saturating_sub(1) as u8;
                call(CHIP, &parts, I2cOutcome::Nack { part, byte: Some(u16::from(byte(&mut rest))) })
            }
            4 => call(CHIP, &parts, I2cOutcome::Failed { error: MaxLen::new_unchecked("arbitration lost") }),
            5 => {
                decoder.gap(TRANSACTIONS.name, None, &mut out);
                continue;
            }
            6 => taken(&mut rest).to_vec(),
            _ => call(byte(&mut rest), &parts, I2cOutcome::Done),
        };
        parts.clear();
        // bytes that are no call are refused; what matters here is that nothing panics
        let _refused = decoder.feed(
            Input {
                port: TRANSACTIONS.name,
                span: Span::at(Nanos::new(0)),
                item: &ended,
            },
            &mut out,
        );
    }
    decoder.finish(&mut out);
    out
}

/// The next byte of `rest`, 0 at its end.
fn byte(rest: &mut &[u8]) -> u8 {
    let Some((&first, after)) = rest.split_first() else { return 0 };
    *rest = after;
    first
}

/// A length and as many bytes of `rest`, fewer at its end.
fn taken<'a>(rest: &mut &'a [u8]) -> &'a [u8] {
    let length = usize::from(byte(rest)).min(rest.len());
    let (here, after) = rest.split_at(length);
    *rest = after;
    here
}
