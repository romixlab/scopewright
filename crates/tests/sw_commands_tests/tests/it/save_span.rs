//! `capture.save_span`: a span of time as a tape of its own (SCR-1).

use crate::memory::{MIB, feed, limits, storage, uarts};
use crate::project::at as project_at;
use crate::reads::{everything, listed, of_text, page, query, span, track};
use crate::record::{of_pw0, record, recorded};
use crate::session::{name, refused};
use crate::sound::{clip, path};
use crate::{Bench, TokioTasks};
use core::num::NonZeroU16;
use core::pin::pin;
use futures_lite::future::poll_once;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, SessionTime, TapeRun, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::BankOptions;
use sw_capture::{ClockPlace, Tick, Ticks, TrackHints};
use sw_capture_api::{Capture as _, CaptureError, CaptureState, ItemViewOwned, SpanSpecOwned};
use sw_commands::{Commands, Limits};
use sw_fake_device::PortState;
use sw_reader::{TrackReader, TrackSource};
use sw_session_api::{History as _, KeptOwned, Project as _, Session as _, SpillWhy, Tapes as _};
use sw_session_host::Tasks;
use sw_settings::MemoryFull;
use sw_track_defs::{BankSignalShape, BankTrack};
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Fixed, Nanos};
use ww_tape::bank::SignalLevels;
use ww_tape::levels::GapCause;
use ww_uart::Second;

const CONSOLE: &str = "console[0].received";
const PORT: &str = "plug.port";
const RX: &str = "uart[0].rx";

/// Milliseconds of session time.
fn ms(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

fn all_time() -> TimeRange {
    TimeRange::new(ms(0), ms(1_000_000)).expect("start before end")
}

fn spec(range: TimeRange, tracks: &[TrackRef]) -> SpanSpecOwned {
    SpanSpecOwned {
        range,
        tracks: MaxLen::new(tracks.to_vec()).expect("few tracks"),
        name: name("clip"),
    }
}

async fn save(bench: &Bench, spec: SpanSpecOwned) -> Result<TapeRun, CallError<CaptureError>> {
    bench.served.capture().save_span(&Bench::person(), spec).await
}

/// What `track` holds.
async fn items(bench: &Bench, track: TrackRef) -> Vec<ItemViewOwned> {
    page(bench, query(track, all_time())).await.items.into_inner()
}

/// The start and the text of each of `items`.
fn told(items: &[ItemViewOwned]) -> Vec<(SessionTime, &str)> {
    items.iter().map(|item| (item.at, item.line.as_str())).collect()
}

/// The copy of `track` on the clip `at`.
fn copy(at: TapeRun, track: TrackRef) -> TrackRef {
    TrackRef { run: at.run, ..track }
}

/// The names of the session's tapes.
async fn tapes(bench: &Bench) -> Vec<String> {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    tapes.iter().map(|tape| tape.name.as_str().to_owned()).collect()
}

/// A running recording of the port, attached at 1 ms, and of a console that gets "late" at 5 ms.
async fn port_and_text(bench: &Bench) -> (TapeRun, TrackRef, TrackRef) {
    let tape = record(bench, of_pw0(&[PORT, CONSOLE])).await.expect("a tape");
    recorded(bench, tape, 0).await;
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(1)).await;
    bench.device.plug().bring(PortState::Attached { contract: Fixed::new(9_000) });
    recorded(bench, tape, 1).await;
    tokio::time::advance(Duration::from_millis(4)).await;
    bench.device.consoles()[0].receive("late");
    recorded(bench, tape, 2).await;
    tokio::time::advance(Duration::from_millis(1)).await;
    (tape, track(bench, PORT).await, track(bench, CONSOLE).await)
}

#[tokio::test(start_paused = true)]
async fn the_items_of_the_range_come_to_a_tape_of_their_own_at_their_times() {
    let bench = Bench::new();
    let text = of_text(&bench).await;
    let all = items(&bench, text).await;

    let at = save(&bench, spec(span(2, 3), &[text])).await.expect("saved");
    let copied = items(&bench, copy(at, text)).await;
    assert_eq!(told(&copied), told(&all[1..2]), "the item at 2 ms; the one at the end of the range is outside");
    let listed = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let clip = listed.iter().find(|tape| tape.tape == at.tape).expect("the clip is a tape");
    assert_eq!((clip.name.as_str(), clip.runs.len(), clip.gathers), ("clip", 1, false), "named, of one run");
    assert_eq!(told(&items(&bench, text).await), told(&all), "the source stays as it was");
}

#[tokio::test(start_paused = true)]
async fn an_empty_list_takes_each_track_with_an_item_in_the_range() {
    let bench = Bench::new();
    let (_, port, text) = port_and_text(&bench).await;
    let at = save(&bench, spec(span(4, 6), &[])).await.expect("saved");
    let clip: Vec<TrackRef> = listed(&bench, everything())
        .await
        .iter()
        .map(|info| info.track)
        .filter(|track| track.run == at.run)
        .collect();
    assert_eq!(clip, [copy(at, text)], "the port {port:?} did not change in the range");
}

#[tokio::test(start_paused = true)]
async fn an_item_partly_in_the_range_is_copied_whole() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&[RX])).await.expect("a tape");
    tokio::time::advance(Duration::from_millis(5)).await;
    let (first, last) = (Second::micro(100_000_u32), Second::micro(100_400_u32));
    bench.device.uarts()[0].receive_until(first, last, b"abc");
    recorded(&bench, tape, 1).await;
    let rx = track(&bench, RX).await;
    let chunk = items(&bench, rx).await.remove(0);
    let end = chunk.end.expect("a chunk is a span");
    let within = |part: i64| SessionTime::new(Nanos::new(chunk.at.raw() + (end.raw() - chunk.at.raw()) * part / 4));

    let range = TimeRange::new(within(1), within(2)).expect("start before end");
    let at = save(&bench, spec(range, &[rx])).await.expect("saved");
    let copied = items(&bench, copy(at, rx)).await;
    let spans: Vec<_> = copied.iter().map(|item| (item.at, item.end)).collect();
    assert_eq!(spans, [(chunk.at, Some(end))], "from its own start to its own end");
}

#[tokio::test(start_paused = true)]
async fn the_last_state_before_the_range_comes_along() {
    let bench = Bench::new();
    let (_, port, text) = port_and_text(&bench).await;
    let at = save(&bench, spec(span(4, 6), &[port, text])).await.expect("saved");
    let state = bench.served.capture().value_at(&Bench::person(), copy(at, port), ms(4)).await.expect("readable");
    let state = state.expect("the state track is not empty where the clip starts");
    assert_eq!((state.at, state.line.as_str()), (ms(1), "Attached contract=9 V"), "as it was");
}

#[tokio::test(start_paused = true)]
async fn what_comes_after_the_call_is_not_in_the_clip() {
    let bench = Bench::new();
    let (tape, _, text) = port_and_text(&bench).await;
    let at = save(&bench, spec(span(0, 1_000), &[text])).await.expect("saved while it records");
    bench.device.consoles()[0].receive("later");
    recorded(&bench, tape, 3).await;
    assert_eq!(items(&bench, text).await.len(), 2, "the recording goes on");
    assert_eq!(items(&bench, copy(at, text)).await.len(), 1, "the clip stays as it was at the call");
}

#[tokio::test(start_paused = true)]
async fn the_samples_of_a_sound_are_copied_as_a_series() {
    let bench = Bench::new();
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let file = file.to_str().expect("a scratch path is text");
    let opened = bench.served.session().tapes().open_sound(&Bench::person(), path(file), Some(ms(0)), false).await;
    let run = bench.read(opened.expect("opened")).await.run;
    let sound = listed(&bench, everything())
        .await
        .iter()
        .find(|info| info.track.run == run)
        .expect("its track")
        .track;
    // some 38 samples at 192 kHz
    let range = TimeRange::new(SessionTime::new(Nanos::new(100_000)), SessionTime::new(Nanos::new(300_000))).expect("a range");
    let source = page(&bench, query(sound, range)).await;

    let at = save(&bench, spec(range, &[sound])).await.expect("saved");
    let copied = page(&bench, query(copy(at, sound), range)).await;
    let values = |items: &[ItemViewOwned]| items.iter().map(|item| item.line.as_str().to_owned()).collect::<Vec<_>>();
    assert!(source.items.len() > 30, "the file has samples there: {source:?}");
    assert_eq!(values(&copied.items), values(&source.items), "the same values");
    let apart = |(one, two): (&ItemViewOwned, &ItemViewOwned)| (one.at.raw() - two.at.raw()).abs();
    let most = copied.items.iter().zip(source.items.iter()).map(apart).max();
    assert!(most <= Some(1), "at the same times, to the nanosecond the period rounds to: {most:?}");
}

/// A bank of two wires: the clock is high from 0 and low from 2 ms, the data line high from 0 and lost at 3 ms.
fn clock_and_data(bench: &Bench) -> TrackRef {
    let captures = bench.commands.captures();
    let mut capture = captures.begin(5).expect("a run");
    let run = capture.id();
    let wire = |name| BankSignalShape {
        scope: &[],
        name,
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let shape = BankTrack {
        label: "logic",
        dimensions: &[],
        signals: &[wire("clk"), wire("data")],
        early: Ticks(0),
    };
    let at = |ms: i64| Tick(ms * 1_000_000);
    let (track, mut bank) = capture.add_bank(&shape, (at(0), BankOptions::default()), TrackHints::default()).expect("a bank");
    bank.push_word(0, at(0), 1).expect("in order");
    bank.push_word(1, at(0), 1).expect("in order");
    bank.push_word(0, at(2), 0).expect("in order");
    bank.gap(1, at(3), GapCause::LOST).expect("in order");
    bank.advance(at(6)).expect("in order");
    drop(bank);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    TrackRef { run, track }
}

#[tokio::test(start_paused = true)]
async fn the_signals_of_a_bank_are_copied_with_what_they_were_as_the_clip_begins() {
    let bench = Bench::new();
    let bank = clock_and_data(&bench);
    let at = save(&bench, spec(span(1, 4), &[bank])).await.expect("saved");
    let captures = bench.commands.captures();
    let store = captures.store();
    let source = TrackSource::Stored {
        run: at.run,
        held: Box::new(store.read_relations(at.run).expect("the clip reads")),
    };
    let reader = TrackReader::open(&source, bank.track, ClockPlace::SESSION, 0)
        .expect("it reads")
        .expect("the clip has the bank");
    let held = |ms: i64| -> Vec<Vec<u8>> {
        let held = reader.held_signals(Tick(ms * 1_000_000), Count::new(8)).expect("it reads");
        held.into_iter().map(|item| item.payload.into_iter().take(5).collect()).collect()
    };
    // a level is the number of its signal in 4 bytes, then its planes
    assert_eq!(held(0), [[0, 0, 0, 0, 1], [1, 0, 0, 0, 1]], "both were high 1 ms into the source");
    assert_eq!(held(1), [[0, 0, 0, 0, 0], [1, 0, 0, 0, 1]], "the clock fell");
    assert_eq!(held(2), [[0, 0, 0, 0, 0]], "the data line was lost in the source, so it is unknown in the clip");
}

#[tokio::test(start_paused = true)]
async fn a_refusal_says_what_is_wrong() {
    let bench = Bench::new();
    let text = of_text(&bench).await;
    let before = tapes(&bench).await;
    let empty = TimeRange { start: ms(2), end: ms(2) };
    let first = TimeRange { start: SessionTime::new(Nanos::new(i64::MIN)), end: ms(10) };
    let refusals = [
        (empty, "the range is empty"),
        (span(20, 30), "no item lies in the range"),
        (first, "the range starts before the years a clock reaches"),
    ];
    for (range, words) in refusals {
        let refused = format!("{:?}", save(&bench, spec(range, &[text])).await.expect_err("refused"));
        assert!(refused.contains(words), "{refused}");
    }
    let everywhere = format!("{:?}", save(&bench, spec(span(20, 30), &[])).await.expect_err("refused"));
    assert!(everywhere.contains("no item lies in the range"), "of all tracks too: {everywhere}");

    let no_track = TrackRef { track: TrackId(0xdead), ..text };
    let unknown = refused(save(&bench, spec(span(0, 10), &[no_track])).await);
    assert_eq!(unknown, Some(CaptureError::Lookup { lookup: LookupError::UnknownTrack }));
    let no_run = TrackRef { run: RunId { record: [9; 16], nonce: 9 }, ..text };
    let unknown = refused(save(&bench, spec(span(0, 10), &[no_run])).await);
    assert_eq!(unknown, Some(CaptureError::Lookup { lookup: LookupError::UnknownTape }));
    assert_eq!(tapes(&bench).await, before, "a refusal leaves no tape");
}

/// A running recording of 600 KiB of noise.
async fn noisy(bench: &Bench) -> TapeRun {
    const ROUNDS: u32 = 600;
    let tape = record(bench, uarts()).await.expect("a tape");
    for round in 0..ROUNDS {
        feed(bench, round, Duration::from_millis(1)).await;
    }
    recorded(bench, tape, 2 * ROUNDS as usize).await;
    tape
}

/// Whether the run `tape` is recorded still.
async fn records(bench: &Bench, tape: TapeRun) -> bool {
    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    matches!(state, CaptureState::Recording { at, .. } if at == tape)
}

#[tokio::test(start_paused = true)]
async fn a_span_past_the_ram_limit_is_refused_and_the_recording_goes_on() {
    let bench = Bench::in_memory_within(limits(MIB));
    let tape = noisy(&bench).await;
    let before = tapes(&bench).await;
    let refused = refused(save(&bench, spec(all_time(), &[])).await);
    let Some(CaptureError::NoRoom { bytes, memory_max }) = refused else {
        panic!("a second copy has no room: {refused:?}")
    };
    assert!(bytes.get() >= 600 * 1_024, "at least the bytes received: {bytes:?}");
    assert_eq!(memory_max.get(), MIB);
    assert_eq!(tapes(&bench).await, before, "no tape more");
    assert!(!storage(&bench).await.full, "nothing of it went into the store");
    assert!(records(&bench, tape).await, "the recording goes on");
}

#[tokio::test(start_paused = true)]
async fn a_span_past_the_ram_limit_spills_the_session_first() {
    let bench = Bench::on_files_within(limits(MIB));
    let tape = noisy(&bench).await;
    let at = save(&bench, spec(all_time(), &[])).await.expect("saved");
    let kept = storage(&bench).await.kept;
    let KeptOwned::Spilled { spill: Some(note), .. } = &kept else {
        panic!("the session lies on disk: {kept:?}")
    };
    assert_eq!(note.why, SpillWhy::Copied);
    let clip = listed(&bench, everything()).await.iter().filter(|info| info.track.run == at.run).count();
    assert_eq!(clip, 2, "both ports are on the clip");
    assert!(records(&bench, tape).await, "the recording goes on");
}

/// The test's runtime, which holds back the copy of a span until [Self::run].
#[derive(Default)]
struct Held {
    copies: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

impl Held {
    /// Runs the copies held back; how many.
    fn run(&self) -> usize {
        let copies = core::mem::take(&mut *self.copies.lock().expect("no test panicked holding it"));
        copies.into_iter().map(|copy| copy()).count()
    }
}

impl Tasks for Held {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        TokioTasks.spawn(name, work)
    }
    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if name == "save a span" {
            self.copies.lock().expect("no test panicked holding it").push(work);
            return Ok(());
        }
        TokioTasks.blocking(name, work)
    }
}

#[tokio::test(start_paused = true)]
async fn a_dropped_call_leaves_no_half_tape() {
    let tasks = Arc::new(Held::default());
    let bench = Bench::on_files_on(tasks.clone());
    let text = of_text(&bench).await;
    let before = (tapes(&bench).await, listed(&bench, everything()).await);
    for taken in [false, true] {
        {
            let mut call = pin!(save(&bench, spec(span(0, 10), &[text])));
            assert!(poll_once(&mut call).await.is_none(), "it waits for its tracks");
            if taken {
                assert_eq!(tasks.run(), 1, "the tracks are taken");
                assert!(poll_once(&mut call).await.is_none(), "it waits for the copy");
            }
        }
        assert_eq!(tasks.run(), 1, "the work starts after its caller went");
        let after = (tapes(&bench).await, listed(&bench, everything()).await);
        assert_eq!(after, before, "nothing of it is left, tracks taken: {taken}");
    }
}

/// [noisy] in a store that drops its oldest data: one copy fits the quarter of its limit agents may fill, two do not.
fn dropping_on(tasks: Arc<dyn Tasks>) -> Bench {
    let limits = Limits { memory_full: MemoryFull::DropOldest, ..limits(4 * MIB) };
    Bench::made(|actors, clock, _root| Commands::within(actors, clock, tasks, [7; 16], limits).expect("a store in RAM"))
}

async fn save_as_agent(bench: &Bench) -> Result<TapeRun, CallError<CaptureError>> {
    bench.served.capture().save_span(&Bench::agent(), spec(all_time(), &[])).await
}

#[tokio::test(start_paused = true)]
async fn the_clips_of_an_agent_count_in_what_it_may_add_and_those_of_a_person_do_not() {
    let bench = dropping_on(Arc::new(TokioTasks));
    noisy(&bench).await;
    let ports = [track(&bench, RX).await, track(&bench, "uart[1].rx").await];
    let ask = || spec(all_time(), &ports);
    save(&bench, ask()).await.expect("a person's clip is not counted");
    let capture = bench.served.capture();
    capture.save_span(&Bench::agent(), ask()).await.expect("the first one fits");
    let before = tapes(&bench).await;
    let refused = capture.save_span(&Bench::agent(), ask()).await;
    assert!(matches!(refused, Err(CallError::Unavailable(_))), "it says why: {refused:?}");
    assert_eq!(tapes(&bench).await, before, "no tape more");
    save(&bench, ask()).await.expect("a person goes on");
}

#[tokio::test(start_paused = true)]
async fn a_dropped_call_gives_back_what_it_counted() {
    let tasks = Arc::new(Held::default());
    let bench = dropping_on(tasks.clone());
    noisy(&bench).await;
    {
        let mut call = pin!(save_as_agent(&bench));
        assert!(poll_once(&mut call).await.is_none(), "it waits for its tracks");
        assert_eq!(tasks.run(), 1, "the tracks are taken");
        assert!(poll_once(&mut call).await.is_none(), "it is counted and waits for the copy");
    }
    assert_eq!(tasks.run(), 1, "the copy starts after its caller went");
    let mut call = pin!(save_as_agent(&bench));
    let answer = loop {
        tasks.run();
        if let Some(answer) = poll_once(&mut call).await {
            break answer;
        }
        tokio::task::yield_now().await;
    };
    answer.expect("the whole budget is free again");
}

#[tokio::test(start_paused = true)]
async fn a_project_opened_during_the_copy_gets_no_clip() {
    let tasks = Arc::new(Held::default());
    let bench = Bench::on_files_on(tasks.clone());
    of_text(&bench).await;
    let mut call = pin!(save(&bench, spec(all_time(), &[])));
    assert!(poll_once(&mut call).await.is_none(), "it waits for the copy");

    bench.served.session().project().discard_and_close(&Bench::person()).await.expect("discarded");
    bench.agent_to_front().await;
    port_and_text(&bench).await;
    let before = tapes(&bench).await;
    let answer = loop {
        tasks.run();
        if let Some(answer) = poll_once(&mut call).await {
            break answer;
        }
        tokio::task::yield_now().await;
    };
    assert!(matches!(answer, Err(CallError::Common(_))), "the project it was asked of is gone: {answer:?}");
    assert_eq!(tapes(&bench).await, before, "the new project keeps its tapes alone");
}

#[tokio::test(start_paused = true)]
async fn an_undo_takes_the_clip_away_and_a_redo_brings_it_back() {
    let bench = Bench::new();
    let text = of_text(&bench).await;
    let before = (tapes(&bench).await, listed(&bench, everything()).await);
    let at = save(&bench, spec(span(0, 10), &[text])).await.expect("saved");
    let saved = tapes(&bench).await;
    assert_eq!(saved.len(), before.0.len() + 1, "a tape more: {saved:?}");

    let cx = Bench::person();
    bench.served.session().history().undo(&cx).await.expect("undone");
    assert_eq!((tapes(&bench).await, listed(&bench, everything()).await), before, "neither the tape nor its tracks");
    bench.served.session().history().redo(&cx).await.expect("redone");
    assert_eq!(tapes(&bench).await, saved, "the tape is back");
    assert_eq!(items(&bench, copy(at, text)).await.len(), 3, "with its items");
}

/// A clip made before a save is taken back after it.
#[tokio::test(start_paused = true)]
async fn a_save_keeps_the_clip_and_its_undo() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let cx = Bench::person();
    let session = bench.served.session();
    let text = of_text(&bench).await;
    session.project().save_as(&cx, project_at(&kept.path().join("first.wwt"))).await.expect("saved");
    let at = save(&bench, spec(span(0, 10), &[text])).await.expect("saved");
    let saved = tapes(&bench).await;

    session.project().save_as(&cx, project_at(&kept.path().join("second.wwt"))).await.expect("saved");
    assert_eq!(tapes(&bench).await, saved, "the clip is in the copy");
    session.history().undo(&cx).await.expect("undone after the save");
    assert_eq!(tapes(&bench).await.len(), saved.len() - 1, "the clip is gone");
    session.history().redo(&cx).await.expect("redone");
    assert_eq!(tapes(&bench).await, saved, "the clip is back");
    assert_eq!(items(&bench, copy(at, text)).await.len(), 3, "with its items");
}
