//! A session's data in RAM (PLAT-8): nothing on disk below the limits, a spill at its size and once data sat unsaved,
//! a save while a recording runs, and a session without a disk stopped at its RAM limit.

use crate::Bench;
use crate::project::{at, scratch};
use crate::record::{of_pw0, record, recorded, sources};
use crate::session::cycle;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_commands::Limits;
use sw_session_api::{FilePathOwned, KeptOwned, PROJECT_PATH_MAX, Session as _, SpillWhy, StorageOwned, TapeInfoOwned};
use sw_sound_testkit::Clip;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos, Secs};
use ww_uart::Second;

/// One MiB.
pub(crate) const MIB: u64 = 1 << 20;
/// How often a test waits a quarter second for the keeper before it gives up.
const WAITS_MAX: usize = 400;

/// Spill past `spill` bytes or after 5 minutes of unsaved data, and hold at most `max` bytes in RAM.
pub(crate) fn limits(spill: u64, max: u64) -> Limits {
    Limits {
        spill_bytes: Count::new(spill),
        spill_idle: Nanos::new(300_000_000_000),
        memory_max: Count::new(max),
        untitled_keep: Secs::new(1_209_600),
    }
}

/// Where the session's data lies now.
pub(crate) async fn storage(bench: &Bench) -> StorageOwned {
    bench.served.session().current(&Bench::person()).await.expect("the one session").storage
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
async fn below_its_limits_a_session_writes_nothing_to_disk() {
    let bench = Bench::on_files();
    cycle(&bench).await;
    tokio::time::sleep(Duration::from_secs(290)).await;
    assert!(scratch(&bench).is_empty(), "nothing on disk before the data sat unsaved for 5 minutes");
    let held = storage(&bench).await;
    assert_eq!(held.kept, KeptOwned::Memory);
    assert!(held.in_memory.get() > 0 && held.bytes == held.in_memory, "{held:?}");
    assert!(!held.full);
}

#[tokio::test(start_paused = true)]
async fn a_session_spills_once_it_holds_its_spill_bytes() {
    let bench = Bench::on_files_within(limits(MIB / 4, 64 * MIB));
    let file = bench.root.path().join("noise.wav");
    let samples: Vec<i64> = noise(600_000, 7).chunks(2).map(|pair| i64::from(i16::from_le_bytes([pair[0], pair[1]]))).collect();
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = bench.served.session().open_sound(&Bench::person(), path, None, false).await.expect("opened");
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
    let tapes = bench.served.session().tapes(&Bench::person()).await.expect("readable");
    assert!(tapes.iter().any(|listed| listed.tape == tape.tape), "the tape reads on from the folder");
}

#[tokio::test(start_paused = true)]
async fn a_session_spills_once_its_data_sat_unsaved() {
    let bench = Bench::on_files();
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
        bench.served.session().save_as(&cx, at(&file)).await.expect("saved while recording");
        assert!(file.is_dir(), "a project saved from RAM is a folder of pieces");
        let state = bench.served.capture().state(&cx).await.expect("readable");
        assert!(matches!(state, CaptureState::Recording { at, .. } if at == tape), "{state:?}");
        assert_eq!(storage(&bench).await.kept, KeptOwned::Saved);

        tokio::time::advance(Duration::from_millis(5)).await;
        bench.device.consoles()[0].receive("ready");
        recorded(&bench, tape, 2).await;
        bench.served.session().save(&cx).await.expect("saved again while recording");
        bench.served.capture().stop(&cx).await.expect("it records still");
        assert!(bench.served.session().current(&cx).await.expect("one").unsaved, "the tape's end is not saved");
        bench.served.session().save(&cx).await.expect("saved");
        assert!(scratch(&bench).is_empty(), "nothing spilled to the untitled folder");
        tape
    };

    let bench = Bench::on_files();
    let cx = Bench::person();
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    let tapes = bench.served.session().tapes(&cx).await.expect("readable");
    assert!(ended(&tapes, tape), "the run ends: {tapes:?}");
    let held = bench.commands.captures().store().read_run(tape.run).expect("the tape reads from the folder");
    let tracks: Vec<_> = held.events.tracks().map(|(track, _)| track).collect();
    let items = tracks.iter().map(|track| held.events.items(*track, None).expect("the track reads").items.len());
    assert_eq!(items.sum::<usize>(), 2, "both items, the one after the save too");
}

#[tokio::test(start_paused = true)]
async fn without_a_disk_a_recording_stops_at_the_ram_limit() {
    let bench = Bench::in_memory_within(limits(MIB, MIB));
    let cx = Bench::person();
    let spec = RecordSpecOwned {
        sources: Some(sources("pw0", &["uart[0].rx", "uart[1].rx"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("a tape");
    let capture = bench.served.capture();
    let mut fed = 0_u32;
    while matches!(capture.state(&cx).await.expect("readable"), CaptureState::Recording { .. }) {
        assert!(fed < 4_000, "the recording ran past its RAM limit: {:?}", storage(&bench).await);
        for (at, uart) in (0_u32..).zip(bench.device.uarts()) {
            uart.receive(Second::micro(fed * 1_000), &noise(512, fed * 2 + at));
        }
        fed += 1;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let held = storage(&bench).await;
    assert!(held.full, "{held:?}");
    assert_eq!((held.kept, held.memory_max.get()), (KeptOwned::Memory, MIB));
    assert!(fed > 1_000, "it held 1 MiB first: {fed} chunks a port");
    let reply = bench.served.session().spill(&cx).await;
    assert!(matches!(reply, Err(CallError::Unavailable(_))), "no disk to spill to: {reply:?}");
    let tapes = bench.served.session().tapes(&cx).await.expect("readable");
    assert!(ended(&tapes, tape), "the run ended: {tapes:?}");
}
