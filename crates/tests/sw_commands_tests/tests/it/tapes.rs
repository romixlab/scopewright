//! One tape by default through the gate (PLAT-8): files and recordings join tape 1 as runs, a source heavy from its
//! start records onto a tape of its own, a large file is offered one, and an extract moves runs to a new tape.

use crate::Bench;
use crate::project::at;
use crate::session::{name, refused};
use crate::sound::{clip, path};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, TapeId, TapeRun, TrackRef};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_session_api::{History as _, Project as _, RunKind, Session as _, SessionError, TapeInfoOwned, Tapes as _};
use sw_settings::{Bytes, SessionSettings};
use ww_api::prelude::MaxLen;

/// Opens a clip named `file` into the bench's session, onto a tape of its own when `own_tape`, and lets it be read;
/// whether it was offered a tape of its own, and where it went.
pub(crate) async fn open(bench: &Bench, file: &str, own_tape: bool) -> (bool, TapeRun) {
    let file = bench.root.path().join(file);
    clip(&file);
    let file = file.to_str().expect("a scratch path is text");
    let session = bench.served.session();
    let opened = session.tapes().open_sound(&Bench::person(), path(file), None, own_tape).await.expect("opened");
    (opened.offer_own_tape, bench.read(opened).await)
}

/// A recording of the plug's current onto `onto`, 1 ms on, stopped.
async fn record(bench: &Bench, onto: RecordOntoOwned) {
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    let sources = crate::record::sources("pw0", &["plug.current"]);
    let capture = bench.served.capture();
    capture
        .record(&Bench::person(), RecordSpecOwned { sources: Some(sources), onto })
        .await
        .expect("recording");
    capture.stop(&Bench::person(), None).await.expect("it records");
}

async fn tapes(bench: &Bench) -> Vec<TapeInfoOwned> {
    bench.served.session().tapes().list(&Bench::person()).await.expect("readable").into_inner()
}

/// Each tape's name with the kinds of its runs.
async fn layout(bench: &Bench) -> Vec<(String, Vec<RunKind>)> {
    let tapes = tapes(bench).await;
    tapes
        .iter()
        .map(|tape| (tape.name.as_str().to_owned(), tape.runs.iter().map(|run| run.kind).collect()))
        .collect()
}

/// Every track of `run`.
fn tracks_of(bench: &Bench, run: RunId) -> Vec<TrackRef> {
    let captures = bench.commands.captures();
    let state = captures.store().project().state();
    let held = state.runs.get(&run).expect("a run of the store");
    let own = captures.store().own_tracks(run).expect("described");
    held.tracks.difference(&own).map(|track| TrackRef { run, track: *track }).collect()
}

#[tokio::test(start_paused = true)]
async fn two_sounds_and_a_recording_make_one_tape_of_three_runs_that_a_save_keeps() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let (_, first) = open(&bench, "one.wav", false).await;
    let (_, second) = open(&bench, "two.wav", false).await;
    assert_eq!(first.tape, second.tape, "both on tape 1");
    record(&bench, RecordOntoOwned::Gathering).await;
    let three = vec![("tape-1".to_owned(), vec![RunKind::File, RunKind::File, RunKind::Recording])];
    assert_eq!(layout(&bench).await, three);

    let file = kept.path().join("three.wwt");
    let cx = Bench::person();
    bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    drop(bench);
    let bench = Bench::on_files();
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    assert_eq!(layout(&bench).await, three, "the project keeps them");
    assert!(tapes(&bench).await[0].gathers, "tape 1 still gathers");
}

#[tokio::test(start_paused = true)]
async fn a_source_heavy_from_its_start_records_onto_a_tape_of_its_own() {
    let bench = Bench::new();
    open(&bench, "one.wav", false).await;
    let sdr = MaxLen::new("sdr".to_owned()).expect("short");
    record(&bench, RecordOntoOwned::Own { name: Some(sdr) }).await;
    let own = vec![
        ("tape-1".to_owned(), vec![RunKind::File]),
        ("sdr".to_owned(), vec![RunKind::Recording]),
    ];
    assert_eq!(layout(&bench).await, own);
    assert!(!tapes(&bench).await[1].gathers, "it takes nothing else");
    record(&bench, RecordOntoOwned::Gathering).await;
    assert_eq!(layout(&bench).await[0].1, [RunKind::File, RunKind::Recording], "the next recording joins tape 1");
}

#[tokio::test(start_paused = true)]
async fn a_file_past_the_setting_is_offered_a_tape_of_its_own() {
    let bench = Bench::new();
    bench.commands.use_session_settings(SessionSettings {
        new_tape_offer_bytes: Bytes::new(1),
        ..SessionSettings::default()
    });
    let (offer, offered) = open(&bench, "big.wav", false).await;
    assert!(offer, "a file past the setting is offered a tape of its own");
    let (offer, own) = open(&bench, "big2.wav", true).await;
    assert!(!offer, "a file on a tape of its own is offered nothing");
    assert_ne!(own.tape, offered.tape);
    let names: Vec<_> = tapes(&bench).await.iter().map(|tape| tape.name.as_str().to_owned()).collect();
    assert_eq!(names, ["tape-1", "big2.wav"], "a file's own tape is named after it");
}

#[tokio::test(start_paused = true)]
async fn an_extract_moves_two_tracks_to_a_new_tape_and_an_undo_takes_it_back() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let (_, first) = open(&bench, "one.wav", false).await;
    let (_, second) = open(&bench, "two.wav", false).await;
    record(&bench, RecordOntoOwned::Gathering).await;
    let moved: Vec<TrackRef> = [first.run, second.run].iter().flat_map(|run| tracks_of(&bench, *run)).collect();
    assert_eq!(moved.len(), 2, "a sound track per file");
    let tracks = MaxLen::new(moved).expect("two tracks");
    let tape: TapeId = session.tapes().extract(&cx, tracks, Some(name("files"))).await.expect("extracted");
    let split = vec![
        ("files".to_owned(), vec![RunKind::File, RunKind::File]),
        ("tape-1".to_owned(), vec![RunKind::Recording]),
    ];
    assert_eq!(layout(&bench).await, split);
    assert!(
        tapes(&bench).await.iter().any(|info| info.tape == tape && !info.gathers),
        "the new tape gathers nothing"
    );

    session.history().undo(&cx).await.expect("undone");
    let one = vec![("tape-1".to_owned(), vec![RunKind::File, RunKind::File, RunKind::Recording])];
    assert_eq!(layout(&bench).await, one, "the runs are back on tape 1");
    let part = MaxLen::new(vec![TrackRef { run: first.run, track: sw_api_types::TrackId(0xdead) }]).expect("one");
    let unknown = Some(SessionError::Lookup { lookup: sw_api_types::LookupError::UnknownTrack });
    assert_eq!(refused(session.tapes().extract(&cx, part, None).await), unknown);
}
