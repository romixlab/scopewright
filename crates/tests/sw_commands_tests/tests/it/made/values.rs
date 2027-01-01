//! `capture.values_at` (TL-382): what many tracks say at one time, and why one says nothing.

use super::samples::{fill, sampled, series};
use super::{append, finish, item, make, name, track, tracks, volts, when, words};
use crate::Bench;
use crate::session::refused;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, TrackRef};
use sw_capture_api::{
    Capture as _, CaptureError, HeldValueOwned, MADE_TRACKS_MAX, TrackKind, TrackValueOwned, VALUES_PAGE_MAX, ValueAtOwned,
    ValueNumberOwned, ValuesPageOwned, ValuesQueryOwned,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// Nanoseconds in a millisecond.
const MS: i64 = 1_000_000;
/// Tracks of a project far larger than a page.
const MANY: usize = 1_000;

async fn asked(bench: &Bench, tracks: &[TrackRef], at: i64, after: Option<TrackRef>) -> Result<ValuesPageOwned, CallError<CaptureError>> {
    let query = ValuesQueryOwned {
        tracks: MaxLen::new(tracks.to_vec()).expect("a call's worth"),
        at: when(at),
        after,
        limit: 100,
    };
    bench.served.capture().values_at(&Bench::agent(), query).await
}

/// What `track` alone says at `at` ns.
async fn said_at(bench: &Bench, track: TrackRef, at: i64) -> ValueAtOwned {
    let page = asked(bench, &[track], at, None).await.expect("readable");
    let [value] = page.values.as_slice() else {
        panic!("one track: {page:?}")
    };
    assert_eq!((value.track, page.next), (track, None), "the track asked for, and no page after it");
    value.value.clone()
}

fn held(value: ValueAtOwned) -> HeldValueOwned {
    match value {
        ValueAtOwned::Held(held) => held,
        other => panic!("no value: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_series_says_its_value_when_the_next_is_due_and_where_it_has_a_gap() {
    let bench = Bench::new();
    let rail = make(&bench, tracks(None, vec![series("rail", "V", sampled(10 * MS, "1 ms", 1))])).await[0];
    fill(&bench, rail, &[1.0, 3.25], None).await.expect("two");
    fill(&bench, rail, &[2.0], Some(when(20 * MS))).await.expect("one after a gap");

    assert_eq!(said_at(&bench, rail, 9 * MS).await, ValueAtOwned::BeforeFirst { first: when(10 * MS) });
    let second = held(said_at(&bench, rail, 11 * MS).await);
    assert_eq!((second.since, second.due), (when(11 * MS), Some(when(12 * MS))), "a period on");
    assert_eq!(second.number, Some(ValueNumberOwned { number: 3.25, unit: name("V"), uncertainty: None }));
    let gap = ValueAtOwned::Gap { from: when(11 * MS), to: Some(when(20 * MS)) };
    assert_eq!(said_at(&bench, rail, 15 * MS).await, gap, "as the lane, which shows nothing there");
    let last = held(said_at(&bench, rail, 90 * MS).await);
    assert_eq!(
        (last.line.as_str(), last.due),
        ("2 V", Some(when(21 * MS))),
        "held past its time, on a run still open"
    );
}

#[tokio::test(start_paused = true)]
async fn a_state_holds_since_its_change_and_ends_with_its_recording() {
    let bench = Bench::new();
    let asked_for = vec![track("mode", TrackKind::State, ""), track("quiet", TrackKind::State, "")];
    let made = make(&bench, tracks(None, asked_for)).await;
    append(&bench, made[0], vec![item(10 * MS, words("idle")), item(20 * MS, words("busy"))])
        .await
        .expect("in order");
    let busy = held(said_at(&bench, made[0], 25 * MS).await);
    assert_eq!((busy.line.as_str(), busy.since), ("busy", when(20 * MS)));
    assert_eq!((busy.number, busy.due), (None, None), "a word is no number, and a state has no pace");
    assert_eq!(said_at(&bench, made[1], 25 * MS).await, ValueAtOwned::Empty);

    tokio::time::advance(Duration::from_millis(30)).await;
    finish(&bench, made[0]).await.expect("it ends");
    assert_eq!(held(said_at(&bench, made[0], 30 * MS).await).line.as_str(), "busy", "to the end of its run");
    assert_eq!(said_at(&bench, made[0], 31 * MS).await, ValueAtOwned::Ended { at: when(30 * MS) });
}

#[tokio::test(start_paused = true)]
async fn tracks_are_answered_in_the_order_named_once_each_and_a_gone_one_apart() {
    let bench = Bench::new();
    let asked_for = ["a", "b"].map(|called| track(called, TrackKind::State, "V")).to_vec();
    let made = make(&bench, tracks(None, asked_for)).await;
    append(&bench, made[0], vec![item(0, volts(1.0))]).await.expect("in order");
    let gone = TrackRef { run: RunId { record: [9; 16], nonce: 9 }, track: made[0].track };
    let page = asked(&bench, &[made[1], gone, made[0], made[1]], MS, None).await.expect("readable");
    let order: Vec<_> = page.values.iter().map(|value| value.name.as_str()).collect();
    assert_eq!((order, page.gone.as_slice()), (vec!["b", "a"], &[gone][..]));

    let strange = refused(asked(&bench, &[made[0]], MS, Some(made[1])).await);
    assert_eq!(
        strange,
        Some(CaptureError::Lookup { lookup: LookupError::UnknownTrack }),
        "a cursor of another list"
    );
}

/// The values of `tracks` over all pages, and how many pages they took.
async fn all(bench: &Bench, tracks: &[TrackRef], at: i64) -> (Vec<TrackValueOwned>, usize) {
    let (mut values, mut after, mut pages) = (Vec::new(), None, 0);
    loop {
        let page = asked(bench, tracks, at, after).await.expect("readable");
        assert!(page.values.len() <= VALUES_PAGE_MAX, "a page is bounded");
        values.extend(page.values.into_inner());
        pages += 1;
        after = page.next;
        if after.is_none() {
            return (values, pages);
        }
        assert!(pages <= MANY, "each page goes on");
    }
}

#[tokio::test(start_paused = true)]
async fn a_thousand_tracks_are_read_page_by_page() {
    let bench = Bench::new();
    let mut made = Vec::new();
    while made.len() < MANY {
        let more = (made.len()..MANY).take(MADE_TRACKS_MAX);
        let run = make(&bench, tracks(None, more.map(|nth| track(&format!("t{nth}"), TrackKind::State, "V")).collect())).await;
        for (nth, track) in (made.len()..).zip(&run) {
            append(&bench, *track, vec![item(0, volts(nth as f64))]).await.expect("in order");
        }
        finish(&bench, run[0]).await.expect("it ends");
        made.extend(run);
    }

    let (every, pages) = all(&bench, &[], 0).await;
    assert!(pages >= MANY / VALUES_PAGE_MAX, "{pages} pages");
    let (named, _) = all(&bench, &made, 0).await;
    assert_eq!(every.len(), MANY, "no track is left out or told twice");
    assert_eq!(named, every, "named in the order they are listed, they say the same");
    let numbers: Vec<_> = named.into_iter().map(|value| held(value.value).number.map(|number| number.number)).collect();
    let expected: Vec<_> = (0..MANY).map(|nth| Some(nth as f64)).collect();
    assert_eq!(numbers, expected, "each its own");
}
