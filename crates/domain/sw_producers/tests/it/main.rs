//! The producers over a store: a result follows its input while the input is still written.

mod computed;
mod edge;

use std::sync::Arc;
use sw_capture::eventfull_store::{Catalogue, RunOptions, Store};
use sw_capture::{Captures, EventsTrack, Tick, TrackHints};
use sw_producers::rate::{Rate, RateSettings};
use sw_session_clock::SessionClock;
use ww_self::signature::no_resolve;
use ww_si::Nanos;

/// A track of text items.
const TEXT: EventsTrack<'static> = EventsTrack {
    label: "text",
    dimensions: &[],
    item_crate: sw_items::ITEMS_VERSION,
    item_path: "Text",
    item_wire: sw_items::WIRE,
    spans: false,
};

/// Events of the input, a millisecond apart.
const EVENTS: i64 = 40;

/// A rate begun while its input is written reads, step by step, what the input sealed after it began.
#[test]
fn a_follow_reads_what_its_input_seals_after_it_began() {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let store: &Arc<Store> = captures.store();
    let mut capture = captures.begin(7).expect("a run");
    let (track, mut writer) = capture.add_events(&TEXT, TrackHints::default()).expect("a track");
    let push = |writer: &mut sw_capture::eventfull_store::EventsWriter, events: core::ops::Range<i64>| {
        for at in events {
            writer.push(Tick(at * 1_000_000), Tick(at * 1_000_000), 0, &[]).expect("an event");
        }
        writer.seal().expect("sealed");
    };
    push(&mut writer, 0..EVENTS / 2);
    let settings = RateSettings::every(Nanos::new(10_000_000), Nanos::new(10_000_000));
    let options = RunOptions { nonce: 8, ..RunOptions::deterministic() };
    let mut rate = Rate::begin(store, (capture.id(), track), (&settings, options), (None, &no_resolve)).expect("the rate");
    let early = rate.step().expect("a step");
    assert_eq!((early.read.get(), early.sealed.get()), (20, 20), "the events sealed before it began");
    push(&mut writer, EVENTS / 2..EVENTS);
    let late = rate.step().expect("a step");
    assert_eq!((late.read.get(), late.sealed.get()), (40, 40), "the events sealed after it began");
    drop(writer);
    capture.close().expect("the input closed");
    rate.finish().expect("the rate closed");
}

/// A result kept back holds its items and still shows nowhere, closed or not, until its run is shown.
#[test]
fn a_result_kept_back_stays_off_the_timeline_until_it_is_shown() {
    let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let store: &Arc<Store> = captures.store();
    let mut capture = captures.begin(7).expect("a run");
    let (track, mut writer) = capture.add_events(&TEXT, TrackHints::default()).expect("a track");
    for at in 0..EVENTS {
        writer.push(Tick(at * 1_000_000), Tick(at * 1_000_000), 0, &[]).expect("an event");
    }
    writer.seal().expect("sealed");
    let settings = RateSettings::every(Nanos::new(10_000_000), Nanos::new(10_000_000));
    let options = RunOptions { nonce: 8, kept_back: true, ..RunOptions::deterministic() };
    let mut rate = Rate::begin(store, (capture.id(), track), (&settings, options), (None, &no_resolve)).expect("the rate");
    rate.step().expect("a step");
    let (run, result) = (rate.run(), rate.track());
    let mut lanes = Catalogue::new();
    lanes.refresh(store, &[]).expect("the lanes");
    assert!(lanes.tracks().get(track).is_some(), "the events being written have a lane");
    assert!(lanes.tracks().get(result).is_none(), "the result being written has none");
    let (_, written) = rate.finish().expect("the rate closed");
    assert!(written > 0, "it holds the rate");
    assert!(store.layers(result).is_empty(), "and shows nowhere");
    captures.show(run).expect("shown");
    assert_eq!(store.layers(result).len(), 1, "until the caller shows it");
}
