//! A session's data in RAM (PLAT-8): nothing on disk by default, a spill at its size and once data sat unsaved when
//! set, a save while a recording runs, a session without a disk stopped at its RAM limit, one that drops its oldest
//! data there instead and saves with its holes, and the forecast of the limit (PLAT-39).

use crate::Bench;
use crate::project::{at, scratch};
use crate::record::{of_pw0, record, recorded, sources};
use crate::session::cycle;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{TapeRun, TrackRef};
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_commands::Limits;
use sw_session_api::{
    AtLimit, FilePathOwned, KeptOwned, PROJECT_PATH_MAX, Project as _, Session as _, SpillWhy, StorageOwned, TapeInfoOwned, Tapes as _,
};
use sw_settings::MemoryFull;
use sw_sound_testkit::Clip;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos, Secs};
use ww_uart::Second;

/// One MiB.
pub(crate) const MIB: u64 = 1 << 20;
/// How often a test waits a quarter second for the keeper before it gives up.
const WAITS_MAX: usize = 400;

/// The default limits, but at most `max` bytes in RAM.
pub(crate) fn limits(max: u64) -> Limits {
    Limits { memory_max: Count::new(max), ..Limits::default() }
}

/// [limits] of `max` bytes in RAM, its oldest data dropped there.
pub(crate) fn dropping(max: u64) -> Limits {
    Limits { memory_full: MemoryFull::DropOldest, ..limits(max) }
}

/// A recording of both UARTs of the bench's device.
pub(crate) fn uarts() -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources("pw0", &["uart[0].rx", "uart[1].rx"])),
        onto: RecordOntoOwned::Gathering,
    }
}

/// Feeds round `round` to both UARTs, 512 bytes of noise each, then lets `gap` pass: rounds `gap` apart on the
/// device's clock too.
pub(crate) async fn feed(bench: &Bench, round: u32, gap: Duration) {
    let gap_micros = u32::try_from(gap.as_micros()).expect("a short gap");
    for (at, uart) in (0_u32..).zip(bench.device.uarts()) {
        uart.receive(Second::micro(round * gap_micros), &noise(512, round * 2 + at));
    }
    tokio::time::sleep(gap).await;
}

/// Feeds rounds from `round` on, a millisecond apart, until the session dropped data; the next round.
async fn until_dropped(bench: &Bench, mut round: u32) -> u32 {
    while storage(bench).await.dropped.get() == 0 {
        assert!(round < 4_000, "nothing dropped: {:?}", storage(bench).await);
        feed(bench, round, Duration::from_millis(1)).await;
        round += 1;
    }
    round
}

/// Where the tracks of run `at` of the bench's store dropped items, per track.
fn holes(bench: &Bench, at: TapeRun) -> Vec<Vec<String>> {
    let store = bench.commands.captures().store().clone();
    let run = store.read_run(at.run).expect("the run reads");
    let tracks: Vec<_> = run.events.tracks().map(|(track, _)| track).collect();
    let spans = |track| store.evicted(at.run, track).iter().map(|hole| format!("{:?}", hole.span)).collect();
    tracks.into_iter().map(spans).collect()
}

/// Where the session's data lies now.
pub(crate) async fn storage(bench: &Bench) -> StorageOwned {
    bench.served.session().project().storage(&Bench::person()).await.expect("the one session")
}

/// Waits a quarter second at a time until the session's data is `kept` so.
async fn until_kept(bench: &Bench, kept: fn(&KeptOwned) -> bool) -> StorageOwned {
    for _ in 0..WAITS_MAX {
        let now = storage(bench).await;
        if kept(&now.kept) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("the session's data stays {:?}", storage(bench).await);
}

/// Whether the run `at` is listed in `tapes` with its end.
fn ended(tapes: &[TapeInfoOwned], at: TapeRun) -> bool {
    let mut runs = tapes.iter().filter(|listed| listed.tape == at.tape).flat_map(|listed| listed.runs.iter());
    runs.any(|run| run.run == at.run && run.end.is_some())
}

/// Every track of the run `at`.
fn tracks_of(bench: &Bench, at: TapeRun) -> Vec<TrackRef> {
    let captures = bench.commands.captures();
    let state = captures.store().project().state();
    let held = state.runs.get(&at.run).expect("a run of the store");
    held.tracks.iter().map(|track| TrackRef { run: at.run, track: *track }).collect()
}

/// `count` bytes that do not compress.
fn noise(count: usize, seed: u32) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn by_default_a_session_never_moves_to_disk_by_itself() {
    let bench = Bench::on_files();
    cycle(&bench).await;
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    assert!(scratch(&bench).is_empty(), "nothing on disk after an hour of unsaved data");
    let held = storage(&bench).await;
    assert_eq!(held.kept, KeptOwned::Memory);
    assert!(held.in_memory.get() > 0, "{held:?}");
    assert_eq!(held.bytes, held.in_memory, "{held:?}");
    assert!(!held.full);
    assert_eq!((held.at_limit, held.dropped.get(), held.full_in), (AtLimit::Stop, 0, None));
}

#[tokio::test(start_paused = true)]
async fn a_session_spills_once_it_holds_its_spill_bytes() {
    let bench = Bench::on_files_within(Limits { spill_bytes: Some(Count::new(MIB / 4)), ..limits(64 * MIB) });
    let file = bench.root.path().join("noise.wav");
    let samples: Vec<i64> = noise(600_000, 7).chunks(2).map(|pair| i64::from(i16::from_le_bytes([pair[0], pair[1]]))).collect();
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = bench
        .served
        .session()
        .tapes()
        .open_sound(&Bench::person(), path, None, false)
        .await
        .expect("opened");
    let tape = bench.read(opened).await;

    let spilled = until_kept(&bench, |kept| matches!(kept, KeptOwned::Spilled { .. })).await;
    let folders = scratch(&bench);
    assert_eq!(folders.len(), 1, "one scratch folder");
    let KeptOwned::Spilled { path, spill: Some(note) } = &spilled.kept else {
        panic!("spilled with a note: {spilled:?}")
    };
    assert_eq!(*path, at(&folders[0]), "the session says where it lies");
    assert_eq!(note.why, SpillWhy::Size { spill_bytes: Count::new(MIB / 4) }, "past spill_bytes");
    assert!(note.in_memory.get() >= MIB / 4, "the bytes it held then: {note:?}");
    assert!(spilled.bytes.get() >= MIB / 4, "{spilled:?}");
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("readable");
    assert!(tapes.iter().any(|listed| listed.tape == tape.tape), "the tape reads on from the folder");
}

#[tokio::test(start_paused = true)]
async fn a_session_spills_once_its_data_sat_unsaved() {
    let bench = Bench::on_files_within(Limits {
        spill_idle: Some(Nanos::new(300_000_000_000)),
        ..Limits::default()
    });
    cycle(&bench).await;
    tokio::time::sleep(Duration::from_secs(290)).await;
    assert!(scratch(&bench).is_empty(), "not due yet");
    tokio::time::sleep(Duration::from_secs(20)).await;
    let spilled = until_kept(&bench, |kept| matches!(kept, KeptOwned::Spilled { .. })).await;
    assert_eq!(scratch(&bench).len(), 1, "spilled after 5 minutes: {spilled:?}");
    let KeptOwned::Spilled { spill: Some(note), .. } = &spilled.kept else {
        panic!("spilled with a note: {spilled:?}")
    };
    assert_eq!(note.why, SpillWhy::Idle { spill_idle: Secs::new(300) }, "unsaved past spill_idle");
    assert!(storage(&bench).await.in_memory.get() < spilled.bytes.get(), "the pieces moved left RAM");
}

#[tokio::test(start_paused = true)]
async fn a_save_goes_on_recording_into_the_saved_project() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let tape = {
        let bench = Bench::on_files();
        let cx = Bench::person();
        let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
        bench.device.consoles()[0].receive("boot");
        recorded(&bench, tape, 1).await;
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved while recording");
        assert!(file.is_file(), "a project saved from RAM is one project file");
        let state = bench.served.capture().state(&cx).await.expect("readable");
        assert!(matches!(state, CaptureState::Recording { at, .. } if at == tape), "{state:?}");
        assert_eq!(storage(&bench).await.kept, KeptOwned::Saved);

        tokio::time::advance(Duration::from_millis(5)).await;
        bench.device.consoles()[0].receive("ready");
        recorded(&bench, tape, 2).await;
        bench.served.session().project().save(&cx).await.expect("saved again while recording");
        bench.served.capture().stop(&cx, None).await.expect("it records still");
        assert!(bench.served.session().current(&cx).await.expect("one").unsaved, "the tape's end is not saved");
        bench.served.session().project().save(&cx).await.expect("saved");
        assert!(scratch(&bench).is_empty(), "nothing spilled to the untitled folder");
        tape
    };

    let bench = Bench::on_files();
    let cx = Bench::person();
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    let tapes = bench.served.session().tapes().list(&cx).await.expect("readable");
    assert!(ended(&tapes, tape), "the run ends: {tapes:?}");
    let held = bench.commands.captures().store().read_run(tape.run).expect("the tape reads from the folder");
    let tracks: Vec<_> = held.events.tracks().map(|(track, _)| track).collect();
    let items = tracks.iter().map(|track| held.events.items(*track, None).expect("the track reads").items.len());
    assert_eq!(items.sum::<usize>(), 2, "both items, the one after the save too");
}

#[tokio::test(start_paused = true)]
async fn without_a_disk_a_recording_stops_at_the_ram_limit() {
    let bench = Bench::in_memory_within(limits(MIB));
    let cx = Bench::person();
    let tape = record(&bench, uarts()).await.expect("a tape");
    let capture = bench.served.capture();
    let mut fed = 0_u32;
    let commands = &bench.commands;
    while matches!(capture.state(&cx).await.expect("readable"), CaptureState::Recording { .. }) {
        if fed == 1 {
            let track = tracks_of(&bench, tape).into_iter().find(|track| commands.waits_for(*track).is_some());
            let track = track.expect("a track records");
            assert!(commands.waits_for(track).is_some_and(|source| source.starts_with("pw0 · ")), "its source by name");
            assert_eq!(commands.why_stopped(track, commands.now()), None, "it records");
        }
        assert!(fed < 4_000, "the recording ran past its RAM limit: {:?}", storage(&bench).await);
        feed(&bench, fed, Duration::from_millis(1)).await;
        fed += 1;
    }
    let held = storage(&bench).await;
    assert!(held.full, "{held:?}");
    assert_eq!((held.kept, held.memory_max.get()), (KeptOwned::Memory, MIB));
    assert_eq!((held.at_limit, held.dropped.get()), (AtLimit::Stop, 0), "nothing dropped");
    assert!(fed > 1_000, "it held 1 MiB first: {fed} chunks a port");
    let now = commands.now();
    let tracks = tracks_of(&bench, tape);
    assert!(tracks.iter().all(|track| commands.waits_for(*track).is_none()), "nothing records");
    let why: Vec<_> = tracks.iter().filter_map(|track| commands.why_stopped(*track, now)).collect();
    assert_eq!(why.first(), Some(&"Recording stopped at the session's memory limit."), "{why:?}");
    let reply = bench.served.session().project().spill(&cx).await;
    assert!(matches!(reply, Err(CallError::Unavailable(_))), "no disk to spill to: {reply:?}");
    let tapes = bench.served.session().tapes().list(&cx).await.expect("readable");
    assert!(ended(&tapes, tape), "the run ended: {tapes:?}");
}

#[tokio::test(start_paused = true)]
async fn in_drop_mode_a_recording_goes_on_past_the_ram_limit() {
    let bench = Bench::in_memory_within(dropping(MIB));
    let cx = Bench::person();
    let tape = record(&bench, uarts()).await.expect("a tape");
    let mut round = until_dropped(&bench, 0).await;
    for _ in 0..1_500 {
        feed(&bench, round, Duration::from_millis(1)).await;
        round += 1;
    }
    let state = bench.served.capture().state(&cx).await.expect("readable");
    assert!(matches!(state, CaptureState::Recording { at, .. } if at == tape), "it records on: {state:?}");
    let held = storage(&bench).await;
    assert!(!held.full, "{held:?}");
    assert_eq!(held.at_limit, AtLimit::DropOldest);
    // each piece carries the definitions its tracks name: the device's API and the app's items (PLAT-77)
    assert!(held.in_memory.get() <= MIB + MIB / 4, "its limit, and the definitions its pieces carry: {held:?}");
    assert!(held.dropped.get() >= MIB / 2, "1.5 MiB more fed than it holds: {held:?}");
    assert_eq!(held.full_in, None, "it drops already: no forecast");
    let holes = holes(&bench, tape);
    assert!(holes.iter().any(|holes| !holes.is_empty()), "the dropped piece reads as an evicted hole: {holes:?}");
}

#[tokio::test(start_paused = true)]
async fn a_session_that_dropped_spills_drops_no_more_and_saves_its_holes() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("dropped.wwt");
    let (tape, before) = {
        let bench = Bench::on_files_within(dropping(MIB));
        let cx = Bench::person();
        let tape = record(&bench, uarts()).await.expect("a tape");
        let mut round = until_dropped(&bench, 0).await;
        bench.served.session().project().spill(&cx).await.expect("spilled");
        let spilled = until_kept(&bench, |kept| matches!(kept, KeptOwned::Spilled { .. })).await;
        for _ in 0..1_500 {
            feed(&bench, round, Duration::from_millis(1)).await;
            round += 1;
        }
        let state = bench.served.capture().state(&cx).await.expect("readable");
        assert!(matches!(state, CaptureState::Recording { .. }), "{state:?}");
        // The stop seals the tracks' last chunks.
        bench.served.capture().stop(&cx, None).await.expect("it records still");
        let held = storage(&bench).await;
        assert_eq!(held.dropped, spilled.dropped, "a spilled session keeps every piece: {held:?}");
        assert!(held.bytes.get() > 2 * MIB, "1 MiB held and 1.5 MiB more on disk: {held:?}");
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
        let before = holes(&bench, tape);
        assert!(
            before.iter().any(|holes| !holes.is_empty()),
            "the dropped piece reads as an evicted hole: {before:?}"
        );
        (tape, before)
    };

    let bench = Bench::on_files();
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    assert_eq!(holes(&bench, tape), before, "the saved project reads the same holes");
}

#[tokio::test(start_paused = true)]
async fn a_session_filling_toward_its_limit_is_told_when_and_the_forecast_fades() {
    let bench = Bench::in_memory_within(Limits { memory_warn: Secs::new(300), ..limits(8 * MIB) });
    let cx = Bench::person();
    record(&bench, uarts()).await.expect("a tape");
    // 1 KiB every 10 ms, about 100 KiB a second: each track seals its first chunk of 1 MiB after about 21 s,
    // and the 8 MiB fill in about 80 s.
    for round in 0..2_200 {
        feed(&bench, round, Duration::from_millis(10)).await;
    }
    let held = storage(&bench).await;
    let Some(left) = held.full_in.map(Secs::get) else {
        panic!("forecast within 5 minutes: {held:?}")
    };
    assert!((30..=90).contains(&left), "{left} s left: {held:?}");
    assert_eq!(left % 5, 0, "in steps of 5 s");
    assert!(!held.full, "{held:?}");

    bench.served.capture().stop(&cx, None).await.expect("it records");
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(storage(&bench).await.full_in, None, "nothing taken in for a minute: no forecast");
}

#[tokio::test(start_paused = true)]
async fn a_forecast_past_the_warning_time_is_not_told() {
    let bench = Bench::in_memory_within(Limits { memory_warn: Secs::new(10), ..limits(8 * MIB) });
    record(&bench, uarts()).await.expect("a tape");
    for round in 0..2_200 {
        feed(&bench, round, Duration::from_millis(10)).await;
    }
    assert_eq!(storage(&bench).await.full_in, None, "about 60 s left, past the 10 s warning");
}
