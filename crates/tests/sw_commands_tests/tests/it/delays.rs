//! How far what is drawn of a source is behind (REC-26): the parts as the command tells them, and the track beside the
//! recording. The time is the test's: it goes on only where a test says so.

use crate::Bench;
use crate::record::{TURNS_MAX, of_pw0, record, sources, track};
use crate::sources::sources as listed;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{SourceRefOwned, TapeRun, TrackRef};
use sw_capture::{Tick, TickSpan};
use sw_capture_api::{Capture as _, CaptureState};
use sw_delay::Frame;
use sw_session_api::{Session as _, SourceDelayOwned, Sources as _};
use wire_weaver::by_path::decode;
use ww_si::prefix::Micro;
use ww_si::units::Second;
use ww_si::{Fixed, Micros};

/// A source that tells no time of the device.
const TEXT: &str = "console[0].received";
/// The source of its delay.
const TEXT_DELAY: &str = "console[0].received (how far behind)";

fn source(path: &str) -> SourceRefOwned {
    sources("pw0", &[path]).into_inner().remove(0)
}

/// Lets everything run that has something to do now.
async fn turns() {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
}

async fn passes(millis: u64) {
    tokio::time::advance(Duration::from_millis(millis)).await;
    turns().await;
}

/// The device sends a line now, and a frame draws it `after` milliseconds later.
async fn sends_and_draws(bench: &Bench, after: u64) {
    bench.device.consoles()[0].receive("a line");
    turns().await;
    passes(after).await;
    let now = Tick(bench.commands.now().raw());
    let span = TickSpan::new(Tick(0), now).expect("a span");
    bench.commands.captures().delays().drawn(Frame { begun: now, done: now, span }, |_| true);
}

async fn delays(bench: &Bench) -> Vec<SourceDelayOwned> {
    let delays = bench.served.session().sources().delays(&Bench::agent()).await;
    delays.expect("the delays are told").into_inner()
}

/// The values of the delay's track in the run `at`, in microseconds.
fn values(bench: &Bench, at: TapeRun, known: &[TrackRef]) -> Vec<i64> {
    let of_delay = tracks(bench, at).into_iter().find(|track| !known.contains(track)).expect("the delay has a track");
    let micros = |bytes: &[u8]| decode::<Fixed<Second, Micro, i64>>(bytes).expect("a time").get();
    track(bench, of_delay).0.iter().map(|(_, value)| micros(value)).collect()
}

/// The tracks of the run `at`.
fn tracks(bench: &Bench, at: TapeRun) -> Vec<TrackRef> {
    let captures = bench.commands.captures();
    let snapshot = captures.store().snapshot().expect("the store is readable");
    snapshot.runs[&at.run].tracks.keys().map(|&track| TrackRef { run: at.run, track }).collect()
}

#[tokio::test(start_paused = true)]
async fn a_recorded_source_tells_how_far_it_is_behind_with_its_parts() {
    let bench = Bench::new();
    assert_eq!(delays(&bench).await, [], "nothing records");
    record(&bench, of_pw0(&[TEXT])).await.expect("it records");
    turns().await;
    sends_and_draws(&bench, 16).await;
    let told = delays(&bench).await;
    let [delay] = told.as_slice() else { panic!("one source: {told:?}") };
    assert_eq!(delay.source, source(TEXT));
    assert_eq!((delay.to_pc, delay.clock_error), (None, None), "its items tell no time of the device");
    assert_eq!(delay.to_store.median, Micros::new(0));
    assert_eq!(delay.to_frame.map(|part| part.median), Some(Micros::new(16_000)));
    assert_eq!(delay.behind.median, Micros::new(16_000), "the parts that are known, together");
    assert!(!delay.grows);
    assert_eq!(delay.track, Some(source(TEXT_DELAY)));

    passes(11_000).await;
    assert_eq!(delays(&bench).await, [], "nothing came lately");
}

#[tokio::test(start_paused = true)]
async fn a_delay_is_recorded_as_a_track_that_ends_with_its_source() {
    let bench = Bench::new();
    let is_listed = |all: &[sw_session_api::SourceInfoOwned]| all.iter().any(|one| one.live && one.source == source(TEXT_DELAY));
    assert!(!is_listed(&listed(&bench).await), "nothing records");
    let at = record(&bench, of_pw0(&[TEXT])).await.expect("it records");
    turns().await;
    assert!(is_listed(&listed(&bench).await), "its delay is a source while it records");
    let known = tracks(&bench, at);

    let joined = record(&bench, of_pw0(&[TEXT_DELAY])).await.expect("the delay records too");
    assert_eq!(joined, at, "beside its source");
    turns().await;
    sends_and_draws(&bench, 16).await;
    passes(100).await;
    assert_eq!(values(&bench, at, &known), [16_000]);
    passes(500).await;
    assert_eq!(values(&bench, at, &known), [16_000], "nothing new was measured");
    sends_and_draws(&bench, 40).await;
    passes(100).await;
    assert_eq!(values(&bench, at, &known), [16_000, 40_000]);
    assert_eq!(delays(&bench).await.len(), 1, "a delay has none itself");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");

    let person = Bench::person();
    let capture = bench.served.capture();
    let stopped = capture.stop(&person, Some(sources("pw0", &[TEXT]))).await.expect("it records");
    assert!(stopped.ended, "the delay ended with it, so nothing records");
    assert_eq!(capture.state(&person).await.expect("readable"), CaptureState::Idle);
    turns().await;
    let after = listed(&bench).await;
    assert!(!is_listed(&after), "its delay can be recorded no more");
    assert!(after.iter().any(|one| one.source == source(TEXT_DELAY)), "the track stays as one of the tape");
}

#[tokio::test(start_paused = true)]
async fn the_track_of_a_delay_stops_alone() {
    let bench = Bench::new();
    record(&bench, of_pw0(&[TEXT])).await.expect("it records");
    record(&bench, of_pw0(&[TEXT_DELAY])).await.expect("the delay records too");
    let person = Bench::person();
    let capture = bench.served.capture();
    capture.stop(&person, Some(sources("pw0", &[TEXT_DELAY]))).await.expect("the delay records");
    let recorded = capture.recorded(&person).await.expect("readable").into_inner();
    assert_eq!(recorded, [source(TEXT)], "the source goes on");
}
