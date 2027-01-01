//! A decoder of lines over a bank of signals, beside a lane of bits: both forms give it the same, and what only a bank holds,
//! levels that are neither 0 nor 1, signals of several wires and changes within a tick, it reads as it should.

use crate::lines::{Lanes, recipe, told, wire};
use crate::{LATER, read_all, texts};
use core::slice::from_ref;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{BankOptions, BankWriter, Instants};
use sw_capture::{Capture, Captures, DEVICE_DIMENSION, RunId, Tick, TrackId};
use sw_decode::{DecodeError, Pass, Source, WireError, channels_of, find_inputs, items_held, lines_behind, ports_for};
use sw_decode_api::{ItemType, Port};
use sw_session_clock::SessionClock;
use ww_api::prelude::UNib32;
use ww_si::{Count, Nanos};
use ww_tape::bank::{LevelsDefOwned, SignalDefOwned, SignalLevels};
use ww_tape::levels::{GapCause, Planes, Strength};
use ww_tape::{DimensionOwned, ItemsOwned, Segment, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat, track_key};

/// A run with a bank.
struct Bank {
    captures: Captures,
    capture: Capture,
    track: TrackId,
    writer: BankWriter,
}

impl Bank {
    /// A bank of signals of nine levels with `widths` wires, which begins at `begin`.
    fn new(widths: &[u32], begin: i64) -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (writer, clock) = capture.writer();
        let signal = |width: &u32| SignalDefOwned {
            width: UNib32(*width),
            levels: SignalLevels::Nine,
            type_name: String::new(),
            value_names: UNib32(0),
        };
        let def = TrackDefOwned {
            number: TrackNum::new(1),
            key: track_key(1, &[Segment::Name("bank")]),
            clock,
            dimensions: vec![DimensionOwned { name: DEVICE_DIMENSION.into(), value: "la0".into() }],
            items: ItemsOwned::RawBytes,
            label: "bank".into(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Levels(LevelsDefOwned {
                signals: widths.iter().map(signal).collect(),
                scopes: Vec::new(),
                names: Vec::new(),
                value_names: Vec::new(),
                early: 0,
            }),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        };
        let options = BankOptions { instants: Instants::Every, ..BankOptions::default() };
        let writer = writer.add_bank_track(&def, Tick(begin), options).expect("a bank");
        Self { captures, capture, track: track_def_id(&def), writer }
    }

    fn set(&mut self, at: i64, signal: u32, value: u64) {
        self.writer.push_word(signal, Tick(at), value).expect("in order");
    }

    /// Every change before `to` is in.
    fn hold(&mut self, to: i64) {
        self.writer.advance(Tick(to)).expect("in order");
    }

    fn close(self) -> (Captures, RunId, Vec<TrackId>) {
        let run = self.capture.id();
        drop(self.writer);
        self.capture.close().expect("the run closes");
        (self.captures, run, vec![self.track])
    }
}

#[test]
fn a_bank_reads_as_the_lane_of_bits_with_the_same_levels() {
    let mut lanes = Lanes::new(&[1_000]);
    lanes.push(0, &[0, 0, 1, 1, 3, 2]);
    let lanes = lanes.close();
    let mut bank = Bank::new(&[1, 1], 1_000);
    for (at, signal, value) in [(1_000, 0, 0), (1_000, 1, 0), (1_020, 0, 1), (1_040, 1, 1), (1_050, 0, 0)] {
        bank.set(at, signal, value);
    }
    bank.hold(1_060);
    let bank = bank.close();
    for (nonce, wires) in [
        (2, vec![wire(0, 0, 0), wire(1, 0, 1)]),
        (3, vec![wire(0, 0, 1), wire(1, 0, 0)]),
        (4, vec![wire(0, 0, 1)]),
    ] {
        assert_eq!(told(&bank, wires.clone(), nonce), told(&lanes, wires, nonce));
    }
}

#[test]
fn channels_count_through_the_wires_of_the_signals() {
    let mut bank = Bank::new(&[1, 8, 1], 0);
    for (signal, value) in [(0, 0), (1, 0b1000_0000), (2, 0)] {
        bank.set(0, signal, value);
    }
    bank.set(10, 1, 0b0000_0001);
    bank.set(20, 2, 1);
    // a wire no line is read from
    bank.set(30, 1, 0b0000_0011);
    bank.hold(40);
    let run = bank.close();
    assert_eq!(told(&run, vec![wire(0, 0, 1), wire(1, 0, 8)], 2), ["0 is 10", "10 01"]);
    assert_eq!(told(&run, vec![wire(0, 0, 9), wire(1, 0, 1)], 3), ["0 is 00", "10 10", "20 11"]);
    let (captures, run, tracks) = run;
    let begun = Pass::begin(&captures, &recipe(vec![wire(0, 0, 10)]), (run, &tracks), 4);
    assert!(matches!(begun, Err(DecodeError::Wires(WireError::NoChannel { .. }))), "{begun:?}");
}

/// The codes of ww_tape's planes, from value to special, for one wire.
fn push(bank: &mut Bank, at: i64, [value, other, weak, special]: [u64; 4]) {
    let levels = Planes {
        value: from_ref(&value),
        other: Some(from_ref(&other)),
        strength: Some(Strength { weak: from_ref(&weak), special: from_ref(&special) }),
    };
    bank.writer.push(0, &[at], levels).expect("in order");
}

#[test]
fn a_level_that_is_neither_0_nor_1_is_not_known_and_a_weak_one_is() {
    let mut bank = Bank::new(&[1, 1], 0);
    bank.set(0, 0, 0);
    bank.set(0, 1, 1);
    // X, then H, then L
    push(&mut bank, 10, [1, 1, 0, 0]);
    push(&mut bank, 20, [1, 0, 1, 0]);
    push(&mut bank, 30, [0, 0, 1, 0]);
    // 0 after L is no change to a decoder
    push(&mut bank, 40, [0, 0, 0, 0]);
    bank.hold(50);
    let run = bank.close();
    assert_eq!(told(&run, vec![wire(0, 0, 0), wire(1, 0, 1)], 2), ["0 is 10", "10 10 unknown 01", "20 11", "30 10"]);
}

#[test]
fn changes_within_a_tick_are_one_change() {
    let mut bank = Bank::new(&[1], 0);
    for (at, value) in [(0, 0), (10, 1), (10, 0), (20, 1), (20, 0), (20, 1)] {
        bank.set(at, 0, value);
    }
    bank.hold(30);
    assert_eq!(told(&bank.close(), vec![wire(0, 0, 0)], 2), ["0 is 00", "20 01"]);
}

#[test]
fn a_gap_of_a_signal_is_a_gap_of_the_lines_read_from_it_alone() {
    let mut bank = Bank::new(&[1, 1], 0);
    bank.set(0, 0, 1);
    bank.set(0, 1, 0);
    bank.writer.gap(0, Tick(10), GapCause::LOST).expect("a gap");
    bank.set(20, 1, 1);
    bank.set(30, 0, 1);
    bank.hold(40);
    let run = bank.close();
    assert_eq!(told(&run, vec![wire(0, 0, 0)], 2), ["0 is 01", "10 to 30 unknown", "30 is 01"]);
    assert_eq!(told(&run, vec![wire(0, 0, 1)], 3), ["0 is 00", "20 01"]);
}

#[test]
fn a_bank_that_grows_is_read_on_from_where_it_was() {
    let mut bank = Bank::new(&[1], 0);
    bank.set(0, 0, 0);
    bank.hold(1_000);
    let (run, tracks) = (bank.capture.id(), [bank.track]);
    let mut pass = Pass::begin(&bank.captures, &recipe(vec![wire(0, 0, 0)]), (run, &tracks), 2).expect("it begins");
    let output = pass.run();
    assert_eq!(read_all(&mut pass, Some(LATER)).read, Count::new(1_000));
    bank.set(1_000, 0, 1);
    bank.hold(2_000);
    assert_eq!(items_held(&bank.captures, run, &tracks).expect("it reads"), Some(Count::new(2_000)));
    assert_eq!(read_all(&mut pass, Some(LATER)).read, Count::new(2_000));
    let behind = lines_behind(&bank.captures, (run, &tracks), Some(Nanos::new(1_500))).expect("it reads");
    assert_eq!(behind, Nanos::new(500));
    let (captures, ..) = bank.close();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    assert_eq!(texts(&captures, output), ["0 is 00", "1000 01"]);
}

#[test]
fn more_changes_than_a_batch_holds_all_arrive() {
    let mut bank = Bank::new(&[1], 0);
    for at in 0..300_000 {
        bank.set(at, 0, u64::from(at % 2 == 1));
    }
    bank.hold(300_000);
    assert_eq!(told(&bank.close(), vec![wire(0, 0, 0)], 2).len(), 300_000);
}

#[test]
fn a_bank_is_found_for_lines_and_for_no_other_input() {
    let bank = Bank::new(&[1, 8], 0);
    let run = bank.capture.id();
    let source = [Source { role: "la0".to_owned(), path: "bank".to_owned() }];
    let kind = recipe(Vec::new()).kind;
    let ports = ports_for(&kind.about, 1);
    assert_eq!(find_inputs(&bank.captures, run, (&ports, &source)).expect("it reads"), Some(vec![bank.track]));
    let text = [Port::linked("in", ItemType::of(&sw_items::ITEMS, "Text"))];
    let refused = find_inputs(&bank.captures, run, (&text, &source));
    assert!(matches!(refused, Err(DecodeError::WrongItems { .. })), "{refused:?}");
    let described = bank.captures.store().described(run).expect("it reads");
    assert_eq!(described.track_by_id(bank.track).and_then(channels_of), Some(Count::new(9)));
}
