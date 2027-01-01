//! The same lines stored in both forms, as a series of bits and as a bank of signals: UART, SPI and I2C are decoded alike off
//! either (DEC-8).

use crate::i2c_lines::Pins;
use std::sync::Arc;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{BankOptions, Instants};
use sw_capture::{Captures, DEVICE_DIMENSION, RunId, SeriesTrack, Tick, TrackHints, TrackId};
use sw_decode::{ANSWER_MAX, DecoderKind, Host, Pass, Place, Recipe, Wire};
use sw_decode_i2c_lines::I2cParams;
use sw_decode_spi::SpiParams;
use sw_decode_uart_lines::UartParams;
use sw_session_clock::SessionClock;
use ww_api::prelude::UNib32;
use ww_si::{Fixed, Index, Magnitude};
use ww_tape::bank::{LevelsDefOwned, SignalDefOwned, SignalLevels};
use ww_tape::levels::GapCause;
use ww_tape::{DimensionOwned, Element, ItemsOwned, Segment, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat, track_key};

/// The time of a sample: 100 MHz.
const PERIOD: i64 = 10;
/// When the first sample was.
const BEGIN: i64 = 900_000_000;
/// The time nobody recorded between two stretches.
const LOST: i64 = 1_000_000;

/// Stretches of samples, a word of levels for each, with lost time between them.
struct Signal<'a> {
    channels: u16,
    stretches: &'a [Vec<u32>],
}

impl Signal<'_> {
    /// Each stretch with its begin and its end.
    fn placed(&self) -> impl Iterator<Item = (i64, i64, &Vec<u32>)> {
        let mut next = BEGIN;
        self.stretches.iter().map(move |levels| {
            let begin = next;
            let end = begin + PERIOD * i64::try_from(levels.len()).expect("a short signal");
            next = end + LOST;
            (begin, end, levels)
        })
    }

    /// Writes it as a series of bits.
    fn as_bits(&self, captures: &Captures) -> (RunId, TrackId) {
        let mut capture = captures.begin(1).expect("a run");
        let shape = SeriesTrack {
            label: "bits",
            dimensions: &[(DEVICE_DIMENSION, "la0")],
            channels: self.channels.try_into().expect("above 0"),
            element: Element::Bool,
            rate: 100_000_000.try_into().expect("above 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut writer) = capture.add_series(&shape, Tick(BEGIN), TrackHints::default()).expect("a lane");
        for (begin, _, levels) in self.placed() {
            if begin > BEGIN {
                writer.gap(Tick(begin)).expect("a gap");
            }
            let bits: Vec<bool> = levels.iter().flat_map(|word| (0..self.channels).map(move |pin| (word >> pin) & 1 == 1)).collect();
            writer.push_samples(&bits).expect("written");
        }
        drop(writer);
        let run = capture.id();
        capture.close().expect("the run closes");
        (run, track)
    }

    /// Writes its changes as a bank of a signal for each channel.
    fn as_bank(&self, captures: &Captures) -> (RunId, TrackId) {
        let mut capture = captures.begin(2).expect("a run");
        let (run, clock) = capture.writer();
        let def = bank(self.channels, clock);
        let options = BankOptions { instants: Instants::Every, ..BankOptions::default() };
        let mut writer = run.add_bank_track(&def, Tick(BEGIN), options).expect("a bank");
        let mut lost_from = None;
        for (begin, end, levels) in self.placed() {
            for signal in 0..u32::from(self.channels) {
                if let Some(from) = lost_from {
                    writer.gap(signal, Tick(from), GapCause::LOST).expect("a gap");
                }
                let mut last = None;
                for (at, word) in (begin..).step_by(10).zip(levels) {
                    let level = (word >> signal) & 1;
                    if last.replace(level) != Some(level) {
                        writer.push_word(signal, Tick(at), u64::from(level)).expect("in order");
                    }
                }
            }
            writer.advance(Tick(end)).expect("in order");
            lost_from = Some(end);
        }
        drop(writer);
        let run = capture.id();
        capture.close().expect("the run closes");
        (run, track_def_id(&def))
    }
}

/// A bank of `signals` signals of one wire that were sampled at [PERIOD].
fn bank(signals: u16, clock: ww_tape::ClockNum) -> TrackDefOwned {
    let signal = |_| SignalDefOwned {
        width: UNib32(1),
        levels: SignalLevels::Two,
        type_name: String::new(),
        value_names: UNib32(0),
    };
    TrackDefOwned {
        number: TrackNum::new(1),
        key: track_key(1, &[Segment::Name("bank")]),
        clock,
        dimensions: vec![DimensionOwned { name: DEVICE_DIMENSION.into(), value: "la0".into() }],
        items: ItemsOwned::RawBytes,
        label: "bank".into(),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Levels(LevelsDefOwned {
            signals: (0..signals).map(signal).collect(),
            scopes: Vec::new(),
            names: Vec::new(),
            value_names: Vec::new(),
            early: PERIOD.unsigned_abs(),
        }),
        owner: [0; 32],
        relations: Vec::new(),
        defined_twice: false,
    }
}

/// An item on a track of the decoder: the track, its span and its bytes.
type Told = (String, i64, i64, Vec<u8>);

/// All that `kind` with `params` writes of the channels `channels`, one for each of its lines, of a lane.
fn decoded(
    captures: &Captures,
    (kind, params): (&DecoderKind, &[u8]),
    channels: &[u16],
    (input, nonce): ((RunId, TrackId), u64),
) -> Vec<Told> {
    let wire = |(line, channel): (u8, &u16)| Wire {
        line: Index::new(line),
        source: Index::new(0),
        channel: Index::new(*channel),
    };
    let recipe = Recipe {
        kind: Arc::new(kind.clone()),
        params: params.to_vec(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: "decoder-1".to_owned(),
        wires: (0_u8..).zip(channels).map(wire).collect(),
    };
    let (run, track) = input;
    let mut pass = Pass::begin(captures, &recipe, (run, &[track]), nonce).expect("it begins");
    let output = pass.run();
    while !pass.step(None).expect("it reads").all {}
    pass.finish().expect("it ends");
    let described = captures.store().described(output).expect("the run reads");
    let held = captures.store().read_run(output).expect("the run reads");
    let mut told = Vec::new();
    for def in described.tracks.values() {
        let track = track_def_id(def);
        let chain = held.chain_of(track);
        let reads = chain.event_reads(track).expect("the track reads");
        for item in reads.iter_items(0..reads.end_ordinal()) {
            let item = item.expect("it reads");
            told.push((def.label.clone(), item.start, item.end, item.payload));
        }
    }
    told
}

/// What a decoder makes of `signal` in one form, which has to be what it makes of the other.
fn alike(signal: &Signal<'_>, decoder: (&DecoderKind, &[u8]), channels: &[u16]) -> Vec<Told> {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let bits = decoded(&captures, decoder, channels, (signal.as_bits(&captures), 3));
    let bank = decoded(&captures, decoder, channels, (signal.as_bank(&captures), 4));
    assert_eq!(bits, bank, "both forms tell the same");
    bits
}

#[test]
fn a_uart_is_decoded_alike_off_bits_and_off_a_bank() {
    let sent = crate::uart_lines::sent;
    let stretches = [sent(b"ok\n"), sent(b"after lost time")];
    let params = UartParams { baud: Fixed::new(1_000_000), ..UartParams::default() }.encode();
    let signal = Signal { channels: 2, stretches: &stretches };
    let told = alike(&signal, (&sw_decode_uart_lines::DECODER, &params), &[1]);
    assert!(told.len() >= b"ok\nafter lost time".len(), "an item for each character: {told:?}");
}

#[test]
fn spi_is_decoded_alike_off_bits_and_off_a_bank() {
    let transfer = crate::logic::transfer;
    let stretches = [transfer(&[0x9F, 0x00, 0x00], &[0xFF, 0xEF, 0x40]), transfer(&[0xA5], &[0x5A])];
    let signal = Signal { channels: 4, stretches: &stretches };
    let told = alike(&signal, (&sw_decode_spi::DECODER, &SpiParams::default().encode()), &[0, 1, 2, 3]);
    assert!(told.len() >= stretches.len(), "an item for each transfer: {told:?}");
}

#[test]
fn i2c_is_decoded_alike_off_bits_and_off_a_bank() {
    let call = |bytes: &[u8]| {
        let mut pins = Pins::rest();
        pins.start();
        for byte in bytes {
            pins.byte(*byte, true);
        }
        pins.stop();
        pins.levels
    };
    let stretches = [call(&[0x90, 0x01, 0x80]), call(&[0xA0, 0x10])];
    let signal = Signal { channels: 2, stretches: &stretches };
    let told = alike(&signal, (&sw_decode_i2c_lines::DECODER, &I2cParams::default().encode()), &[0, 1]);
    assert!(told.len() >= stretches.len(), "an item for each call: {told:?}");
}
