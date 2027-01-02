//! A quit of the app closes the file of every open project (PLAT-8): its last piece ends with its index, as after a
//! close of the project, never as after a crash.

use crate::project::{at, scratch};
use crate::record::{of_pw0, record};
use crate::session::{cycle, name};
use crate::{Bench, WALL_ZERO};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, SystemTime};
use sw_api::Scopewright as _;
use sw_api_types::RunId;
use sw_capture_api::Capture as _;
use sw_commands::{Limits, SESSION};
use sw_session_api::{Project as _, Session as _, TapeInfoOwned, Tapes as _};

/// Whether the project file at `file` was closed: it ends with the tail a close writes after the final index.
fn closed(file: &Path) -> bool {
    let bytes = std::fs::read(file).expect("the project file");
    let tail = bytes.len().checked_sub(ww_tape::TAIL_LEN).expect("longer than a tail");
    ww_tape::Tail::read(&bytes[tail..]).is_ok()
}

/// A bench with its project saved at `file`, which records.
async fn recording_into(file: &Path) -> Bench {
    let bench = Bench::on_files();
    cycle(&bench).await;
    bench.served.session().project().save_as(&Bench::person(), at(file)).await.expect("saved");
    record(&bench, of_pw0(&["plug.current"])).await.expect("recording");
    assert!(bench.commands.records());
    bench
}

#[tokio::test(start_paused = true)]
async fn dropping_the_commands_closes_a_saved_project() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let bench = recording_into(&file).await;
    assert!(!closed(&file), "open while it records");
    drop(bench);
    assert!(closed(&file), "its last piece has its final index");
}

/// Whatever still holds the commands, such as a call on its way, the quit closes the files; what drops later changes
/// nothing.
#[tokio::test(start_paused = true)]
async fn a_quit_closes_each_open_project_once_and_keeps_what_it_recorded() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let (first, second) = (kept.path().join("first.wwt"), kept.path().join("second.wwt"));
    let cx = Bench::person();
    let bench = recording_into(&first).await;
    let session = bench.served.session();
    session.tab(&cx, SESSION).await.expect("its tab keeps session 1 open");
    session.new(&cx, name("second")).await.expect("room for one more");
    cycle(&bench).await;
    session.project().save_as(&cx, at(&second)).await.expect("saved");

    bench.commands.quit();
    assert!(!bench.commands.any_records(), "the recording ended");
    assert!(closed(&first) && closed(&second), "both files closed, the bench still there");
    let bytes = [&first, &second].map(|file| std::fs::read(file).expect("the file"));
    bench.commands.quit();
    drop(bench);
    assert_eq!([&first, &second].map(|file| std::fs::read(file).expect("the file")), bytes, "ended once");

    let again = Bench::on_files();
    let opened = again.served.session().open(&cx, at(&first)).await.expect("opened");
    let runs = again.commands.captures_of(opened).expect("open").store().project().state().runs.len();
    assert_eq!(runs, 2, "the bench run and the recording");
}

/// A project left before the quit closed then, and stays as it was.
#[tokio::test(start_paused = true)]
async fn a_quit_after_a_project_was_left_closes_the_one_open_now() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let (left, now) = (kept.path().join("left.wwt"), kept.path().join("now.wwt"));
    let cx = Bench::person();
    let bench = recording_into(&left).await;
    let session = bench.served.session();
    session.project().discard_and_close(&cx).await.expect("closed");
    assert!(closed(&left), "closed as it was left");
    let before = std::fs::read(&left).expect("the file");
    cycle(&bench).await;
    session.project().save_as(&cx, at(&now)).await.expect("saved");
    record(&bench, of_pw0(&["plug.current"])).await.expect("recording");
    assert!(!closed(&now), "open while it records");

    bench.commands.quit();
    assert!(closed(&now));
    assert_eq!(std::fs::read(&left).expect("the file"), before, "the project left is not touched");
}

/// An untitled project in RAM with something in it spills to the untitled folder, closed, and is offered back; the quit
/// leaves no second copy when the commands drop.
#[tokio::test(start_paused = true)]
async fn a_quit_keeps_an_untitled_project_in_a_closed_file() {
    let bench = Bench::on_files();
    cycle(&bench).await;
    assert!(scratch(&bench).is_empty(), "in RAM");
    bench.commands.quit();
    let [file] = scratch(&bench).try_into().expect("one scratch file");
    assert!(closed(&file));
    let Bench { commands, served, device, hub, root, .. } = bench;
    drop((commands, served, device, hub));
    let yesterday = SystemTime::now() - Duration::from_secs(86_400);
    let dated = std::fs::File::options().append(true).open(&file).expect("the scratch file opens");
    dated.set_modified(yesterday).expect("its time is set");
    drop(dated);

    let again = Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default());
    assert_eq!(scratch(&again), [file.clone()], "one file still");
    let found = again.served.session().untitled(&Bench::person()).await.expect("readable");
    assert_eq!(found.len(), 1, "offered back: {found:?}");
    assert!(closed(&file), "the start looked into it and closed it");
    let written = std::fs::metadata(&file).and_then(|meta| meta.modified()).expect("its time");
    assert_eq!(written, yesterday, "a look does not make it newer, so it still ages");
}

/// A table alone is something to keep: a quit writes it to a closed file, and the next start offers it back.
#[tokio::test(start_paused = true)]
async fn a_quit_keeps_an_untitled_project_that_holds_only_a_table() {
    let bench = Bench::on_files();
    crate::data_tables::fill(&bench, &Bench::person(), false, &[1.0, 2.0]).await.expect("whole");
    bench.commands.quit();
    let [file] = scratch(&bench).try_into().expect("one scratch file");
    let Bench { commands, served, device, hub, root, .. } = bench;
    drop((commands, served, device, hub));
    let again = Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default());
    let found = again.served.session().untitled(&Bench::person()).await.expect("readable");
    assert_eq!(found.len(), 1, "offered back: {found:?}");
    assert_eq!(scratch(&again), [file]);
}

/// An untitled project with nothing in it leaves no file.
#[tokio::test(start_paused = true)]
async fn a_quit_leaves_no_file_of_an_empty_untitled_project() {
    let bench = Bench::on_files();
    bench.commands.quit();
    assert!(scratch(&bench).is_empty());
}

/// What the disk refused once, such as while another program held the file, is written as the app quits (REC-22).
#[tokio::test(start_paused = true)]
async fn a_quit_writes_what_is_remembered_of_a_device_and_was_not_kept() {
    let bench = Bench::on_files();
    let file = sw_paths::Folders::under(bench.root.path().to_owned()).sources();
    std::fs::create_dir_all(&file).expect("a folder in the file's place");
    bench.commands.keeper().change("card-a", |input| input.name = Some("Bench mic".to_owned()));
    std::fs::remove_dir(&file).expect("nothing was written there");

    bench.commands.quit();

    let again = Bench::on_files_again(bench.root, [8; 16], WALL_ZERO, Limits::default());
    assert_eq!(again.commands.keeper().of("card-a").name.as_deref(), Some("Bench mic"));
}

/// A window that closes lets go of the session it showed; the project stays open for the window that still shows it.
#[tokio::test(start_paused = true)]
async fn a_project_another_window_shows_stays_open() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("shown.wwt");
    let bench = recording_into(&file).await;
    let window = bench.commands.window().expect("a window opens");
    assert_eq!(window.commands().focused(), bench.commands.focused(), "both show it");
    drop(window);
    assert!(bench.commands.records(), "it records on");
    assert!(!closed(&file), "open still");
    cycle(&bench).await;
    bench.commands.quit();
    assert!(closed(&file));
}

/// A recording nobody was asked about, as at a logout, is on its tape once the project opens again.
#[tokio::test(start_paused = true)]
async fn a_quit_puts_a_recording_not_saved_on_its_tape() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let bench = recording_into(&file).await;
    bench.commands.quit();
    drop(bench);

    let again = Bench::on_files();
    let cx = Bench::person();
    again.served.session().open(&cx, at(&file)).await.expect("opened");
    let tapes = again.served.session().tapes().list(&cx).await.expect("listed");
    let runs: usize = tapes.iter().map(|tape| tape.runs.len()).sum();
    assert_eq!(runs, 2, "the bench run and the recording: {tapes:?}");
}

/// What a person sees of the project at `file`, opened by another process: its tapes, how many acts, and the runs its
/// timeline shows. A run discarded stays in the file's log, which only grows, on no tape and not shown.
async fn seen_in(file: &Path) -> (Vec<TapeInfoOwned>, usize, BTreeSet<RunId>) {
    let again = Bench::on_files();
    let cx = Bench::person();
    let id = again.served.session().open(&cx, at(file)).await.expect("opened");
    let tapes = again.served.session().tapes().list(&cx).await.expect("listed").into_inner();
    let snapshot = again.commands.captures_of(id).expect("open").store().snapshot().expect("a snapshot");
    let shown = snapshot.layers.values().flatten().map(|layer| layer.run).collect();
    (tapes, again.acts().await.len(), shown)
}

/// A recording stopped and then discarded with its project stays gone: the quit, which stores what nobody was asked
/// about, does not bring it back. So it is for the only session, which goes on untitled, and for one beside another,
/// which ends.
#[tokio::test(start_paused = true)]
async fn a_quit_does_not_bring_back_a_discarded_recording() {
    for beside in [false, true] {
        let kept = tempfile::tempdir().expect("a folder that outlives the bench");
        let file = kept.path().join("saved.wwt");
        let cx = Bench::person();
        let bench = Bench::on_files();
        cycle(&bench).await;
        let session = bench.served.session();
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        session.project().close(&cx).await.expect("nothing to save");
        let before = seen_in(&file).await;
        assert_eq!(before.0.iter().map(|tape| tape.runs.len()).sum::<usize>(), 1, "the bench run: {before:?}");

        if beside {
            session.tab(&cx, SESSION).await.expect("its tab keeps session 1 open");
            session.new(&cx, name("other")).await.expect("room for one more");
        }
        session.open(&cx, at(&file)).await.expect("opened");
        record(&bench, of_pw0(&["plug.current"])).await.expect("recording");
        tokio::time::advance(Duration::from_millis(5)).await;
        bench.served.capture().stop(&cx, None).await.expect("it records");
        assert!(session.current(&cx).await.expect("the session").unsaved, "the recording is not saved");
        session.project().discard_and_close(&cx).await.expect("discarded");
        let discarded = std::fs::read(&file).expect("the file");

        bench.commands.quit();
        drop(bench);
        assert_eq!(std::fs::read(&file).expect("the file"), discarded, "the quit wrote nothing, beside: {beside}");
        assert_eq!(seen_in(&file).await, before, "as before the recording, beside: {beside}");
    }
}

/// A sound file opened and discarded goes with its bursts and with their rate, both saved by default as they are found.
#[tokio::test(start_paused = true)]
async fn a_discard_takes_the_results_over_what_it_discards_along() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let cx = Bench::person();
    let bench = Bench::on_files();
    cycle(&bench).await;
    let session = bench.served.session();
    session.project().save_as(&cx, at(&file)).await.expect("saved");
    session.project().close(&cx).await.expect("nothing to save");
    let before = seen_in(&file).await;

    session.open(&cx, at(&file)).await.expect("opened");
    let bursts = crate::rate::bursts(&bench).await;
    let rates = crate::rate::counted(&bench, bursts, crate::rate::windows()).await;
    let rate = rates.first().expect("one result").output.run;
    let store = bench.commands.captures().store().clone();
    assert!(!store.is_unsaved(bursts.run) && !store.is_unsaved(rate), "both are in the file");
    session.project().discard_and_close(&cx).await.expect("discarded");
    bench.commands.quit();
    drop((bench, store));
    assert_eq!(seen_in(&file).await, before, "as before the file was opened");
}
