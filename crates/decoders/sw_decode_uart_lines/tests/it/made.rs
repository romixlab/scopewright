//! Made UART signals, and what the decoder makes of them.

use sw_decode_api::{Decoded, Input, Span};
use sw_decode_uart_lines::{DECODER, Parity, StopBits, UartParams};
use sw_items::lines::{LineNoteOwned, LineNoteWhatOwned};
use sw_lines::{Levels, LineStep, TimeBase, encode};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::{Fixed, Nanos};
use ww_uart::RxChunkOwned;

/// A bit at [BAUD], in ticks of 1 ns.
pub const BIT: i64 = 1_000;
/// The baud rate of the signals.
pub const BAUD: u32 = 1_000_000;
/// When the first character starts.
pub const START: i64 = 5_000;
pub const BASE: TimeBase = TimeBase { zero: Nanos::new(0), num: 1, den: 1 };

/// Parameters at [BAUD], the others as they are at the start.
pub fn params() -> UartParams {
    UartParams { baud: Fixed::new(BAUD), ..UartParams::default() }
}

/// A line written change by change, as `params` say, with bits of `bit` ticks; it rests at first.
#[derive(Clone)]
pub struct Sender {
    pub now: i64,
    pub bit: i64,
    pub params: UartParams,
    pub changes: Vec<(i64, Levels)>,
}

impl Sender {
    pub fn new(params: UartParams) -> Self {
        let rests = Levels::new(u64::from(!params.inverted), 0);
        Self { now: START, bit: BIT, params, changes: vec![(0, rests)] }
    }

    /// The line goes to where it rests, to the other level, or to one that is not known.
    pub fn set(&mut self, level: Option<bool>) {
        let levels = Levels::new(0, 0).with(0, level.map(|rests| rests != self.params.inverted));
        if self.changes.last().is_none_or(|(_, last)| *last != levels) {
            self.changes.push((self.now, levels));
        }
    }

    /// A bit at `level`.
    pub fn bit(&mut self, level: Option<bool>) {
        self.set(level);
        self.now += self.bit;
    }

    /// The line rests for so many bits.
    pub fn rest(&mut self, bits: i64) {
        self.set(Some(true));
        self.now += bits * self.bit;
    }

    /// The levels of a character, from its start bit to its last stop bit.
    pub fn frame(&self, byte: u8) -> Vec<bool> {
        let mut levels = vec![false];
        levels.extend((0..self.params.bits.get()).map(|place| (byte >> place) & 1 == 1));
        let is_odd = levels.iter().filter(|level| **level).count() % 2 == 1;
        match self.params.parity {
            Parity::Even => levels.push(is_odd),
            Parity::Odd => levels.push(!is_odd),
            _ => {}
        }
        levels.push(true);
        if self.params.stop == StopBits::Two {
            levels.push(true);
        }
        levels
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            for level in self.frame(*byte) {
                self.bit(Some(level));
            }
        }
    }
}

/// The signal of `bytes` in one burst.
pub fn sent(params: UartParams, bytes: &[u8]) -> Vec<(i64, Levels)> {
    let mut sender = Sender::new(params);
    sender.bytes(bytes);
    sender.changes
}

/// What the decoder made.
#[derive(Debug)]
pub struct Told {
    pub characters: Vec<(Span, RxChunkOwned)>,
    pub notes: Vec<LineNoteWhatOwned>,
}

impl Told {
    /// Each character as its byte and its errors: `41 parity`.
    pub fn lines(&self) -> Vec<String> {
        let line = |(_, chunk): &(Span, RxChunkOwned)| {
            let mut line: Vec<String> = chunk.bytes.iter().map(|byte| format!("{byte:02X}")).collect();
            if let Some(flags) = &chunk.flags {
                let named = [
                    (flags.parity_error, "parity"),
                    (flags.framing_error, "framing"),
                    (flags.overrun, "overrun"),
                    (flags.break_detected, "break"),
                ];
                line.extend(named.iter().filter(|(is_set, _)| *is_set).map(|(_, name)| (*name).to_owned()));
            }
            line.join(" ")
        };
        self.characters.iter().map(line).collect()
    }

    /// The bytes, when no character has an error.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let byte = |(_, chunk): &(Span, RxChunkOwned)| chunk.flags.is_none().then(|| chunk.bytes[0]);
        self.characters.iter().map(byte).collect()
    }
}

/// `levels` as the step that states them at `at`.
pub fn state(at: i64, levels: Levels) -> LineStep<'static> {
    LineStep::Level { at, value: levels.value(), other: levels.unknown() }
}

/// Decodes `changes`, the first of them the level at the begin, held for a while after.
pub fn decode(params: UartParams, sampled: Option<u64>, changes: &[(i64, Levels)]) -> Told {
    let ((at, first), rest) = changes.split_first().expect("a level");
    let head = (BASE, 1, sampled);
    let mut items = vec![encode(head, &[], Some(state(*at, *first)))];
    // small batches, so that a character lies in several
    items.extend(rest.chunks(3).map(|changes| encode(head, changes, None)));
    let end = changes.last().map_or(0, |(at, _)| at + 20 * BIT);
    items.push(encode(head, &[], Some(LineStep::Held { to: end })));
    run(params, &items)
}

/// Feeds `items` and reads what was written.
pub fn run(params: UartParams, items: &[Vec<u8>]) -> Told {
    let mut decoder = DECODER.make(&params.encode()).expect("right parameters");
    let mut out: Vec<Decoded> = Vec::new();
    for item in items {
        let input = Input { port: "lines", span: Span::at(Nanos::new(0)), item };
        decoder.feed(input, &mut out).expect("a batch");
    }
    decoder.finish(&mut out);
    let of = |port: &'static str| out.iter().filter(move |decoded| decoded.port == port);
    assert!(of("characters").is_sorted_by_key(|decoded| decoded.span.start), "in order");
    assert!(of("notes").is_sorted_by_key(|decoded| decoded.span.start), "in order");
    Told {
        characters: of("characters")
            .map(|decoded| (decoded.span, RxChunkOwned::from_ww_bytes_owned(&decoded.item).expect("a chunk")))
            .collect(),
        notes: of("notes")
            .map(|decoded| LineNoteOwned::from_ww_bytes_owned(&decoded.item).expect("a note").what)
            .collect(),
    }
}
