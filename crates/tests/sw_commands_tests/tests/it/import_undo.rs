//! One import is one entry of the history (FILE-2, FILE-4, FILE-10): undo takes away all that came with it, redo brings
//! all of it back, and a read that does not end leaves nothing on the timeline.

use crate::Bench;
use crate::files::sound;
use crate::import::samples_of;
use crate::onto::{layers, onto, track_of};
use crate::project::at as project_at;
use crate::sound::{clip, path};
use eventfull_feed_store::StoreRecordings;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime, TapeId, TapeRun};
use sw_data::import::Importer;
use sw_session_api::{
    FileOpened, History as _, JobStateOwned, Jobs as _, OntoStart, OpenedFile, Project as _, Session as _, Spill, Tapes as _,
};
use sw_sound_testkit::Clip;
use ww_si::Nanos;

/// Session time 0.
const ZERO: SessionTime = SessionTime::new(Nanos::new(0));

/// What the person sees of the tapes: each with its runs, where they start and end.
type Shown = Vec<(TapeId, Vec<(RunId, SessionTime, Option<SessionTime>)>)>;

async fn shown(bench: &Bench) -> Shown {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let runs = |tape: &sw_session_api::TapeInfoOwned| tape.runs.iter().map(|run| (run.run, run.start, run.end)).collect();
    tapes.iter().map(|tape| (tape.tape, runs(tape))).collect()
}

async fn undo(bench: &Bench) {
    bench.served.session().history().undo(&Bench::person()).await.expect("undone");
}

async fn redo(bench: &Bench) {
    bench.served.session().history().redo(&Bench::person()).await.expect("redone");
}

/// The clip `name` in the bench's folder, each sample near a value, of so many bytes.
fn wav(bench: &Bench, name: &str, (bytes, value): (u16, i64)) -> String {
    let file = bench.root.path().join(name);
    let values: Vec<i64> = (0..9_600).map(|k| value + k % 100).collect();
    Clip { rate: 192_000, bytes }.wav(&file, &values).expect("written");
    file.to_str().expect("text").to_owned()
}

/// One undo brings back what `before` was, one redo what is there now.
async fn one_undo_one_redo(bench: &Bench, before: &Shown, way: &str) {
    let after = shown(bench).await;
    assert_ne!(&after, before, "{way}: something came");
    undo(bench).await;
    assert_eq!(&shown(bench).await, before, "{way}: one undo takes all of it away");
    redo(bench).await;
    assert_eq!(shown(bench).await, after, "{way}: one redo brings all of it back");
}

/// Opens `file` in a tape of its own and lets it be read.
async fn on_its_own(bench: &Bench, file: &str) -> TapeRun {
    let opened = bench.served.session().tapes().open_sound(&Bench::person(), path(file), None, true).await;
    bench.read(opened.expect("opened")).await
}

#[tokio::test(start_paused = true)]
async fn each_way_in_is_one_undo_and_one_redo() {
    let bench = Bench::new();
    let file = wav(&bench, "take.wav", (2, 1_000));
    let mut before = shown(&bench).await;
    let first = sound(&bench, &file, Some(ZERO)).await;
    one_undo_one_redo(&bench, &before, "opened at a time").await;

    before = shown(&bench).await;
    sound(&bench, &file, None).await;
    one_undo_one_redo(&bench, &before, "opened now").await;

    before = shown(&bench).await;
    on_its_own(&bench, &file).await;
    one_undo_one_redo(&bench, &before, "in a tape of its own").await;

    let track = track_of(&bench, first.run);
    let later = SessionTime::new(Nanos::new(10_000_000_000));
    for (way, start) in [("appended", OntoStart::Append), ("onto a track at a time", OntoStart::At(later))] {
        let layered = layers(&bench, track.track);
        before = shown(&bench).await;
        let placed = onto(&bench, &file, track, start).await;
        one_undo_one_redo(&bench, &before, way).await;
        assert_eq!(layers(&bench, track.track).last(), Some(&placed.run), "{way}: on top again");
        assert_eq!(layers(&bench, track.track).len(), layered.len() + 1, "{way}: one layer more");
    }

    let dated = bench.root.path().join("dated.wav");
    Clip { rate: 192_000, bytes: 2 }
        .wav_created(&dated, &[8; 1_920], "2026-12-17T09:30:00")
        .expect("written");
    before = shown(&bench).await;
    onto(&bench, dated.to_str().expect("text"), track, OntoStart::FileTime).await;
    one_undo_one_redo(&bench, &before, "at the time of the file").await;
}

/// The runs a wider file replaced come back with one undo, as they were, and go again with one redo.
#[tokio::test(start_paused = true)]
async fn a_widened_track_gets_its_own_runs_back() {
    let bench = Bench::new();
    let (narrow, wide) = (wav(&bench, "narrow.wav", (2, 1_000)), wav(&bench, "wide.wav", (4, 0x0123_4567)));
    let first = sound(&bench, &narrow, Some(ZERO)).await;
    let track = track_of(&bench, first.run);
    onto(&bench, &narrow, track, OntoStart::Append).await;
    let (before, old) = (shown(&bench).await, layers(&bench, track.track));
    let values = samples_of(&bench, first.run);

    onto(&bench, &wide, track, OntoStart::Append).await;
    let new = layers(&bench, track.track);
    assert_eq!(new.len(), 3, "both written anew, and the file: {new:?}");
    assert!(old.iter().all(|run| !new.contains(run)), "none of the runs before: {new:?}");
    one_undo_one_redo(&bench, &before, "widened").await;
    assert_eq!(layers(&bench, track.track), new, "the wider runs again");
    undo(&bench).await;
    assert_eq!(layers(&bench, track.track), old, "the runs before");
    assert_eq!(samples_of(&bench, first.run), values, "with every sample");
    let timeline = bench.commands.captures().store().timeline().expect("a timeline");
    assert!(timeline.track(track.track).expect("the track").holes(None).is_empty(), "no run shows as missing");
}

/// What an agent opens is a step of the agent's history: its undo takes that alone, and the person's import stays.
#[tokio::test(start_paused = true)]
async fn an_agents_import_is_a_step_of_the_agent() {
    let bench = Bench::new();
    let file = wav(&bench, "take.wav", (2, 1_000));
    on_its_own(&bench, &file).await;
    let before = shown(&bench).await;
    let agent = Bench::agent();
    let opened = bench.served.session().tapes().open_sound(&agent, path(&file), None, true).await;
    bench.read(opened.expect("opened")).await;
    let after = shown(&bench).await;
    assert_eq!(after.len(), before.len() + 1);
    bench.served.session().history().undo(&agent).await.expect("undone");
    assert_eq!(shown(&bench).await, before, "the person's stays");
    bench.served.session().history().redo(&agent).await.expect("redone");
    assert_eq!(shown(&bench).await, after);
}

/// The same file twice is two imports: each has its own run, and each its own undo.
#[tokio::test(start_paused = true)]
async fn the_same_file_twice_is_two_undos() {
    let bench = Bench::new();
    let file = wav(&bench, "take.wav", (2, 1_000));
    let nothing = shown(&bench).await;
    let first = sound(&bench, &file, Some(ZERO)).await;
    let one = shown(&bench).await;
    let second = sound(&bench, &file, Some(ZERO)).await;
    assert_ne!(first.run, second.run, "a run of its own");
    assert_eq!(samples_of(&bench, first.run), samples_of(&bench, second.run), "both whole");
    undo(&bench).await;
    assert_eq!(shown(&bench).await, one, "the second went");
    undo(&bench).await;
    assert_eq!(shown(&bench).await, nothing, "then the first");
    redo(&bench).await;
    assert_eq!(shown(&bench).await, one, "and it comes back alone");
}

/// The person renames a tape and removes another file while a file is read: all of it stands, and the import and the
/// removal have an undo each. A name is no step of the history.
#[tokio::test(start_paused = true)]
async fn an_edit_while_a_file_is_read_keeps_its_own_undo() {
    let bench = Bench::new();
    let cx = Bench::person();
    let file = wav(&bench, "take.wav", (2, 1_000));
    let first = on_its_own(&bench, &file).await;
    let other = on_its_own(&bench, &file).await;
    let name = async |bench: &Bench| {
        let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
        tapes.iter().find(|tape| tape.tape == first.tape).expect("listed").name.to_string()
    };
    let tapes = bench.served.session();
    let opened = tapes.tapes().open_sound(&cx, path(&file), None, true).await.expect("opened");
    tapes
        .tapes()
        .rename(&cx, first.tape, crate::session::name("bench 1"))
        .await
        .expect("renamed meanwhile");
    tapes.tapes().remove_file_run(&cx, other.run).await.expect("removed meanwhile");
    let second = bench.read(opened).await;
    let has = async |run: RunId| shown(&bench).await.iter().any(|(_, runs)| runs.iter().any(|(shown, ..)| *shown == run));
    assert_eq!((has(second.run).await, has(other.run).await), (true, false), "both stand");
    assert_eq!(name(&bench).await, "bench 1", "and the name");
    undo(&bench).await;
    assert_eq!((has(second.run).await, has(other.run).await), (false, false), "the file went alone");
    undo(&bench).await;
    assert!(has(other.run).await, "then the removal");
    assert_eq!(name(&bench).await, "bench 1", "the name stays");
}

/// A file that was removed is hidden, not deleted.
#[tokio::test(start_paused = true)]
async fn a_removed_file_comes_back_by_undo() {
    let bench = Bench::new();
    let file = wav(&bench, "take.wav", (2, 1_000));
    let at = sound(&bench, &file, Some(ZERO)).await;
    let (before, values) = (shown(&bench).await, samples_of(&bench, at.run));
    bench.served.session().tapes().remove_file_run(&Bench::person(), at.run).await.expect("removed");
    assert!(shown(&bench).await.iter().all(|(_, runs)| runs.iter().all(|(run, ..)| *run != at.run)), "gone");
    undo(&bench).await;
    assert_eq!(shown(&bench).await, before, "back by one undo");
    assert_eq!(samples_of(&bench, at.run), values, "with every sample");
}

/// Begins to read `file` and answers what it said, before any of it is read.
async fn begun(bench: &Bench, file: &str) -> OpenedFile {
    let reply = bench.served.session().tapes().open_file(&Bench::person(), path(file), Some(ZERO), Spill::Ask).await;
    let FileOpened::Sound(opened) = reply.expect("begun") else {
        panic!("a sound, read at once")
    };
    opened
}

/// What a worker writes to the app: once `after` bytes went, `then` runs and says whether it lives on.
struct Until<F> {
    says: std::io::PipeWriter,
    after: usize,
    then: Option<F>,
}

impl<F: FnOnce() -> bool> Write for Until<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.after == 0
            && let Some(then) = self.then.take()
        {
            if !then() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.after = usize::MAX;
        }
        let written = self.says.write(bytes)?;
        self.after = self.after.saturating_sub(written);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.says.flush()
    }
}

/// The app's readers over pipes, as the worker serves them; once one gave [`HALF`] bytes, `then` runs and says whether
/// that worker lives on.
fn worker(then: impl Fn() -> bool + Clone + Send + Sync + 'static) -> Importer {
    Importer::played_by(move |hears, says| {
        let says = Until { says, after: HALF, then: Some(then.clone()) };
        // a worker that is gone, or one the app is done with
        eventfull_table_program::serve_readers_over(sw_readers::built_in(), hears, says, || Ok(())).ok();
    })
}

/// Bytes of a sound that are far more than the answers before it, and far less than all of [`long`].
const HALF: usize = 1 << 20;

/// A clip of 4 MB of noise-like samples; its path.
fn long(bench: &Bench) -> String {
    let file = bench.root.path().join("long.wav");
    let values: Vec<i64> = (0..2_000_000_i64).map(|k| k * 7_919 % 60_000 - 30_000).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(&file, &values).expect("written");
    file.to_str().expect("text").to_owned()
}

/// The project file as it lay on the disk half way through a read, as after a crash: opened, it holds what was there
/// before the read, and the run of the read is taken back.
#[tokio::test(start_paused = true)]
async fn a_crash_half_way_leaves_nothing_after_a_new_start() {
    let bench = Bench::on_files();
    let cx = Bench::person();
    let [project, crashed] = ["kept.sw", "crashed.sw"].map(|name| bench.root.path().join(name));
    let kept = sound(&bench, &wav(&bench, "take.wav", (2, 1_000)), Some(ZERO)).await;
    bench.served.session().project().save_as(&cx, project_at(&project)).await.expect("saved");
    let before = shown(&bench).await;
    let (from, to) = (project.clone(), crashed.clone());
    // once: the copy is the project in front later
    let copied = Arc::new(AtomicBool::new(false));
    bench
        .commands
        .use_importer(worker(move || copied.swap(true, Ordering::Relaxed) || std::fs::copy(&from, &to).is_ok()));
    let long = long(&bench);
    let half = sound(&bench, &long, Some(ZERO)).await;
    assert_ne!(shown(&bench).await, before, "here it came to its end");

    bench.served.session().open(&cx, project_at(&crashed)).await.expect("opened");
    let runs = |shown: &Shown| shown.iter().flat_map(|(_, runs)| runs.iter().map(|(run, ..)| *run)).collect::<Vec<_>>();
    assert_eq!(runs(&shown(&bench).await), [kept.run], "only what was there");
    assert_nothing_left(&bench);
    let again = sound(&bench, &long, Some(ZERO)).await;
    assert_ne!(again.run, half.run, "and the file can be read anew");
    undo(&bench).await;
    assert_eq!(runs(&shown(&bench).await), [kept.run]);
}

/// The project in front holds no run of an import that did not end.
fn assert_nothing_left(bench: &Bench) {
    let left = StoreRecordings::left_over(bench.commands.captures().store(), |_| true).expect("read");
    assert!(left.is_empty(), "nothing left over: {left:?}");
}

/// A worker that dies while it gives the sound: the job says so, nothing stays, and the next file is read by a new one.
#[tokio::test(start_paused = true)]
async fn a_worker_that_dies_leaves_nothing_and_the_next_file_is_read() {
    let bench = Bench::new();
    let lives = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&lives);
    bench.commands.use_importer(worker(move || now.load(Ordering::Relaxed)));
    let long = long(&bench);
    let before = shown(&bench).await;
    let opened = begun(&bench, &long).await;
    let JobStateOwned::Failed { error: why } = bench.ended(opened.job).await else {
        panic!("its reader is gone")
    };
    assert!(!why.is_empty(), "it says why");
    assert_eq!(shown(&bench).await, before, "nothing on the timeline");
    assert_nothing_left(&bench);
    lives.store(true, Ordering::Relaxed);
    let next = sound(&bench, &long, Some(ZERO)).await;
    assert_eq!(samples_of(&bench, next.run).len(), 2_000_000, "a new worker reads all of it");
}

/// A file that changed between the look and the read is refused, never half of each.
#[tokio::test(start_paused = true)]
async fn a_file_that_changed_since_the_look_leaves_nothing() {
    let bench = Bench::new();
    let file = PathBuf::from(wav(&bench, "take.wav", (2, 1_000)));
    let before = shown(&bench).await;
    let opened = begun(&bench, file.to_str().expect("text")).await;
    clip(&file);
    let JobStateOwned::Failed { error: why } = bench.ended(opened.job).await else {
        panic!("another file now")
    };
    assert!(why.contains("changed"), "{why:?}");
    assert_eq!(shown(&bench).await, before, "nothing on the timeline");
}

/// A file cut off after its head keeps its good part; one with no sound at all is refused before a run begins.
#[tokio::test(start_paused = true)]
async fn a_file_of_nothing_is_refused_before_a_run_begins() {
    let bench = Bench::new();
    let file = bench.root.path().join("empty.wav");
    std::fs::write(&file, b"RIFF\x04\0\0\0WAVE").expect("written");
    let reply = bench
        .served
        .session()
        .tapes()
        .open_file(&Bench::person(), path(file.to_str().expect("text")), None, Spill::Ask)
        .await;
    assert!(reply.is_err(), "no sound in it: {reply:?}");
    assert!(shown(&bench).await.is_empty(), "nothing on the timeline");
    assert!(bench.served.session().jobs().list(&Bench::person()).await.expect("the jobs").is_empty(), "no job");
}
