//! The levels of pins as a format is given them: the changes merged by time, not recorded where nothing tells them (GPIO-3).

use crate::{BUILT_IN_CSV, clipboard, origin, refused};
use core::num::NonZeroU16;
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{BankOptions, BankWriter};
use sw_capture::{Capture, Captures, EventsTrack, Tick, TickSpan, Ticks, TrackHints};
use sw_describe::Describers;
use sw_export::api::Level::{self, High, Low, NotRecorded};
use sw_export::api::{DataOwned, ShapeOwned};
use sw_export::{Modules, offers, open, text};
use sw_exports_api::{ExportKind, ExportWhatOwned, ItemsExport, LevelsExportOwned};
use sw_session_clock::SessionClock;
use sw_track_defs::{BankSignalShape, BankTrack};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent::{self, FallingEdge, RisingEdge};
use ww_si::Nanos;
use ww_tape::bank::SignalLevels;
use ww_tape::levels::{GapCause, Planes, Strength};
use ww_version::{FullVersion, Version, WireVersion};

/// A session in memory.
fn session() -> Captures {
    Captures::in_memory(SessionClock::new([3; 16], Tick(0))).expect("a store in memory")
}

/// Writes `edges` of the pin called `name` onto a track of `run`.
fn pin(run: &mut Capture, name: &str, edges: &[(i64, IoPinEvent)]) -> TrackId {
    let track = EventsTrack {
        label: name,
        dimensions: &[("pin", name)],
        item_crate: FullVersion::new("ww_gpio", Version::new(0, 3, 0)),
        item_path: "IoPinEvent",
        item_wire: WireVersion::new(1, 0),
        spans: false,
    };
    let (id, mut writer) = run.add_events(&track, TrackHints::default()).expect("a track");
    for (at, edge) in edges {
        let bytes = edge.to_ww_bytes_owned().expect("an edge encodes");
        writer.push(Tick(*at), Tick(*at), 0, &bytes).expect("written");
    }
    id
}

/// A session with the closed run of `pins`, and their tracks.
fn closed(pins: &[(&str, &[(i64, IoPinEvent)])]) -> (Captures, Vec<TrackRef>) {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let tracks = pins.iter().map(|(name, edges)| TrackRef { run, track: pin(&mut capture, name, edges) }).collect();
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, tracks)
}

/// A session with one pin, and its track.
pub fn one_pin() -> (Captures, TrackRef) {
    let (captures, tracks) = closed(&[("NIRQ", &[(10, FallingEdge), (3_000_000, RisingEdge)])]);
    (captures, tracks[0])
}

/// The export of the levels of `tracks` from `start` to `end`, in ticks.
pub fn levels(tracks: &[TrackRef], span: Option<(i64, i64)>) -> ExportWhatOwned {
    let at = |ns: i64| SessionTime::new(Nanos::new(ns));
    ExportWhatOwned::Levels(LevelsExportOwned {
        tracks: MaxLen::new(tracks.to_vec()).expect("a few tracks"),
        span: span.map(|(start, end)| TimeRange::new(at(start), at(end)).expect("in order")),
    })
}

/// Every change of `what`, as signal, tick and level, and the end the shape names.
fn changes(captures: &Captures, what: &ExportWhatOwned) -> (Vec<(u16, i64, Level)>, i64) {
    let mut opened = open(captures, what, &origin(), &Describers::default()).expect("opens");
    let ShapeOwned::Levels { end, .. } = opened.source().track().shape else {
        panic!("levels")
    };
    let mut all = Vec::new();
    while let Some(data) = opened.source_mut().next().expect("read") {
        let DataOwned::Levels(block) = data else { panic!("levels") };
        for ((signal, tick), level) in block.signals.iter().zip(&block.ticks).zip(&block.levels) {
            all.push((*signal, *tick, *level));
        }
    }
    (all, end)
}

#[test]
fn pins_merge_by_time_and_are_not_recorded_until_their_first_edge() {
    let a = [(10, RisingEdge), (30, FallingEdge)];
    let b = [(10, FallingEdge), (20, RisingEdge), (25, RisingEdge)];
    let (captures, tracks) = closed(&[("A", &a), ("B", &b)]);
    let (given, end) = changes(&captures, &levels(&tracks, Some((0, 100))));
    // Every signal has a level at the start. The second rising edge of B changes nothing; what is after the last item
    // of a closed run is not recorded.
    let expected = [
        (0, 0, NotRecorded),
        (1, 0, NotRecorded),
        (0, 10, High),
        (1, 10, Low),
        (1, 20, High),
        (1, 26, NotRecorded),
        (0, 30, Low),
        (0, 31, NotRecorded),
    ];
    assert_eq!((given.as_slice(), end), (&expected[..], 100));
}

#[test]
fn a_level_is_not_carried_over_what_was_not_recorded() {
    let captures = session();
    let mut track = None;
    let runs = [
        (1, [(10, FallingEdge), (20, RisingEdge)], (0, 30)),
        (2, [(50, RisingEdge), (60, FallingEdge)], (45, 70)),
    ];
    for (job, edges, (start, end)) in runs {
        let mut capture = captures.begin(job).expect("a run");
        let run = capture.id();
        let id = pin(&mut capture, "A", &edges);
        track = Some(TrackRef { run, track: id });
        capture.close().expect("closed");
        let during = TickSpan::new(Tick(start), Tick(end)).expect("in order");
        captures.show_over(run, &[id], (captures.clock().key(), during)).expect("shown");
    }
    let (given, _) = changes(&captures, &levels(&[track.expect("a track")], None));
    let expected = [
        (0, 0, NotRecorded),
        (0, 10, Low),
        (0, 20, High),
        (0, 30, NotRecorded),
        (0, 50, High),
        (0, 60, Low),
    ];
    assert_eq!(given, expected);
}

#[test]
fn a_recording_that_goes_on_ends_one_tick_past_its_last_edge() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let track = pin(&mut capture, "A", &[(10, RisingEdge), (40, FallingEdge)]);
    captures.show_open(run, &[track], (captures.clock().key(), Tick(0))).expect("shown");
    let (given, end) = changes(&captures, &levels(&[TrackRef { run, track }], None));
    let expected = [(0, 0, NotRecorded), (0, 10, High), (0, 40, Low)];
    assert_eq!((given.get(..3), end), (Some(&expected[..]), 41), "{given:?}");
    assert!(given.iter().skip(3).all(|(_, tick, _)| *tick <= end), "nothing past the end: {given:?}");
    capture.close().expect("closed");
}

#[test]
fn a_span_without_an_edge_has_only_its_start_and_end() {
    let (captures, tracks) = closed(&[("A", &[(10, RisingEdge), (90, FallingEdge)])]);
    let given = changes(&captures, &levels(&tracks, Some((20, 80))));
    // The level that began before the span is not looked up.
    assert_eq!(given, (vec![(0, 20, NotRecorded)], 80));
}

#[test]
fn a_table_of_levels_has_a_row_a_change() {
    let (captures, pin) = one_pin();
    let opened = open(&captures, &levels(&[pin], None), &origin(), &Describers::default()).expect("opens");
    let text = text(opened, &clipboard()).expect("text");
    let rows: Vec<&str> = text.lines().skip(1).map(|line| line.split_once('\t').expect("a time first").1).collect();
    assert_eq!(rows.get(..2), Some(&["NIRQ\tlow", "NIRQ\thigh"][..]), "{text:?}");
}

#[test]
fn levels_are_offered_as_a_table_and_never_as_a_log_of_frames() {
    let (captures, pin) = one_pin();
    let listed = offers(&Modules::built_in().expect("built in"), &captures, pin.track);
    let of = |kind| listed.iter().find(move |offer| offer.kind == kind && offer.format.as_str() == BUILT_IN_CSV);
    assert_eq!(of(ExportKind::Levels).map(|offer| offer.off.is_none()), Some(true), "{listed:?}");
    assert_eq!(of(ExportKind::Frames).map(|offer| offer.off.is_some()), Some(true), "{listed:?}");
}

#[test]
fn a_pin_of_no_edges_and_none_are_refused() {
    let (captures, _) = one_pin();
    refused(&captures, &levels(&[], None));
}

/// Adds a bank of the clock `top.clk` and the bus `top.bus` of two wires to `run`.
fn bank(run: &mut Capture) -> (TrackId, BankWriter) {
    let signal = |name, width| BankSignalShape { scope: &["top"], name, width, levels: SignalLevels::Nine };
    let signals = [signal("clk", NonZeroU16::MIN), signal("bus", NonZeroU16::new(2).expect("not zero"))];
    let shape = BankTrack {
        label: "wave",
        dimensions: &[],
        signals: &signals,
        early: Ticks(0),
    };
    run.add_bank(&shape, (Tick(0), BankOptions::default()), TrackHints::default()).expect("a bank")
}

/// A session with one closed bank: the clock rises at 10 and falls at 20, in another chunk, the bus is 2 from 0 on and lost
/// at 30; what is known ends at 40.
fn one_bank() -> (Captures, TrackRef) {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let (track, mut writer) = bank(&mut capture);
    for (signal, at, value) in [(0, 0, 0), (1, 0, 2), (0, 10, 1)] {
        writer.push_word(signal, Tick(at), value).expect("in order");
    }
    writer.advance(Tick(15)).expect("in order");
    writer.seal().expect("a chunk");
    writer.push_word(0, Tick(20), 0).expect("in order");
    writer.gap(1, Tick(30), GapCause::LOST).expect("in order");
    writer.advance(Tick(40)).expect("in order");
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, TrackRef { run, track })
}

#[test]
fn a_bank_gives_the_levels_of_each_of_its_wires() {
    let (captures, track) = one_bank();
    let what = levels(&[track], Some((0, 40)));
    let opened = open(&captures, &what, &origin(), &Describers::default()).expect("opens");
    let ShapeOwned::Levels { signals, .. } = &opened.source().track().shape else {
        panic!("levels")
    };
    assert_eq!(signals, &["top.clk", "top.bus[0]", "top.bus[1]"]);
    let (given, end) = changes(&captures, &what);
    let expected = [
        (0, 0, Low),
        (1, 0, Low),
        (2, 0, High),
        (0, 10, High),
        (0, 20, Low),
        (1, 30, NotRecorded),
        (2, 30, NotRecorded),
        (0, 40, NotRecorded),
    ];
    assert_eq!((given.as_slice(), end), (&expected[..], 40), "the joint of two chunks is no change");
}

#[test]
fn a_span_of_a_bank_begins_with_what_its_wires_were() {
    let (captures, track) = one_bank();
    let given = changes(&captures, &levels(&[track], Some((17, 25))));
    let expected = vec![
        (0, 17, High),
        (1, 17, Low),
        (2, 17, High),
        (0, 20, Low),
        (0, 25, NotRecorded),
        (1, 25, NotRecorded),
        (2, 25, NotRecorded),
    ];
    assert_eq!(given, (expected, 25));
}

#[test]
fn a_bank_and_a_pin_merge_by_time() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let pin = pin(&mut capture, "A", &[(5, RisingEdge), (40, FallingEdge)]);
    let (track, mut writer) = bank(&mut capture);
    writer.push_word(0, Tick(7), 1).expect("in order");
    writer.advance(Tick(40)).expect("in order");
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let asked = [TrackRef { run, track: pin }, TrackRef { run, track }];
    let (given, _) = changes(&captures, &levels(&asked, Some((0, 30))));
    assert_eq!(given.get(4..6), Some(&[(0, 5, High), (1, 7, High)][..]), "after the four at the start: {given:?}");
}

#[test]
fn a_wire_that_is_neither_0_nor_1_is_not_recorded_and_a_weak_one_is_its_level() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let (track, mut writer) = bank(&mut capture);
    let unknown = Planes { value: &[1], other: Some(&[1]), strength: None };
    let weak = Planes {
        value: &[1],
        other: None,
        strength: Some(Strength { weak: &[1], special: &[0] }),
    };
    writer.push(0, &[0], unknown).expect("an X");
    writer.push(0, &[10], weak).expect("an H");
    writer.advance(Tick(20)).expect("in order");
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let (given, _) = changes(&captures, &levels(&[TrackRef { run, track }], Some((0, 15))));
    let of_clock: Vec<_> = given.iter().filter(|(signal, ..)| *signal == 0).copied().collect();
    assert_eq!(of_clock.get(..2), Some(&[(0, 0, NotRecorded), (0, 10, High)][..]));
}

#[test]
fn a_bank_is_offered_as_a_dump_and_as_a_table_of_its_changes() {
    let (captures, track) = one_bank();
    let listed = offers(&Modules::built_in().expect("built in"), &captures, track.track);
    let of = |kind, ends: &str| {
        listed
            .iter()
            .any(|offer| offer.kind == kind && offer.format.as_str().ends_with(ends) && offer.off.is_none())
    };
    assert!(
        of(ExportKind::Levels, "vcd") && of(ExportKind::Levels, "csv") && of(ExportKind::Items, "csv"),
        "{listed:?}"
    );

    let items = ExportWhatOwned::Items(ItemsExport { track, span: None });
    let opened = open(&captures, &items, &origin(), &Describers::default()).expect("opens");
    let text = text(opened, &clipboard()).expect("text");
    let rows: Vec<&str> = text.lines().skip(1).map(|line| line.split('\t').nth(1).expect("the line of a change")).collect();
    assert_eq!(rows, ["top.clk=0", "top.bus=0x2", "top.clk=1", "top.clk=0"], "{}", text.as_str());
}
