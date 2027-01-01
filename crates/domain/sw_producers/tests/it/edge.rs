//! How far a result still written is complete (TL-300): the edge its run says after each step never lies before an
//! item written, nor after one still to come.

use eventfull_core::{FrameType, KEY_PATH, Key, SNAPSHOT_API_HASH, SNAPSHOT_BUNDLE};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use sw_capture::eventfull_store::{EventsWriter, RunOptions, Store};
use sw_capture::{Capture, Captures, EventsTrack, RunId, SeriesTrack, Tick, TrackHints, TrackId};
use sw_producers::bursts::{Bursts, BurstsSettings, Hysteresis};
use sw_producers::filter::{Filter, FilterSettings};
use sw_producers::heat_map::{HeatMap, HeatMapSettings};
use sw_producers::operator::{Operator, OperatorSettings};
use sw_producers::rate::{Rate, RateSettings};
use sw_session_clock::SessionClock;
use wire_weaver::shrink_wrap::SerializeShrinkWrap as _;
use ww_self::signature::no_resolve;
use ww_si::{Magnitude, Micros, Nanos};
use ww_tape::Element;

/// A track of items with a number a filter and a heat map read, of a type eventfull itself defines.
fn keys() -> EventsTrack<'static> {
    EventsTrack {
        label: "keys",
        dimensions: &[],
        item_crate: eventfull_core::crate_version(),
        item_path: KEY_PATH,
        item_wire: eventfull_core::VERSION,
        spans: false,
    }
}

/// A millisecond on the session's clock.
const MS: i64 = 1_000_000;
/// The window of the rate and the heat map.
const WINDOW: Nanos<u64> = Nanos::new(10_000_000);

/// A store in memory with a run being written.
fn recording() -> (Captures, Capture) {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory").carrying(
        eventfull_core::crate_version(),
        &SNAPSHOT_API_HASH,
        SNAPSHOT_BUNDLE,
    );
    let capture = captures.begin(7).expect("a run");
    (captures, capture)
}

/// The options of the result's run.
fn options() -> RunOptions {
    RunOptions { nonce: 8, ..RunOptions::deterministic() }
}

/// Writes an item of number 0 or 1 at each of `at`, in milliseconds, and seals them.
fn push(writer: &mut EventsWriter, at: core::ops::Range<i64>) {
    for ms in at {
        let item = Key {
            run: RunId { record: [1; 16], nonce: 1 },
            item: u64::from(ms % 2 == 1),
            frame_type: FrameType::Idr,
            ordinal: None,
        };
        let mut buf = [0; 64];
        let bytes = item.to_ww_bytes(&mut buf).expect("an item fits");
        writer.push(Tick(ms * MS), Tick(ms * MS), 0, bytes).expect("an event");
    }
    writer.seal().expect("sealed");
}

/// The edge `run` said on its input's clock.
fn edge(store: &Store, run: RunId) -> Option<Tick> {
    let timeline = store.timeline().expect("a timeline");
    timeline.progress(run).expect("a result being written").edge
}

/// Where the last item of `track` that readers find starts.
fn last_item(store: &Store, (run, track): (RunId, TrackId)) -> Option<Tick> {
    let held = store.read_run(run).expect("the result reads");
    held.chain_of(track).sealed_end(track).expect("its end").last_tick.map(Tick)
}

#[test]
fn a_rate_is_complete_a_window_before_the_last_event_read() {
    let (captures, mut capture) = recording();
    let store: &Arc<Store> = captures.store();
    let (track, mut writer) = capture.add_events(&keys(), TrackHints::default()).expect("a track");
    push(&mut writer, 0..20);
    let settings = RateSettings::every(WINDOW, WINDOW);
    let mut rate = Rate::begin(store, (capture.id(), track), (&settings, options()), (None, &no_resolve)).expect("the rate");
    assert_eq!(edge(store, rate.run()), None, "nothing read yet");
    rate.step().expect("a step");
    assert_eq!(edge(store, rate.run()), Some(Tick(9 * MS)), "the window from 10 ms waits for the event at 20 ms");
    assert_eq!(last_item(store, (rate.run(), rate.track())), Some(Tick(0)), "the window from 0 is written");

    push(&mut writer, 20..21);
    rate.step().expect("a step");
    assert_eq!(edge(store, rate.run()), Some(Tick(10 * MS)), "that window is written, and not hidden");
    assert_eq!(last_item(store, (rate.run(), rate.track())), Some(Tick(10 * MS)), "at its start");
    let share = store.timeline().expect("a timeline").progress(rate.run()).expect("written").fraction();
    assert!((0.45..0.55).contains(&share), "10 of 20 ms: {share}");
}

#[test]
fn a_heat_map_is_complete_up_to_the_middle_of_its_last_window() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (track, mut writer) = capture.add_events(&keys(), TrackHints::default()).expect("a track");
    push(&mut writer, 0..20);
    let settings = HeatMapSettings::of("item", (0, 1, 2), (WINDOW, WINDOW));
    let mut map = HeatMap::begin(store, (capture.id(), track), (&settings, options()), (None, &no_resolve)).expect("the heat map");
    map.step().expect("a step");
    assert_eq!(map.written(), 1, "the window from 0");
    assert_eq!(edge(store, map.run()), Some(Tick(14 * MS)), "the next step's tick is 15 ms");
    push(&mut writer, 20..21);
    map.step().expect("a step");
    assert_eq!(map.written(), 2, "the window from 10 ms");
    assert_eq!(edge(store, map.run()), Some(Tick(15 * MS)), "its step is not hidden");
}

#[test]
fn a_filter_is_complete_up_to_the_last_event_read() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (track, mut writer) = capture.add_events(&keys(), TrackHints::default()).expect("a track");
    push(&mut writer, 0..19);
    let mut filter = Filter::begin(store, (capture.id(), track), (&odd(), options()), (None, &no_resolve)).expect("the filter");
    filter.step().expect("a step");
    assert_eq!(last_item(store, (filter.run(), filter.track())), Some(Tick(17 * MS)), "the odd items pass");
    assert_eq!(edge(store, filter.run()), Some(Tick(18 * MS)), "the one after was read too");
    let share = store.timeline().expect("a timeline").progress(filter.run()).expect("written").fraction();
    assert!(share > 0.99, "all of the input is read: {share}");
}

/// The settings of a filter that passes the odd items.
fn odd() -> FilterSettings {
    FilterSettings::of(eventfull_filter::FilterOwned { field: "item".to_owned(), above: Some(0.5), below: None })
}

#[test]
fn a_result_over_a_closed_input_counts_the_events_that_came_late() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (track, mut writer) = capture.add_events(&keys(), TrackHints::default()).expect("a track");
    push(&mut writer, 0..20);
    // before the newest item that is sealed: the store keeps it beside the run
    push(&mut writer, 5..6);
    let input = capture.id();
    drop(writer);
    capture.close().expect("the input closed");
    let mut filter = Filter::begin(store, (input, track), (&odd(), options()), (None, &no_resolve)).expect("the filter");
    let read = filter.step().expect("a step").read;
    assert_eq!(read.get(), 21, "the late one is read in its place");
    assert_eq!(edge(store, filter.run()), Some(Tick(19 * MS)), "up to the last event");
}

#[test]
fn a_filter_found_again_counts_the_late_events_it_copied() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (track, mut writer) = capture.add_events(&keys(), TrackHints::default()).expect("a track");
    push(&mut writer, 0..20);
    let mut filter = Filter::begin(store, (capture.id(), track), (&odd(), options()), (None, &no_resolve)).expect("the filter");
    filter.step().expect("a step");
    push(&mut writer, 5..6);
    filter.step().expect("a step");
    assert_eq!(
        edge(store, filter.run()),
        Some(Tick(19 * MS)),
        "the late one is counted apart while the input is written"
    );
    assert_eq!(filter.written(), 11, "ten odd items, and the late one");
    let run = filter.run();
    let (_, written) = filter.finish().expect("the filter closed");
    assert_eq!(written, 11);
    assert_eq!(Filter::of_run(store, run).expect("its record reads").written, 11);
}

/// A series of one channel sampled at 1 kHz.
const SERIES: SeriesTrack<'static> = SeriesTrack {
    label: "adc",
    dimensions: &[],
    channels: NonZeroU16::MIN,
    element: Element::I16,
    rate: NonZeroU32::new(1_000).expect("not 0"),
    scale: Magnitude::ONE,
};

#[test]
fn an_operator_is_complete_up_to_the_last_sample_read() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (track, mut writer) = capture.add_series(&SERIES, Tick(0), TrackHints::default()).expect("a track");
    writer.push_samples(&[0_i16; 20]).expect("written");
    let mut channel =
        Operator::begin(store, (capture.id(), track), (&OperatorSettings::channel(0), options()), None).expect("the operator");
    channel.step().expect("a step");
    assert_eq!(edge(store, channel.run()), Some(Tick(19 * MS)), "20 samples, a millisecond apart");
    writer.push_samples(&[0_i16; 5]).expect("written");
    channel.step().expect("a step");
    assert_eq!(edge(store, channel.run()), Some(Tick(24 * MS)), "the edge follows");
}

#[test]
fn bursts_are_complete_up_to_where_an_open_one_may_start() {
    let (captures, mut capture) = recording();
    let store = captures.store();
    let (track, mut writer) = capture.add_series(&SERIES, Tick(0), TrackHints::default()).expect("a track");
    let quiet = |count: usize| vec![0_i16; count];
    let loud = |pairs: usize| [20_000_i16, -20_000].repeat(pairs);
    let settings = BurstsSettings {
        short: Micros::new(2_000),
        level: Some(Hysteresis::db(-20, -26)),
        ratio: None,
        gap: Micros::new(5_000),
        longest: Micros::new(100_000),
        fft: 16,
        ..BurstsSettings::default()
    };
    let mut bursts = Bursts::begin(store, (capture.id(), track), (settings, options()), None).expect("the bursts");
    // a tone that still sounds at 230 ms
    writer.push_samples(&[quiet(200), loud(15)].concat()).expect("written");
    bursts.step().expect("a step");
    assert_eq!(bursts.found(), 0, "the burst from 200 ms is open");
    assert_eq!(
        edge(store, bursts.run()),
        Some(Tick(121 * MS)),
        "229 ms less the longest burst and half a frame, 108 ms"
    );

    writer.push_samples(&quiet(60)).expect("written");
    bursts.step().expect("a step");
    assert_eq!(bursts.found(), 1, "the burst ended");
    let held = store.read_run(bursts.run()).expect("the result reads");
    let end = held.chain_of(bursts.track()).sealed_end(bursts.track()).expect("its end").latest_end;
    let edge = edge(store, bursts.run()).expect("an edge");
    assert_eq!(Some(edge.0 + 1), end, "the burst written is not hidden, and the next may start at its end");
}
