//! The levels of pins as a format is given them: the changes merged by time, not recorded where nothing tells them (GPIO-3).

use crate::{BUILT_IN_CSV, clipboard, origin, refused};
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::{Capture, Captures, EventsTrack, Tick, TickSpan, TrackHints};
use sw_describe::Describers;
use sw_export::api::Level::{self, High, Low, NotRecorded};
use sw_export::api::{DataOwned, ShapeOwned};
use sw_export::{Modules, offers, open, text};
use sw_exports_api::{ExportKind, ExportWhatOwned, LevelsExportOwned};
use sw_session_clock::SessionClock;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent::{self, FallingEdge, RisingEdge};
use ww_si::Nanos;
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
