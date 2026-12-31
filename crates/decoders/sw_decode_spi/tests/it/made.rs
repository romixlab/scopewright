//! Made SPI signals, and what the decoder makes of them.

use sw_decode_api::{Decoded, Input, Span};
use sw_decode_spi::{DECODER, SpiMode, SpiParams};
use sw_items::lines::LineNoteOwned;
use sw_items::spi::SpiTransferOwned;
use sw_lines::{Levels, LineStep, TimeBase, encode};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::Nanos;

pub const CS: u8 = 0;
pub const SCK: u8 = 1;
pub const MOSI: u8 = 2;
pub const MISO: u8 = 3;
/// Every line.
pub const ALL: u64 = 0b1111;
/// Half a clock period, in ticks of 1 ns.
pub const HALF: i64 = 100;

/// Lines written change by change; it rests with chip select high.
#[derive(Clone)]
pub struct Bus {
    pub now: i64,
    pub levels: Levels,
    pub changes: Vec<(i64, Levels)>,
    pub mode: SpiMode,
}

impl Bus {
    pub fn new(mode: SpiMode) -> Self {
        let rests_high = matches!(mode, SpiMode::Mode2 | SpiMode::Mode3);
        let levels = Levels::new(1, 0).with(SCK, Some(rests_high));
        Self { now: 1_000, levels, changes: vec![(0, levels)], mode }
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

    pub fn select(&mut self, on: bool) {
        self.now += HALF;
        self.set(CS, Some(!on));
        self.now += HALF;
    }

    /// The first `bits` bits of a word of 8, the highest first.
    pub fn bits(&mut self, bits: u8, out: u8, into: u8) {
        let rests = matches!(self.mode, SpiMode::Mode2 | SpiMode::Mode3);
        let late = matches!(self.mode, SpiMode::Mode1 | SpiMode::Mode3);
        for nth in 0..bits {
            let level = |byte: u8| Some((byte >> (7 - nth)) & 1 == 1);
            if late {
                self.set(SCK, Some(!rests));
            }
            self.set(MOSI, level(out));
            self.set(MISO, level(into));
            self.now += HALF;
            self.set(SCK, Some(if late { rests } else { !rests }));
            self.now += HALF;
            if !late {
                self.set(SCK, Some(rests));
            }
        }
    }

    pub fn bytes(&mut self, out: &[u8], into: &[u8]) {
        for (out, into) in out.iter().zip(into) {
            self.bits(8, *out, *into);
        }
    }
}

/// What the decoder made.
#[derive(Debug)]
pub struct Told {
    pub transfers: Vec<SpiTransferOwned>,
    pub notes: Vec<LineNoteOwned>,
}

impl Told {
    pub fn lines(&self) -> Vec<String> {
        self.transfers.iter().map(SpiTransferOwned::line).collect()
    }
}

pub const BASE: TimeBase = TimeBase { zero: Nanos::new(0), num: 1, den: 1 };

/// Decodes `changes`, the first of them the level at the begin, with the lines in `present`, held for a while after.
pub fn decode(params: SpiParams, (present, sampled): (u64, Option<u64>), changes: &[(i64, Levels)]) -> Told {
    let ((at, first), rest) = changes.split_first().expect("a level");
    let head = (BASE, present, sampled);
    let level = LineStep::Level { at: *at, value: first.value(), other: first.unknown() };
    let mut items = vec![encode(head, &[], Some(level))];
    // small batches, so that a transfer lies in several
    items.extend(rest.chunks(7).map(|changes| encode(head, changes, None)));
    let end = changes.last().map_or(0, |(at, _)| at + 10_000);
    items.push(encode(head, &[], Some(LineStep::Held { to: end })));
    run(params, &items)
}

/// Feeds `items` and reads what was written.
pub fn run(params: SpiParams, items: &[Vec<u8>]) -> Told {
    let mut decoder = DECODER.make(&params.encode()).expect("right parameters");
    let mut out: Vec<Decoded> = Vec::new();
    for item in items {
        let input = Input { port: "lines", span: Span::at(Nanos::new(0)), item };
        decoder.feed(input, &mut out).expect("a batch");
    }
    decoder.finish(&mut out);
    let of = |port: &'static str| out.iter().filter(move |decoded| decoded.port == port);
    assert!(of("transfers").is_sorted_by_key(|decoded| decoded.span.start), "in order");
    Told {
        transfers: of("transfers")
            .map(|decoded| SpiTransferOwned::from_ww_bytes_owned(&decoded.item).expect("a transfer"))
            .collect(),
        notes: of("notes")
            .map(|decoded| LineNoteOwned::from_ww_bytes_owned(&decoded.item).expect("a note"))
            .collect(),
    }
}
