//! A disk without room for what a keep rule holds in RAM (REC-27): a save, a close and a quit fail, lose nothing and go on once
//! there is room; only the person gives the data up. And a saved project whose file does not open again.

use crate::keep_rules::{CONSOLE, STEP, known_track, rule, set, text};
use crate::project::{at, scratch};
use crate::reads::{everything, listed, page, query, span};
use crate::record::{of_pw0, record, recorded};
use crate::session::{name, refused};
use crate::{Bench, DISK_FREE};
use eventfull_store::OpLog;
use std::path::PathBuf;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{SessionId, TapeRun};
use sw_capture_api::{Capture as _, TrackInfoOwned};
use sw_commands::SESSION;
use sw_session_api::{Project as _, Session as _, SessionError, StorageOwned, Tapes as _};
use wire_weaver::call::CallError;
use ww_si::Count;

/// Chunks recorded: about 1 MiB, far below what the rule holds.
const CHUNKS: u64 = 32;
/// The items of the track: the chunks, and the one recorded before the rule was set.
const ALL: usize = 33;
/// Room for none of it.
const NO_ROOM: u64 = 4 << 10;
/// What the full disk of the tests has left.
const LEFT: u64 = 1 << 10;

/// How many items the track of the recording `tape` has in the project shown, those of its earlier recordings too, read as an
/// agent reads. Each was sent once and reads once.
async fn items(bench: &Bench, tape: TapeRun) -> usize {
    bench.agent_to_front().await;
    let of = |info: &TrackInfoOwned| info.track.run == tape.run;
    let info = listed(bench, everything()).await.into_iter().find(of).expect("the recording has a track");
    let all = page(bench, query(info.track, span(-1_000_000, 1_000_000))).await;
    let mut lines: Vec<_> = all.items.iter().map(|item| item.line.to_string()).collect();
    let count = lines.len();
    lines.sort();
    lines.dedup();
    assert_eq!(lines.len(), count, "nothing is there twice");
    count
}

/// A project on a disk that a test fills, with a recording under a keep rule that ended and lies in RAM only.
struct Full {
    bench: Bench,
    disk: OpLog,
    file: PathBuf,
    tape: TapeRun,
    /// Keeps the folder of the project.
    _folder: tempfile::TempDir,
}

impl Full {
    /// The recording ended, and the disk has no room from then on.
    async fn new() -> Self {
        let recording = Self::recording().await;
        recording.bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
        recording
    }

    /// The recording runs, and the disk has no room from then on.
    async fn recording() -> Self {
        let folder = tempfile::tempdir().expect("a folder that outlives the bench");
        let disk = OpLog::of(folder.path());
        let file = folder.path().join("long.wwt");
        let bench = Bench::on_files();
        let track = known_track(&bench).await;
        set(&bench, track, rule()).await.expect("set");
        bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
        let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
        for n in 0..CHUNKS {
            bench.device.consoles()[0].receive(&text(n));
            tokio::time::sleep(STEP).await;
        }
        recorded(&bench, tape, usize::try_from(CHUNKS).expect("few")).await;
        let full = Self { bench, disk, file, tape, _folder: folder };
        full.fill();
        full
    }

    fn fill(&self) {
        self.disk.give_room(Some(NO_ROOM));
        self.bench.commands.use_disk(|_folder| Ok(LEFT));
    }

    fn make_room(&self) {
        self.disk.give_room(None);
        self.bench.commands.use_disk(|_folder| Ok(DISK_FREE));
    }

    async fn save(&self) -> Result<(), CallError<SessionError>> {
        self.bench.served.session().project().save(&Bench::person()).await
    }

    async fn storage(&self) -> StorageOwned {
        self.bench.served.session().project().storage(&Bench::person()).await.expect("readable")
    }

    async fn unsaved(&self) -> bool {
        self.bench.served.session().current(&Bench::person()).await.expect("open").unsaved
    }

    /// The bytes the project says are in RAM only, which the refusal `error` names with the room missing.
    async fn told(&self, error: Option<SessionError>) -> u64 {
        let Some(SessionError::DiskFull { left, missing }) = error else {
            panic!("no full disk: {error:?}")
        };
        assert!(left.get() > 0, "something is in RAM only");
        assert_eq!(missing.get(), left.get() - LEFT, "what the disk lacks");
        let unwritten = self.storage().await.unwritten.expect("the project tells it");
        assert_eq!((unwritten.left, unwritten.missing, unwritten.writing), (left, Some(missing), false));
        left.get()
    }

    /// The items of the recording in the project file, opened anew once the app let go of it.
    async fn items_in_file(&self) -> usize {
        let again = Bench::on_files();
        again.served.session().open(&Bench::person(), at(&self.file)).await.expect("it opens");
        items(&again, self.tape).await
    }

    /// All that was recorded is in the file.
    async fn is_whole(&self) {
        assert_eq!(self.items_in_file().await, ALL, "nothing was lost");
    }
}

/// A save without room says how much is in RAM only and what the disk lacks; the next one with room writes it all.
#[tokio::test(start_paused = true)]
async fn a_save_on_a_full_disk_loses_nothing_and_goes_on_once_there_is_room() {
    let full = Full::new().await;
    full.told(refused(full.save().await)).await;
    full.told(refused(full.save().await)).await;
    full.make_room();
    full.save().await.expect("there is room");
    assert_eq!(full.storage().await.unwritten, None, "the disk has all");
    full.bench.served.session().project().close(&Bench::person()).await.expect("nothing is unsaved");
    full.is_whole().await;
}

/// A close keeps the project open on a full disk, one of a project that still records too.
#[tokio::test(start_paused = true)]
async fn a_close_on_a_full_disk_keeps_the_project_open() {
    let full = Full::recording().await;
    full.save().await.expect("a recording goes on through a save");
    let close = || async { full.bench.served.session().project().close(&Bench::person()).await };
    full.told(refused(close().await)).await;
    assert!(!full.bench.commands.any_records(), "the recording ended");
    let info = full.bench.served.session().current(&Bench::person()).await.expect("open");
    assert!(info.path.is_some(), "the project is still there: {info:?}");
    full.make_room();
    close().await.expect("there is room");
    full.is_whole().await;
}

/// What is discarded needs no room: a full disk does not hold the close, and the recording is gone.
#[tokio::test(start_paused = true)]
async fn a_discard_on_a_full_disk_closes() {
    let full = Full::new().await;
    full.bench.served.session().project().discard_and_close(&Bench::person()).await.expect("closed");
    let again = Bench::on_files();
    let session = again.served.session();
    session.open(&Bench::person(), at(&full.file)).await.expect("it opens");
    let tapes = session.tapes().list(&Bench::person()).await.expect("listed");
    assert!(
        tapes.iter().flat_map(|tape| tape.runs.iter()).all(|run| run.run != full.tape.run),
        "the recording was discarded"
    );
}

/// Before a quit the app writes what is in RAM only; the session that has no room is named and stays.
#[tokio::test(start_paused = true)]
async fn a_quit_waits_for_room_on_the_disk() {
    let full = Full::new().await;
    let (session, error) = full.bench.commands.finish().await.expect_err("no room");
    assert_eq!(session, SESSION);
    full.told(refused(Err::<(), _>(error))).await;
    let left = full.bench.commands.unfinished();
    assert!(
        left.iter().any(|found| found.session == SESSION && !found.saving),
        "the quit asks about it: {left:?}"
    );
    full.make_room();
    full.bench.commands.finish().await.expect("there is room");
    assert_eq!(full.bench.commands.unfinished(), [], "nothing holds the quit");
    full.bench.commands.quit();
    full.is_whole().await;
}

/// A quit that nobody can be asked about, as at a shutdown, ends all the same: the file opens and a hole says what is missing.
#[tokio::test(start_paused = true)]
async fn a_shutdown_on_a_full_disk_leaves_a_project_that_opens() {
    let full = Full::new().await;
    full.bench.commands.quit();
    assert!(full.items_in_file().await < ALL, "the disk had no room");
}

/// Another project opens beside the one that waits for room, which stays as it is and is saved later.
#[tokio::test(start_paused = true)]
async fn another_project_opens_while_one_waits_for_room() {
    let full = Full::new().await;
    full.told(refused(full.save().await)).await;
    let (session, cx) = (full.bench.served.session(), Bench::person());
    let other: SessionId = session.new(&cx, name("other")).await.expect("room for one more");
    assert_ne!(other, SESSION);
    assert_eq!(full.storage().await.unwritten, None, "the new one waits for nothing");
    session.attach(&cx, SESSION).await.expect("it is still open");
    assert!(full.storage().await.unwritten.is_some(), "the data is still there");
    full.make_room();
    full.save().await.expect("there is room");
    session.project().close(&cx).await.expect("closed");
    full.is_whole().await;
}

/// The project goes nowhere else while data waits: a save under another name says the same and leaves no half copy.
#[tokio::test(start_paused = true)]
async fn a_save_under_another_name_waits_too() {
    let full = Full::new().await;
    let copy = full.file.with_file_name("copy.wwt");
    let save_as = || async { full.bench.served.session().project().save_as(&Bench::person(), at(&copy)).await };
    full.told(refused(save_as().await)).await;
    assert!(!copy.exists(), "no half copy");
    full.make_room();
    save_as().await.expect("there is room");
    assert_eq!(items(&full.bench, full.tape).await, ALL);
}

/// The person gives up what they were told of, and no more; then the project closes.
#[tokio::test(start_paused = true)]
async fn the_person_gives_up_what_the_disk_refuses() {
    let full = Full::new().await;
    let left = full.told(refused(full.save().await)).await;
    let (session, cx) = (full.bench.served.session(), Bench::person());
    let few = session.project().give_up_unwritten(&cx, Count::new(left - 1)).await;
    assert!(crate::project::wrong_state(&few), "more is there than was seen: {few:?}");
    assert!(full.storage().await.unwritten.is_some(), "nothing was lost by that");
    let lost = session.project().give_up_unwritten(&cx, Count::new(left)).await.expect("given up").get();
    assert!(lost > 0 && lost <= left, "{lost} of {left}");
    assert_eq!(full.storage().await.unwritten, None);
    assert!(!full.unsaved().await, "the save before kept the rest");
    session.project().close(&cx).await.expect("closed");
    assert!(full.items_in_file().await < ALL);
}

/// An agent gets the same refusal as the person, and can never choose to lose the data, whatever it was allowed.
#[tokio::test(start_paused = true)]
async fn an_agent_is_told_the_same_and_cannot_give_it_up() {
    let full = Full::new().await;
    full.bench.agent_to_front().await;
    let project = || full.bench.served.session();
    full.save().await.expect_err("no room");
    let served = std::sync::Arc::clone(&full.bench.served);
    let save = tokio::spawn(async move { served.session().project().save(&Bench::agent()).await });
    full.bench.approve_next().await;
    let error = save.await.expect("the task ends");
    let left = full.told(refused(error)).await;
    let error = project()
        .project()
        .give_up_unwritten(&Bench::agent(), Count::new(left))
        .await
        .expect_err("only the person");
    assert!(matches!(error, CallError::Denied(_)), "the gate refuses it: {error:?}");
    let asked = ApprovalFilter { actor: None, pending: true };
    let asked = full.bench.served.actors().approvals(&Bench::person(), asked).await.expect("readable");
    assert!(asked.is_empty(), "nobody is asked to let it: {asked:?}");
    assert!(full.storage().await.unwritten.is_some(), "the data is still there");
}

/// A guest reads the project through another app: they get what is on the disk, hold nothing that waits and can give nothing up.
#[tokio::test(start_paused = true)]
async fn a_guest_reads_the_file_and_cannot_give_it_up() {
    let full = Full::new().await;
    let left = full.told(refused(full.save().await)).await;
    let guest = Bench::on_files_at([8; 16], crate::WALL_ZERO);
    let (session, cx) = (guest.served.session(), Bench::person());
    session.open(&cx, at(&full.file)).await.expect("opened to read");
    assert!(session.current(&cx).await.expect("open").read_only, "the app that records holds the file");
    assert_eq!(
        session.project().storage(&cx).await.expect("readable").unwritten,
        None,
        "nothing waits at the guest's"
    );
    let given = session.project().give_up_unwritten(&cx, Count::new(left)).await;
    assert!(matches!(given, Err(CallError::Denied(_))), "a change is refused: {given:?}");
    guest.commands.finish().await.expect("nothing holds the guest's quit");
    assert!(full.storage().await.unwritten.is_some(), "the data is still there");
    full.make_room();
    full.save().await.expect("there is room");
}

/// A bench whose project, never saved before, has a recording of one item.
async fn with_recording() -> (Bench, TapeRun) {
    let bench = Bench::on_files();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(&bench, tape, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    (bench, tape)
}

/// A file that opens at a later try is gone on in, and nobody is bothered.
#[tokio::test(start_paused = true)]
async fn a_saved_project_that_opens_at_the_second_try_goes_on() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    let (bench, _) = with_recording().await;
    bench.commands.fail_opens(1);
    let file = at(&folder.path().join("saved.wwt"));
    bench.served.session().project().save_as(&Bench::person(), file).await.expect("saved");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("it records into the file");
}

/// A file that opens to read alone is shown, and a recording into it is refused instead of going nowhere.
#[tokio::test(start_paused = true)]
async fn a_saved_project_that_does_not_open_to_write_is_shown_and_not_recorded_into() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    let (bench, tape) = with_recording().await;
    bench.commands.fail_opens(3);
    let file = at(&folder.path().join("saved.wwt"));
    let (session, cx) = (bench.served.session(), Bench::person());
    let saved = session.project().save_as(&cx, file.clone()).await;
    assert_eq!(refused(saved), Some(SessionError::NotOpenedAgain));
    assert_eq!(items(&bench, tape).await, 1, "what was recorded is shown");
    record(&bench, of_pw0(&[CONSOLE])).await.expect_err("nothing is written into it");

    session.project().close(&cx).await.expect("nothing is unsaved");
    session.open(&cx, file).await.expect("it opens again");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("it records into the file");
}

/// A file that does not open at all leaves an untitled project, which records; the file keeps what was saved.
#[tokio::test(start_paused = true)]
async fn a_saved_project_that_does_not_open_at_all_leaves_an_untitled_one() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    let (bench, tape) = with_recording().await;
    bench.commands.fail_opens(4);
    let file = at(&folder.path().join("saved.wwt"));
    let (session, cx) = (bench.served.session(), Bench::person());
    let saved = session.project().save_as(&cx, file.clone()).await;
    assert_eq!(refused(saved), Some(SessionError::NotOpenedAgain));
    assert_eq!(session.current(&cx).await.expect("open").path, None, "an untitled project");
    let new = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("there");
    recorded(&bench, new, 1).await;
    assert_eq!(scratch(&bench), Vec::<PathBuf>::new(), "in RAM");

    session.open(&cx, file).await.expect("the file opens");
    assert_eq!(items(&bench, tape).await, 1, "what was saved is there");
}
