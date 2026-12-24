//! `capture.wait_item`: the next item of a recording that passes a filter (SCR-1).

use crate::Bench;
use crate::reads::{of_text, page, query, track, unfiltered};
use crate::record::{of_pw0, record, recorded};
use core::pin::pin;
use futures_lite::future::poll_once;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LimitError, SessionTime, TapeRun, TimeRange, TrackRef};
use sw_capture_api::{Capture as _, CaptureError, Detail, ItemFilterOwned, ItemViewOwned, WAIT_MAX, WAITS_MAX, WaitSpecOwned, WaitedOwned};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};
use ww_uart::Second;

const CONSOLES: [&str; 2] = ["console[0].received", "console[1].received"];

/// Milliseconds of session time.
fn ms(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

/// A wait on `tracks` for any item from the call on, for 1 s.
fn next_of(tracks: &[TrackRef]) -> WaitSpecOwned {
    WaitSpecOwned {
        tracks: MaxLen::new(tracks.to_vec()).expect("few tracks"),
        filter: unfiltered(),
        after: None,
        at_most: Millis::new(1_000),
        detail: Detail::Line,
    }
}

/// The items whose text holds `text`.
fn holding(text: &str) -> ItemFilterOwned {
    ItemFilterOwned {
        text: Some(MaxLen::new(text.to_owned()).expect("short")),
        ..unfiltered()
    }
}

async fn wait(bench: &Bench, spec: WaitSpecOwned) -> Result<WaitedOwned, CallError<CaptureError>> {
    bench.served.capture().wait_item(&Bench::agent(), spec).await
}

/// The item a wait came to.
fn came(waited: Result<WaitedOwned, CallError<CaptureError>>) -> ItemViewOwned {
    match waited {
        Ok(WaitedOwned::Item(item)) => item,
        other => panic!("an item came: {other:?}"),
    }
}

/// A running recording of both consoles, their streams open, each with an item "hello" at 1 ms, and their tracks.
async fn recording(bench: &Bench) -> (TapeRun, [TrackRef; 2]) {
    let tape = record(bench, of_pw0(&CONSOLES)).await.expect("a tape");
    recorded(bench, tape, 0).await;
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(1)).await;
    for console in 0..CONSOLES.len() {
        bench.device.consoles()[console].receive("hello");
    }
    recorded(bench, tape, CONSOLES.len()).await;
    tokio::time::advance(Duration::from_millis(1)).await;
    (tape, [track(bench, CONSOLES[0]).await, track(bench, CONSOLES[1]).await])
}

#[tokio::test(start_paused = true)]
async fn an_item_that_comes_50_ms_later_ends_the_wait() {
    let bench = Bench::new();
    let (_, [console, _]) = recording(&bench).await;
    let feed = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        bench.device.consoles()[0].receive("ready");
    };
    let (waited, ()) = tokio::join!(wait(&bench, next_of(&[console])), feed);
    let item = came(waited);
    assert!(item.line.contains("ready"), "the item recorded before the call does not count: {item:?}");
    assert_eq!(item.item.track, console, "it says where the item is");
}

#[tokio::test(start_paused = true)]
async fn of_two_tracks_the_earliest_item_counts() {
    let bench = Bench::new();
    let (_, [first, second]) = recording(&bench).await;
    let feed = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        bench.device.consoles()[1].receive("second");
        tokio::time::sleep(Duration::from_millis(50)).await;
        bench.device.consoles()[0].receive("first");
    };
    let (waited, ()) = tokio::join!(wait(&bench, next_of(&[first, second])), feed);
    assert_eq!(came(waited).item.track, second, "its item came first, though its track is named last");
}

#[tokio::test(start_paused = true)]
async fn of_two_items_at_one_time_that_of_the_track_named_first_counts() {
    let bench = Bench::new();
    let (_, [first, second]) = recording(&bench).await;
    for named in [[first, second], [second, first]] {
        let spec = WaitSpecOwned { after: Some(ms(0)), ..next_of(&named) };
        assert_eq!(came(wait(&bench, spec).await).item.track, named[0], "both say hello at 1 ms");
    }
}

#[tokio::test(start_paused = true)]
async fn a_wait_from_an_earlier_time_answers_an_item_recorded_before() {
    let bench = Bench::new();
    let console = of_text(&bench).await;
    let spec = WaitSpecOwned {
        after: Some(ms(2)),
        filter: holding("ready"),
        ..next_of(&[console])
    };
    assert_eq!(came(wait(&bench, spec).await).at, ms(2), "an item right at the time counts");
}

#[tokio::test(start_paused = true)]
async fn a_filter_no_item_passes_times_out_and_the_next_wait_misses_none() {
    let bench = Bench::new();
    let (_, [console, _]) = recording(&bench).await;
    let spec = WaitSpecOwned {
        filter: holding("ready"),
        at_most: Millis::new(100),
        ..next_of(&[console])
    };
    let feed = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        bench.device.consoles()[0].receive("booting");
    };
    let before = tokio::time::Instant::now();
    let (waited, ()) = tokio::join!(wait(&bench, spec.clone()), feed);
    let Ok(WaitedOwned::TimedOut { until }) = waited else {
        panic!("no item passes: {waited:?}")
    };
    assert_eq!(before.elapsed(), Duration::from_millis(100), "it waits as long as it is told to");

    bench.device.consoles()[0].receive("ready");
    let again = WaitSpecOwned { after: Some(until), ..spec };
    assert!(came(wait(&bench, again).await).line.contains("ready"), "it came between the two waits");
}

/// The device times a chunk by its first byte, so one may stand before a chunk that came earlier.
#[tokio::test(start_paused = true)]
async fn an_item_that_comes_out_of_order_ends_the_wait_and_the_next_one() {
    const RX: &str = "uart[0].rx";
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&[RX])).await.expect("a tape");
    recorded(&bench, tape, 0).await;
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(5)).await;
    let uart = &bench.device.uarts()[0];
    uart.receive(Second::micro(100_000_u32), b"first");
    recorded(&bench, tape, 1).await;
    let rx = track(&bench, RX).await;
    let range = TimeRange::new(ms(0), ms(10_000)).expect("start before end");
    let first = page(&bench, query(rx, range)).await.items.first().expect("the first chunk").at;
    let after_first = |by: i64| SessionTime::new(Nanos::new(first.raw() + by * 1_000_000));
    let spec = |text, after| WaitSpecOwned {
        after: Some(after),
        filter: holding(text),
        ..next_of(&[rx])
    };
    let feed = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        uart.receive(Second::micro(300_000_u32), b"later");
        tokio::time::sleep(Duration::from_millis(50)).await;
        uart.receive(Second::micro(200_000_u32), b"ready");
    };
    let (waited, ()) = tokio::join!(wait(&bench, spec("ready", first)), feed);
    assert_eq!(came(waited).at, after_first(100), "it stands before the chunk the wait looked at last");

    let waited = wait(&bench, spec("again", first)).await;
    let Ok(WaitedOwned::TimedOut { until }) = waited else {
        panic!("no item passes: {waited:?}")
    };
    uart.receive(Second::micro(250_000_u32), b"again");
    recorded(&bench, tape, 4).await;
    let again = came(wait(&bench, spec("again", until)).await);
    assert_eq!(again.at, after_first(150), "it came between the two waits");
}

#[tokio::test(start_paused = true)]
async fn a_recording_stopped_during_the_wait_ends_it() {
    let bench = Bench::new();
    let (_, tracks) = recording(&bench).await;
    let before = tokio::time::Instant::now();
    let stop = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    };
    let (waited, ()) = tokio::join!(wait(&bench, next_of(&tracks)), stop);
    assert_eq!(waited.expect("an answer"), WaitedOwned::Ended, "no item can come any more");
    assert!(before.elapsed() < Duration::from_millis(500), "it ends with the recording, not at its limit");
}

#[tokio::test(start_paused = true)]
async fn a_stopped_recording_without_such_an_item_ends_the_wait_at_once() {
    let bench = Bench::new();
    let console = of_text(&bench).await;
    let spec = WaitSpecOwned {
        after: Some(ms(0)),
        filter: holding("panic"),
        ..next_of(&[console])
    };
    assert_eq!(wait(&bench, spec).await.expect("an answer"), WaitedOwned::Ended);
}

#[tokio::test(start_paused = true)]
async fn at_most_64_waits_run_at_once_and_a_dropped_one_gives_its_place_back() {
    let bench = Bench::new();
    let (_, [console, _]) = recording(&bench).await;
    let mut waits: Vec<_> = (0..WAITS_MAX).map(|_| Box::pin(wait(&bench, next_of(&[console])))).collect();
    for waiting in &mut waits {
        assert!(poll_once(waiting).await.is_none(), "no item came yet");
    }
    let refused = wait(&bench, next_of(&[console])).await;
    let expected = CaptureError::Limit { limit: LimitError::TooMany { max: 64 } };
    assert!(matches!(&refused, Err(CallError::Api(error)) if *error == expected), "one too many: {refused:?}");

    waits.pop();
    let mut last = pin!(wait(&bench, next_of(&[console])));
    assert!(poll_once(last.as_mut()).await.is_none(), "the dropped wait left its place");
    bench.device.consoles()[0].receive("ready");
    assert!(came(last.await).line.contains("ready"));
    for waiting in waits {
        assert!(came(waiting.await).line.contains("ready"), "each wait sees the item");
    }
}

#[tokio::test(start_paused = true)]
async fn a_wait_that_cannot_be_is_refused() {
    let bench = Bench::new();
    let console = of_text(&bench).await;
    let long = WaitSpecOwned { at_most: Millis::new(WAIT_MAX.get() + 1), ..next_of(&[console]) };
    for (spec, why) in [(long, "longer than the most"), (next_of(&[]), "without a track")] {
        let refused = wait(&bench, spec).await;
        assert!(matches!(refused, Err(CallError::Common(_))), "{why}: {refused:?}");
    }
    let mut unknown = console;
    unknown.run.nonce = unknown.run.nonce.wrapping_add(1_000);
    let refused = wait(&bench, next_of(&[unknown])).await;
    assert!(matches!(refused, Err(CallError::Api(CaptureError::Lookup { .. }))), "an unknown track: {refused:?}");
}
