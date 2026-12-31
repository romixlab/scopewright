//! Made I2C signals, and what the decoder makes of them.

use sw_decode_api::{Decoded, Input, Span};
use sw_decode_i2c_lines::{DECODER, I2cParams};
use sw_item_text::ItemText as _;
use sw_items::i2c::{I2cCallOwned, I2cOutcomeOwned};
use sw_items::lines::LineNoteOwned;
use sw_lines::{Levels, LineStep, TimeBase, encode};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::Nanos;

pub const SCL: u8 = 0;
pub const SDA: u8 = 1;
/// Half a clock period in ticks of 1 ns, that of 400 kHz.
pub const HALF: i64 = 1_250;
/// Bits on the bus for a byte, with its acknowledge.
pub const BITS: i64 = 9;

/// The lines written change by change; both rest high.
#[derive(Clone)]
pub struct Bus {
    pub now: i64,
    pub levels: Levels,
    pub changes: Vec<(i64, Levels)>,
    /// How long after the falling clock the data changes; before it when negative.
    pub follows: i64,
    /// No call is open.
    is_free: bool,
}

impl Bus {
    pub fn new() -> Self {
        let levels = Levels::new(0b11, 0);
        Self {
            now: 10_000,
            levels,
            changes: vec![(0, levels)],
            follows: 0,
            is_free: true,
        }
    }

    /// One whose data changes `follows` ticks after the clock fell.
    pub fn following(follows: i64) -> Self {
        Self { follows, ..Self::new() }
    }

    pub fn set(&mut self, line: u8, level: Option<bool>) {
        let levels = self.levels.with(line, level);
        if levels != self.levels {
            self.levels = levels;
            match self.changes.last_mut() {
                Some((at, last)) if *at == self.now => *last = levels,
                _ => self.changes.push((self.now, levels)),
            }
        }
    }

    /// A start, the first or a repeated one. The clock is high at its end.
    pub fn start(&mut self) {
        if !core::mem::take(&mut self.is_free) {
            self.clock_falls(Some(true));
            self.now += HALF;
            self.set(SCL, Some(true));
            self.now += HALF;
        }
        self.set(SDA, Some(false));
        self.now += HALF;
    }

    /// A stop, and a rest after it.
    pub fn stop(&mut self) {
        self.clock_falls(Some(false));
        self.now += HALF;
        self.set(SCL, Some(true));
        self.now += HALF;
        self.set(SDA, Some(true));
        self.now += 4 * HALF;
        self.is_free = true;
    }

    /// The clock falls and the data goes to `data`, in the order `follows` says. The clock is high when this begins.
    fn clock_falls(&mut self, data: Option<bool>) {
        let edge = self.now;
        if self.follows < 0 {
            self.now = edge + self.follows;
            self.set(SDA, data);
        }
        self.now = edge;
        self.set(SCL, Some(false));
        if self.follows >= 0 {
            self.now = edge + self.follows;
            self.set(SDA, data);
        }
        self.now = edge;
    }

    /// One bit. The clock stays high at its end: what comes next lets it fall.
    pub fn bit(&mut self, level: Option<bool>) {
        self.clock_falls(level);
        self.now += HALF;
        self.set(SCL, Some(true));
        self.now += HALF;
    }

    /// The first `bits` bits of `byte`, the highest first.
    pub fn bits(&mut self, bits: u8, byte: u8) {
        for nth in 0..bits {
            self.bit(Some((byte >> (7 - nth)) & 1 == 1));
        }
    }

    /// A byte that is acknowledged or not.
    pub fn byte(&mut self, byte: u8, is_acknowledged: bool) {
        self.bits(8, byte);
        self.bit(Some(!is_acknowledged));
    }

    /// Bytes that are acknowledged.
    pub fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.byte(*byte, true);
        }
    }

    /// The bytes a controller reads: it does not acknowledge the last one.
    pub fn read(&mut self, bytes: &[u8]) {
        for (nth, byte) in (1..).zip(bytes) {
            self.byte(*byte, nth < bytes.len());
        }
    }
}

/// The first byte of a part that writes to the 7-bit address `chip`.
pub fn to(chip: u8) -> u8 {
    chip << 1
}

/// The first byte of a part that reads from the 7-bit address `chip`.
pub fn from(chip: u8) -> u8 {
    chip << 1 | 1
}

/// What the decoder made.
#[derive(Debug)]
pub struct Told {
    pub calls: Vec<I2cCallOwned>,
    pub notes: Vec<LineNoteOwned>,
    /// The items of the calls, as another decoder is fed them.
    pub items: Vec<Decoded>,
}

impl Told {
    /// A line for each call, with the error of one that failed.
    pub fn lines(&self) -> Vec<String> {
        self.calls.iter().map(line).collect()
    }
}

pub fn line(call: &I2cCallOwned) -> String {
    match &call.outcome {
        I2cOutcomeOwned::Failed { error } => format!("{}: {}", call.line(), error.as_str()),
        _ => call.line(),
    }
}

pub const BASE: TimeBase = TimeBase { zero: Nanos::new(0), num: 1, den: 1 };

/// Decodes `changes`, the first of them the level at the begin, held for a while after.
pub fn decode(params: I2cParams, sampled: Option<u64>, changes: &[(i64, Levels)]) -> Told {
    let ((at, first), rest) = changes.split_first().expect("a level");
    let head = (BASE, 0b11, sampled);
    let level = LineStep::Level { at: *at, value: first.value(), other: first.unknown() };
    let mut items = vec![encode(head, &[], Some(level))];
    // small batches, so that a call lies in several
    items.extend(rest.chunks(7).map(|changes| encode(head, changes, None)));
    let end = changes.last().map_or(0, |(at, _)| at + 10_000);
    items.push(encode(head, &[], Some(LineStep::Held { to: end })));
    run(params, &items)
}

/// The calls of `changes`, with exact times and the parameters of a new decoder.
pub fn lines(changes: &[(i64, Levels)]) -> Vec<String> {
    decode(I2cParams::default(), None, changes).lines()
}

/// Feeds `items` and reads what was written.
pub fn run(params: I2cParams, items: &[Vec<u8>]) -> Told {
    let mut decoder = DECODER.make(&params.encode()).expect("right parameters");
    let mut out: Vec<Decoded> = Vec::new();
    for item in items {
        let input = Input { port: "lines", span: Span::at(Nanos::new(0)), item };
        decoder.feed(input, &mut out).expect("a batch");
    }
    decoder.finish(&mut out);
    let (items, notes): (Vec<Decoded>, Vec<Decoded>) = out.into_iter().partition(|decoded| decoded.port == "transactions");
    assert!(items.is_sorted_by_key(|decoded| decoded.span.start), "in order");
    let call = |decoded: &Decoded| I2cCallOwned::from_ww_bytes_owned(&decoded.item).expect("a call");
    let note = |decoded: &Decoded| LineNoteOwned::from_ww_bytes_owned(&decoded.item).expect("a note");
    Told {
        calls: items.iter().map(call).collect(),
        notes: notes.iter().map(note).collect(),
        items,
    }
}
