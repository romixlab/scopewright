//! `capture.record` against a fake Portwright: what a UART gets lands on the tape, until the recording stops.

use crate::Bench;
use crate::onto::listed;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RoleOwned, RunId, SourceRefOwned, TapeRun, TrackRef};
use sw_capture::{Tick, TrackId};
use sw_capture_api::{Capture as _, CaptureError, CaptureState, RECORD_SOURCES_MAX, RecordErrorOwned, RecordOntoOwned, RecordSpecOwned};
use sw_fake_device::{FakeNumbers, ReceivedOwned, SAMPLE_STEP, TICKS};
use sw_session_api::{RunDate, Session as _, Tapes as _};
use wire_weaver::call::CallError;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};
use ww_si::Timed;
use ww_si::origins::DeviceMicros;
use ww_uart::{RxChunkOwned, Second};

/// The items of one track: when each starts, in nanoseconds of session time, and its bytes.
pub(crate) type Items = Vec<(i64, Vec<u8>)>;

/// How often a test lets the recorder run before it gives up on an item.
pub(crate) const TURNS_MAX: usize = 1_000;

/// The streams of the device under `role` at `paths`.
pub(crate) fn sources(role: &str, paths: &[&str]) -> MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX> {
    let source = |path: &&str| SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
        path: MaxLen::new((*path).to_owned()).expect("short"),
    };
    MaxLen::new(paths.iter().map(source).collect()).expect("few sources")
}

/// A recording of the streams of `pw0` at `paths`.
pub(crate) fn of_pw0(paths: &[&str]) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources("pw0", paths)),
        onto: RecordOntoOwned::Gathering,
    }
}

/// Records what `spec` asks for; each source it names opens.
pub(crate) async fn record(bench: &Bench, spec: RecordSpecOwned) -> Result<TapeRun, CallError<CaptureError>> {
    let every = spec.sources.is_none();
    match bench.served.capture().record(&Bench::person(), spec).await {
        Ok(started) => {
            assert!(every || started.refused.is_empty(), "each source named opens: {:?}", started.refused);
            Ok(started.at())
        }
        Err(CallError::Api(RecordErrorOwned::Capture { error })) => Err(CallError::Api(error)),
        Err(error) => Err(wire_weaver::call::Error::unavailable(error.to_string()).into()),
    }
}

/// The items of every track of the run `at`.
pub(crate) fn tracks(bench: &Bench, at: TapeRun) -> Vec<Items> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let run = snapshot.runs.get(&at.run).expect("the run is written");
    let read = run.tracks.values().map(|track| track.items(None, store.cache()).expect("the track reads"));
    read.map(|read| read.items.into_iter().map(|item| (item.start, item.payload)).collect()).collect()
}

/// The items of the track `at`, and its gaps.
pub(crate) fn track(bench: &Bench, at: TrackRef) -> (Items, Vec<(i64, i64)>) {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let track = &snapshot.runs[&at.run].tracks[&at.track];
    let read = track.items(None, store.cache()).expect("the track reads");
    let gaps = store.gaps(at.run, at.track).into_iter().map(|span| (span.start().0, span.end().0));
    (read.items.into_iter().map(|item| (item.start, item.payload)).collect(), gaps.collect())
}

/// The tracks of the run `tape` once they hold `count` items together.
pub(crate) async fn recorded(bench: &Bench, tape: TapeRun, count: usize) -> Vec<Items> {
    for _ in 0..TURNS_MAX {
        let tracks = tracks(bench, tape);
        if tracks.iter().map(Vec::len).sum::<usize>() >= count {
            return tracks;
        }
        tokio::task::yield_now().await;
    }
    panic!("the recorder wrote fewer than {count} items: {:?}", tracks(bench, tape));
}

/// The gaps of every track of the run `at`, in the order of [tracks]: where its stream lost items.
pub(crate) fn gaps(bench: &Bench, at: TapeRun) -> Vec<Vec<(i64, i64)>> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let run = snapshot.runs.get(&at.run).expect("the run is written");
    let spans = run.tracks.keys().map(|track| store.gaps(at.run, *track));
    spans.map(|spans| spans.into_iter().map(|span| (span.start().0, span.end().0)).collect()).collect()
}

fn text(item: &[u8]) -> String {
    ReceivedOwned::from_ww_bytes_owned(item).expect("a chunk decodes").text
}

#[tokio::test(start_paused = true)]
async fn a_stream_is_recorded_at_the_times_its_items_arrive() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    let capture = bench.served.capture();
    let state = capture.state(&Bench::person()).await.expect("readable");
    assert!(matches!(state, CaptureState::Recording { at, .. } if at == tape), "{state:?}");

    for (number, said) in ["boot", "ready"].into_iter().enumerate() {
        tokio::time::advance(Duration::from_millis(5)).await;
        bench.device.consoles()[0].receive(said);
        recorded(&bench, tape, number + 1).await;
    }
    let tracks = recorded(&bench, tape, 2).await;
    assert_eq!(tracks.len(), 1, "only the stream asked for has a track");
    let seen: Vec<_> = tracks[0].iter().map(|(at, item)| (*at, text(item))).collect();
    assert_eq!(seen, [(5_000_000, "boot".to_owned()), (10_000_000, "ready".to_owned())]);

    tokio::time::advance(Duration::from_millis(5)).await;
    let stopped = capture.stop(&Bench::person(), None).await.expect("it records");
    assert_eq!((stopped.tape, stopped.run, stopped.range.end.raw()), (tape.tape, tape.run, 15_000_000));
    bench.device.consoles()[0].receive("late");
    tokio::task::yield_now().await;
    assert_eq!(recorded(&bench, tape, 2).await, tracks, "an item after the stop is not written");
}

#[tokio::test(start_paused = true)]
async fn each_element_of_a_keyed_array_records_to_its_own_track() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received", "console[1].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("primary");
    bench.device.consoles()[1].receive("mirror");
    let tracks = recorded(&bench, tape, 2).await;
    assert_eq!(tracks.len(), 2, "console[0] and console[1] are recorded apart, keyed or not");
    let mut said: Vec<_> = tracks.iter().map(|track| text(&track[0].1)).collect();
    said.sort();
    assert_eq!(said, ["mirror", "primary"], "each element's own feed lands on its own track");
}

#[tokio::test(start_paused = true)]
async fn a_counted_stream_stands_at_its_head_times_and_marks_what_it_lost() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["uart[0].rx"])).await.expect("a counted stream records");
    let uart = &bench.device.uarts()[0];
    tokio::time::advance(Duration::from_millis(5)).await;
    uart.receive(Second::micro(100_000_u32), b"ab");
    recorded(&bench, tape, 1).await;

    // Late on the host, but the head time tells when the device took it: 2 ms after the first.
    tokio::time::advance(Duration::from_millis(50)).await;
    uart.lose(3);
    uart.receive(Second::micro(102_000_u32), b"cd");
    let tracks = recorded(&bench, tape, 2).await;
    let starts: Vec<i64> = tracks[0].iter().map(|(at, _)| *at).collect();
    assert_eq!(starts, [5_000_000, 7_000_000], "the first stands at its arrival, the next by its head time");
    let chunk = RxChunkOwned::from_ww_bytes_owned(&tracks[0][1].1).expect("a chunk decodes");
    assert_eq!(chunk.bytes.as_slice(), b"cd");
    let lost = gaps(&bench, tape);
    assert_eq!(lost.len(), 1);
    let [(from, to)] = lost[0][..] else { panic!("one gap: {lost:?}") };
    assert!(from > 5_000_000 && to == 7_000_000, "the loss is a gap up to the next chunk: {from}..{to}");
}

#[tokio::test(start_paused = true)]
async fn a_counted_byte_stream_records_each_byte() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[1].bytes"])).await.expect("a counted stream records");
    tokio::time::advance(Duration::from_millis(1)).await;
    bench.device.consoles()[1].receive_bytes(Second::micro(10_u32), b"hi");
    let tracks = recorded(&bench, tape, 2).await;
    assert_eq!(tracks[0], [(1_000_000, vec![b'h']), (1_001_000, vec![b'i'])], "a microsecond apart");
}

#[tokio::test(start_paused = true)]
async fn without_sources_every_one_that_can_be_recorded_is() {
    let bench = Bench::new();
    let name = MaxLen::new("power up".to_owned()).expect("short");
    let tape = record(&bench, RecordSpecOwned { sources: None, onto: RecordOntoOwned::Own { name: Some(name) } })
        .await
        .expect("a tape");
    bench.device.consoles()[1].receive("hello");
    bench.device.consoles()[0].change(Timed::new(DeviceMicros::from_raw(7_u32), true));
    let tracks = recorded(&bench, tape, 2).await;
    assert_eq!(tracks.len(), 11, "two streams of the plug, three of each console, the rx of each UART, and ticks");

    let cx = Bench::person();
    assert_eq!(bench.served.session().tapes().list(&cx).await.expect("readable")[0].name.as_str(), "power up");
    let again = record(&bench, of_pw0(&["console[0].received"])).await;
    assert_eq!(again.expect("a source recorded already is left as it is"), tape);
    let own = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Own { name: None } };
    let elsewhere = record(&bench, own).await;
    assert!(
        matches!(elsewhere, Err(CallError::Api(CaptureError::Recording))),
        "sources join the run that records: {elsewhere:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_source_that_cannot_be_recorded_is_refused_and_opens_no_tape() {
    let bench = Bench::new();
    let unknown = |lookup| CaptureError::Lookup { lookup };
    for (path, why) in [
        ("uart[0].monitor", CaptureError::NotRecordable),
        ("console[9].received", unknown(LookupError::UnknownSource)),
    ] {
        let refused = record(&bench, of_pw0(&["console[0].received", path])).await;
        assert!(matches!(&refused, Err(CallError::Api(error)) if *error == why), "{path}: {refused:?}");
    }
    bench.commands.unmount("pw0");
    let gone = record(&bench, of_pw0(&["console[0].received"])).await;
    let expected = unknown(LookupError::UnknownRole);
    assert!(matches!(&gone, Err(CallError::Api(error)) if *error == expected), "{gone:?}");
    let none = record(&bench, of_pw0(&[])).await;
    assert!(matches!(none, Err(CallError::Api(CaptureError::NoSources))), "{none:?}");
    assert!(bench.served.session().tapes().list(&Bench::person()).await.expect("readable").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_removed_tape_stops_its_recording() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.served.session().tapes().remove(&Bench::person(), tape.tape).await.expect("removed");
    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    assert_eq!(state, CaptureState::Idle);
    let next = record(&bench, of_pw0(&["console[0].received"])).await.expect("a new tape");
    assert_ne!(next, tape);
}

#[tokio::test(start_paused = true)]
async fn a_batched_stream_records_each_entry_at_its_own_time() {
    let bench = Bench::new();
    bench.commands.mount("nb0", std::sync::Arc::new(FakeNumbers::new())).expect("nb0 is a role");
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &["sampled", "burst"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("batched streams record");
    let ticks = usize::try_from(TICKS).expect("a few ticks");
    let tracks = recorded(&bench, tape, 2 * ticks).await;
    assert_eq!(tracks.len(), 2, "the counted and the plain batched stream");
    let step = i64::try_from(SAMPLE_STEP.get()).expect("a short step") * 1_000;
    for track in &tracks {
        let count = |item: &[u8]| u32::from_le_bytes(item.try_into().expect("a u32 is four bytes"));
        let counts: Vec<u32> = track.iter().map(|(_, item)| count(item)).collect();
        assert_eq!(counts, (1..=TICKS).collect::<Vec<_>>(), "each entry is its value alone, of the stream's item type");
        let apart: Vec<i64> = track.windows(2).map(|pair| pair[1].0 - pair[0].0).collect();
        assert_eq!(apart, vec![step; ticks - 1], "each entry stands at its own device time, not at its arrival");
    }
}

/// A device's run is dated by the host's clock (FILE-13), but not by one that was never set: zero is not a time.
#[tokio::test(start_paused = true)]
async fn a_recording_is_dated_by_the_host_clock_unless_it_was_never_set() {
    for (wall_zero, dated) in [(crate::WALL_ZERO, Some(RunDate::Device)), (Tick(0), None)] {
        let bench = Bench::on_files_at([7; 16], wall_zero);
        let tape = record(&bench, of_pw0(&["plug.current"])).await.expect("a tape");
        assert_eq!(listed(&bench, tape.run).await.dated, dated, "a session starting at {wall_zero:?}");
        assert_eq!(bench.commands.dated(), dated.is_some(), "the session is dated by it, or not");
    }
}

/// Each recording of a stream shows over its track, the later over the earlier, so the timeline draws both (TL-261).
#[tokio::test(start_paused = true)]
async fn each_recording_of_a_stream_shows_over_its_track() {
    let bench = Bench::new();
    let capture = bench.served.capture();
    let (mut runs, mut track) = (Vec::new(), None);
    for said in ["first", "second"] {
        let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
        tokio::time::advance(Duration::from_millis(5)).await;
        bench.device.consoles()[0].receive(said);
        recorded(&bench, tape, 1).await;
        let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
        track = snapshot.runs.get(&tape.run).and_then(|run| run.tracks.keys().next().copied());
        capture.stop(&Bench::person(), None).await.expect("it records");
        runs.push(tape.run);
        tokio::time::advance(Duration::from_secs(1)).await;
    }
    let track = track.expect("the stream has a track");
    let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
    let shown: Vec<RunId> = snapshot.layers(track).iter().map(|layer| layer.run).collect();
    assert_eq!(shown, runs, "both recordings show, the later on top");
}

/// The paths `capture.recorded` names, sorted.
async fn recording_now(bench: &Bench) -> Vec<String> {
    let recorded = bench.served.capture().recorded(&Bench::person()).await.expect("readable");
    let mut paths: Vec<String> = recorded.iter().map(|source| source.path.as_str().to_owned()).collect();
    paths.sort();
    paths
}

/// A source starts while others record and joins their run; one stopped ends alone, the run with its last (TL-275).
#[tokio::test(start_paused = true)]
async fn each_source_starts_and_stops_while_others_record() {
    let bench = Bench::new();
    let capture = bench.served.capture();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    tokio::time::advance(Duration::from_millis(5)).await;
    let joined = record(&bench, of_pw0(&["console[1].received"])).await.expect("it joins");
    assert_eq!(joined, tape, "a source started while another records joins its run");
    assert_eq!(recording_now(&bench).await, ["console[0].received", "console[1].received"]);
    bench.device.consoles()[0].receive("first");
    bench.device.consoles()[1].receive("second");
    recorded(&bench, tape, 2).await;

    tokio::time::advance(Duration::from_millis(5)).await;
    let stopped = capture
        .stop(&Bench::person(), Some(sources("pw0", &["console[0].received"])))
        .await
        .expect("it records");
    assert_eq!((stopped.run, stopped.ended), (tape.run, false), "console[1] goes on");
    assert!(matches!(capture.state(&Bench::person()).await, Ok(CaptureState::Recording { .. })));
    assert_eq!(recording_now(&bench).await, ["console[1].received"]);
    bench.device.consoles()[0].receive("late");
    bench.device.consoles()[1].receive("more");
    recorded(&bench, tape, 3).await;
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
    let mut lengths: Vec<usize> = tracks(&bench, tape).iter().map(Vec::len).collect();
    lengths.sort_unstable();
    assert_eq!(lengths, [1, 2], "the stopped source wrote nothing more, the other did");

    let last = capture
        .stop(&Bench::person(), Some(sources("pw0", &["console[1].received"])))
        .await
        .expect("it records");
    assert!(last.ended, "the run ends with its last source");
    assert_eq!(capture.state(&Bench::person()).await.expect("readable"), CaptureState::Idle);
    let again = capture.stop(&Bench::person(), Some(sources("pw0", &["console[1].received"]))).await;
    assert!(matches!(again, Err(CallError::Api(CaptureError::NotRecording))), "{again:?}");
}

/// The ranges each track of `run` shows over, in ticks of session time; the tracks sorted.
fn shown(bench: &Bench, run: RunId) -> Vec<Vec<(i64, i64)>> {
    let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
    let tracks = snapshot
        .runs
        .get(&run)
        .map(|run| run.tracks.keys().copied().collect::<Vec<_>>())
        .unwrap_or_default();
    let span = |layer: &sw_api_types::eventfull_core::Layer| layer.range.map(|range| (range.span.start().0, range.span.end().0));
    let mut shown: Vec<Vec<(i64, i64)>> =
        tracks.into_iter().map(|track| snapshot.layers(track).iter().filter_map(span).collect()).collect();
    shown.sort();
    shown
}

/// A track shows open on while its stream records, and each stretch of it up to its stop once the stream stops, so
/// a reader tells the gap between two stretches of a run from a recording (TL-275).
#[tokio::test(start_paused = true)]
async fn each_stretch_of_a_stream_shows_over_its_track_open_while_it_records() {
    let bench = Bench::new();
    let capture = bench.served.capture();
    let tape = record(&bench, of_pw0(&["console[0].received", "console[1].received"])).await.expect("a tape");
    const OPEN: i64 = i64::MAX;
    assert_eq!(shown(&bench, tape.run), [[(0, OPEN)], [(0, OPEN)]], "both record");

    tokio::time::advance(Duration::from_millis(5)).await;
    capture
        .stop(&Bench::person(), Some(sources("pw0", &["console[0].received"])))
        .await
        .expect("it records");
    assert_eq!(shown(&bench, tape.run), [vec![(0, 5_000_001)], vec![(0, OPEN)]], "console[0] shows up to its stop");

    tokio::time::advance(Duration::from_millis(5)).await;
    record(&bench, of_pw0(&["console[0].received"])).await.expect("it joins again");
    let again = [vec![(0, 5_000_001), (10_000_000, OPEN)], vec![(0, OPEN)]];
    assert_eq!(shown(&bench, tape.run), again, "the gap between its stretches shows nothing of the run");

    tokio::time::advance(Duration::from_millis(5)).await;
    capture.stop(&Bench::person(), None).await.expect("it records");
    let ended = [vec![(0, 5_000_001), (10_000_000, 15_000_001)], vec![(0, 15_000_001)]];
    assert_eq!(shown(&bench, tape.run), ended, "no open put is left");
}

/// The items the timeline reads now on `track` from run `run`: when each starts and its bytes.
fn read_on(bench: &Bench, track: TrackId, run: RunId) -> Items {
    let captures = bench.commands.captures();
    let timeline = captures.store().timeline().expect("the store is readable");
    let items = timeline.track(track).and_then(|track| track.items(None)).expect("the track reads");
    items
        .items
        .into_iter()
        .filter(|item| item.layer == run)
        .map(|item| (item.start, item.payload))
        .collect()
}

/// A recording of a stream recorded before shows on its track while it records, not only once it stops
/// (TL-273).
#[tokio::test(start_paused = true)]
async fn a_later_recording_shows_on_its_track_while_it_records() {
    let bench = Bench::new();
    let capture = bench.served.capture();
    for (said, words) in ["first", "second"].into_iter().enumerate() {
        let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
        tokio::time::advance(Duration::from_millis(5)).await;
        bench.device.consoles()[0].receive(words);
        // the fake console gives a new stream every line it received before
        let held = recorded(&bench, tape, said + 1).await;
        let [held] = <[Items; 1]>::try_from(held).expect("one track");
        let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
        let track = snapshot.runs.get(&tape.run).and_then(|run| run.tracks.keys().next().copied()).expect("a track");
        assert_eq!(read_on(&bench, track, tape.run), held, "the timeline reads the recording as it runs");
        capture.stop(&Bench::person(), None).await.expect("it records");
        assert_eq!(read_on(&bench, track, tape.run), held, "the stop keeps what showed");
        tokio::time::advance(Duration::from_secs(1)).await;
    }
}

/// A stream's track keeps the device it was recorded from, as the bench found it when the recording began (TL-274):
/// its product, serial, label, firmware, where it is plugged in and its route. A device the bench did not find through its hub tells none.
#[tokio::test(start_paused = true)]
async fn a_recorded_track_keeps_the_device_it_came_from() {
    use crate::hub::{key, plug, role};
    use sw_devices_api::Hub as _;
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let (hub, cx) = (bench.served.hub(), Bench::person());
    hub.bind(&cx, role("dut"), key(&b1)).await.expect("a found device");
    hub.label(&cx, key(&b1), Some(MaxLen::new("the good one".to_owned()).expect("short")))
        .await
        .expect("found");
    hub.connect(&cx, role("dut")).await.expect("bound");
    let mut paths = sources("dut", &["console[0].received"]).into_inner();
    paths.extend(sources("pw0", &["console[0].received"]).into_inner());
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(paths).expect("few")),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("a tape");

    let described = bench.commands.captures().store().described(tape.run).expect("the run is described");
    let origins: Vec<Vec<(String, String)>> = described.track_origins.values().cloned().collect();
    let row = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let dut = vec![
        row("product", "portwright"),
        row("serial", "B1"),
        row("label", "the good one"),
        row("firmware", "portwright 0.1.0 (0a1b2c3)"),
        row("location", "usb 3-1"),
        row("route", "direct"),
    ];
    assert_eq!(origins, [dut], "the device of dut's track; pw0 was not found through the hub");
    assert_eq!(described.tracks.len(), 2, "both streams recorded");
}
