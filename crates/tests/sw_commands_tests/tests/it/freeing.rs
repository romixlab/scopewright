//! The files taken off the timeline deleted for good (FILE-24): what they are told to take is what the project gets smaller
//! by, everything the timeline shows stays, a crash at any step leaves a whole project, and what cannot go is refused.

use crate::bursts::ended;
use crate::edits::comment;
use crate::files::sound;
use crate::import::samples_of;
use crate::made::{append, finish, item, one, volts};
use crate::onto::{layers, track_of};
use crate::project::at as project_at;
use crate::sound::path;
use crate::{Bench, WALL_ZERO};
use futures_lite::future::poll_once;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_analyses_api::{Analyses as _, BurstsSettings, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime};
use sw_capture::{eventfull_store, is_taken_off};
use sw_capture_api::TrackKind;
use sw_commands::{Commands, Limits, NextSteps};
use sw_items::tape::TAPE_PATH;
use sw_session_api::{
    FreedOwned, History as _, JobStateOwned, OffListId, OffTimelineOwned, Project as _, Session as _, SessionError, Tapes as _,
};
use sw_session_host::HeldTasks;
use sw_sound_testkit::Clip;
use wire_weaver::call::CallError;
use ww_si::units::Byte;
use ww_si::{Count, Nanos};

/// The bytes of the samples of each long clip: 2^21 of 32 bits.
const LONG: u64 = 4 << 21;

/// What the deletion of the files that `off` names is told to free at least.
fn frees_min(off: &OffTimelineOwned) -> u64 {
    off.frees_min.expect("nothing stands in the way").get()
}

fn seconds(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000_000))
}

/// A clip of noise at `name`, which no codec makes small: `samples` numbers of xorshift32 from `seed`, 32 bits each.
fn noise_of(bench: &Bench, name: &str, (seed, samples): (u32, u64)) -> String {
    let file = bench.root.path().join(name);
    let mut state = seed;
    let next = |_| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        i64::from(state.cast_signed())
    };
    let values: Vec<i64> = (0..samples).map(next).collect();
    Clip { rate: 192_000, bytes: 4 }.wav(&file, &values).expect("written");
    file.to_str().expect("text").to_owned()
}

/// [noise_of] [LONG] bytes.
fn noise(bench: &Bench, name: &str, seed: u32) -> String {
    noise_of(bench, name, (seed, LONG / 4))
}

/// A project opened from its file, with a file that stays, commented and analysed, a file removed and an import undone.
struct Project {
    bench: Bench,
    file: PathBuf,
    stays: RunId,
}

/// The app of `bench` ended, and a new one started on its files.
fn again(bench: Bench) -> Bench {
    let Bench { commands, served, device, hub, root, .. } = bench;
    drop((commands, served, device, hub));
    Bench::on_files_again(root, [7; 16], WALL_ZERO, Limits::default())
}

/// The project at `file` in the app of `bench` started again.
async fn open_again(bench: Bench, file: &Path) -> Bench {
    let bench = again(bench);
    bench.served.session().open(&Bench::person(), project_at(file)).await.expect("it opens");
    bench
}

/// What the person undoes and does again next.
fn next(bench: &Bench) -> NextSteps {
    bench.commands.next_steps(bench.commands.focused())
}

/// Deletes the files off the timeline of `bench`.
async fn delete_all(bench: &Bench) {
    let (session, cx) = (bench.served.session(), Bench::person());
    let seen = session.project().off_timeline(&cx).await.expect("told").list;
    session.project().delete_off_timeline(&cx, seen).await.expect("deleted");
}

impl Project {
    async fn new() -> Self {
        let bench = Bench::on_files();
        let (session, cx) = (bench.served.session(), Bench::person());
        let file = bench.root.path().join("project/bench.wwt");
        std::fs::create_dir(file.parent().expect("a folder")).expect("made");
        let stays = sound(&bench, &noise(&bench, "stays.wav", 1), Some(seconds(0))).await.run;
        comment(&bench, &cx, "a click here").await;
        let of = track_of(&bench, stays);
        let job = session
            .analyses()
            .start(&cx, of, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())
            .await
            .expect("begun");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
        session.project().save_as(&cx, project_at(&file)).await.expect("saved");
        drop(session);
        let bench = again(bench);
        let session = bench.served.session();
        session.open(&cx, project_at(&file)).await.expect("it opens");
        let removed = sound(&bench, &noise(&bench, "removed.wav", 2), Some(seconds(10))).await;
        session.tapes().remove_file_run(&cx, removed.run).await.expect("removed");
        sound(&bench, &noise(&bench, "undone.wav", 3), Some(seconds(20))).await;
        session.history().undo(&cx).await.expect("undone");
        Self { bench, file, stays }
    }

    async fn off(&self) -> OffTimelineOwned {
        self.bench.served.session().project().off_timeline(&Bench::person()).await.expect("told")
    }

    /// Deletes the files that are off the timeline now.
    async fn delete(&self) -> Result<FreedOwned, CallError<SessionError>> {
        let seen = self.off().await.list;
        self.delete_seen(seen).await
    }

    async fn delete_seen(&self, seen: OffListId) -> Result<FreedOwned, CallError<SessionError>> {
        self.bench.served.session().project().delete_off_timeline(&Bench::person(), seen).await
    }

    /// Why the deletion is refused: what the page is told and what the command answers.
    async fn refused(&self) -> String {
        let off = self.off().await;
        assert_eq!(off.frees_min, None, "nothing is freed while it is refused");
        let told = off.refused.expect("refused").as_str().to_owned();
        let answer = self.delete().await.expect_err("refused").to_string();
        assert!(answer.contains(&told), "the same reason: {told} / {answer}");
        told
    }
}

/// Everything the timeline of `bench` shows: tapes, samples, comments and the results of analyses.
async fn content(bench: &Bench, stays: RunId) -> String {
    let (session, cx) = (bench.served.session(), Bench::person());
    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    let results = session.analyses().list(&cx).await.expect("the analyses").into_inner();
    assert_eq!(results.len(), 1, "the bursts: {results:?}");
    let state = bench.commands.captures().store().project().state();
    let shown: Vec<_> = state.puts.keys().collect();
    // the tapes are told above; their items also list the files kept off them
    let items: Vec<_> = state.items.values().filter(|item| item.payload.ty.path != TAPE_PATH).collect();
    assert!(!items.is_empty(), "the comment");
    let track = track_of(bench, stays).track;
    format!(
        "{tapes:?}\n{results:?}\n{shown:?}\n{items:?}\n{:?}\n{:?}",
        layers(bench, track),
        samples_of(bench, stays)
    )
}

/// The project at `file` opened in an app of its own.
async fn opened(file: &Path) -> Bench {
    let bench = Bench::on_files_of([9; 16], WALL_ZERO, Limits::default());
    bench.served.session().open(&Bench::person(), project_at(file)).await.expect("it opens");
    bench
}

#[tokio::test(start_paused = true)]
async fn the_project_gets_smaller_by_what_was_told_and_shows_the_same() {
    let project = Project::new().await;
    let before = content(&project.bench, project.stays).await;
    let told = project.off().await;
    assert_eq!(told.refused, None);
    let mut names: Vec<_> = told.files.iter().map(|file| file.name.as_ref().expect("a name").as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["removed.wav", "undone.wav"]);
    assert!(told.files.iter().all(|file| file.comes_back), "an undo or a redo shows each");
    assert_eq!(told.count.get(), 2);
    assert!(told.bytes.get() > 2 * LONG, "their samples and more: {told:?}");
    assert!(frees_min(&told) > 2 * LONG, "all of it: {told:?}");
    assert_eq!(content(&project.bench, project.stays).await, before, "asking changes nothing");

    project.bench.served.session().project().save(&Bench::person()).await.expect("saved");
    let size = sw_project_file::bytes(&project.file);
    let freed = project.delete().await.expect("deleted");
    assert_eq!(freed.files.get(), 2);
    let smaller = size - sw_project_file::bytes(&project.file);
    assert!(freed.bytes.get() >= frees_min(&told), "{freed:?}, told {told:?}");
    // the deletion saves first, which may write a little more
    assert!(smaller >= 2 * LONG && smaller <= freed.bytes.get(), "{freed:?}, {smaller} on the disk");
    assert_eq!(content(&project.bench, project.stays).await, before);

    let left = project.off().await;
    assert_eq!((left.count.get(), left.bytes.get()), (0, 0));
    assert_eq!(project.refused().await, "no file was taken off the timeline");
    let Project { bench, file, stays } = project;
    let bench = again(bench);
    bench.served.session().open(&Bench::person(), project_at(&file)).await.expect("it opens");
    assert_eq!(content(&bench, stays).await, before, "opened again");
}

/// A project that began in RAM frees its space in the session that saved it, also when its data had moved to a file of the
/// app before: what stays is as it was, older steps are undone, and the file opens again.
#[tokio::test(start_paused = true)]
async fn a_project_saved_from_ram_frees_its_space_at_once() {
    for spills_first in [false, true] {
        let bench = Bench::on_files();
        let (session, cx) = (bench.served.session(), Bench::person());
        let file = bench.root.path().join("ram.wwt");
        let stays = sound(&bench, &noise(&bench, "stays.wav", 1), Some(seconds(0))).await.run;
        comment(&bench, &cx, "a click here").await;
        let removed = sound(&bench, &noise(&bench, "removed.wav", 2), Some(seconds(10))).await;
        session.tapes().remove_file_run(&cx, removed.run).await.expect("removed");
        if spills_first {
            session.project().spill(&cx).await.expect("moved out of RAM");
        }
        session.project().save_as(&cx, project_at(&file)).await.expect("saved");
        let before = samples_of(&bench, stays);
        let size = sw_project_file::bytes(&file);

        let told = session.project().off_timeline(&cx).await.expect("told");
        assert_eq!(told.refused, None, "spilled first: {spills_first}");
        assert_eq!(told.count.get(), 1);
        session.project().delete_off_timeline(&cx, told.list).await.expect("deleted");
        assert!(sw_project_file::bytes(&file) + LONG <= size, "spilled first: {spills_first}");
        assert_eq!(samples_of(&bench, stays), before);
        let undo = next(&bench).undo.expect("the comment");
        assert_eq!((undo.edit.did.as_str(), undo.over.len()), ("add a comment", 2), "{undo:?}");
        session.history().undo(&cx).await.expect("the comment");
        session.history().redo(&cx).await.expect("the comment again");
        session.project().save(&cx).await.expect("saved after it");
        drop(session);

        let bench = open_again(bench, &file).await;
        assert_eq!(samples_of(&bench, stays), before, "opened again");
        assert_eq!(next(&bench).undo.expect("the comment").edit.did, "add a comment");
    }
}

/// What a kill leaves at each step: the old file with a part of the new one beside it, cut anywhere, then the new file.
#[tokio::test(start_paused = true)]
async fn a_crash_at_any_step_leaves_a_whole_project() {
    let project = Project::new().await;
    let before = content(&project.bench, project.stays).await;
    project.bench.served.session().project().save(&Bench::person()).await.expect("saved");
    let old = std::fs::read(&project.file).expect("read");
    project.delete().await.expect("deleted");
    let new = std::fs::read(&project.file).expect("read");
    let Project { bench, stays, .. } = project;
    drop(bench);

    let cuts = [0, 1, new.len() / 3, new.len() - 1, new.len()].map(|len| (&old, Some(&new[..len])));
    for (n, (file, part)) in cuts.into_iter().chain([(&new, None)]).enumerate() {
        let root = tempfile::tempdir().expect("scratch");
        let at = root.path().join("bench.wwt");
        std::fs::write(&at, file).expect("laid out");
        if let Some(part) = part {
            std::fs::write(eventfull_store::layout::compact_part(&at), part).expect("laid out");
        }
        let bench = opened(&at).await;
        assert_eq!(content(&bench, stays).await, before, "step {n}");
        assert!(!eventfull_store::layout::compact_part(&at).exists(), "step {n}: the part is gone");
        let off = bench.served.session().project().off_timeline(&Bench::person()).await.expect("told");
        assert_eq!(off.count.get(), if part.is_some() { 2 } else { 0 }, "step {n}");
    }
}

/// Measures what deletions free in a project saved from RAM, which lies in pieces of 1 MiB: beside a sound of each size
/// that stays, a file of 4 MiB is imported, removed and deleted, three times. The numbers are printed.
///
/// The rewrite joins small pieces, so a deletion may free more than it was told to.
#[tokio::test(start_paused = true)]
async fn what_deletions_free_beside_sounds_that_stay() {
    const OFF: u64 = 1 << 20;
    for stays in [1 << 17, 1 << 21, 1 << 23] {
        let bench = Bench::on_files();
        let cx = Bench::person();
        let file = bench.root.path().join("measured.wwt");
        sound(&bench, &noise_of(&bench, "stays.wav", (1, stays)), Some(seconds(0))).await;
        bench.served.session().project().save_as(&cx, project_at(&file)).await.expect("saved");
        let bench = again(bench);
        let session = bench.served.session();
        session.open(&cx, project_at(&file)).await.expect("it opens");
        for round in 0..3_u32 {
            let start = seconds(100 + 50 * i64::from(round));
            let off = sound(&bench, &noise_of(&bench, "off.wav", (7 + round, OFF)), Some(start)).await;
            session.tapes().remove_file_run(&cx, off.run).await.expect("removed");
            session.project().save(&cx).await.expect("saved");
            let off = session.project().off_timeline(&cx).await.expect("told");
            let told = frees_min(&off);
            let before = sw_project_file::bytes(&file);
            let freed = session.project().delete_off_timeline(&cx, off.list).await.expect("deleted").bytes.get();
            let after = sw_project_file::bytes(&file);
            eprintln!(
                "{} bytes stay, round {round}: {before} before, told {told}, freed {freed}, {after} after",
                stays * 4
            );
            assert!(told > OFF * 4, "its samples and more: {told}");
            assert!(freed >= told, "freed {freed}, told {told}");
            assert!(after + told <= before, "{after} after {before}, told {told}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_file_on_a_removed_tape_is_deleted_too() {
    let project = Project::new().await;
    let (session, cx) = (project.bench.served.session(), Bench::person());
    let own = session
        .tapes()
        .open_sound(&cx, path(&noise(&project.bench, "tape.wav", 4)), None, true)
        .await
        .expect("opened");
    let own = project.bench.read(own).await;
    session.tapes().remove(&cx, own.tape).await.expect("removed");
    let told = project.off().await;
    let gone: Vec<_> = told.files.iter().filter(|file| !file.comes_back).collect();
    assert_eq!((told.count.get(), gone.len()), (3, 1), "{told:?}");
    assert_eq!(project.delete().await.expect("deleted").files.get(), 3);
}

/// The steps of a deleted file can never be made again. They are stepped over and named, and what was done before
/// them can still be undone.
#[tokio::test(start_paused = true)]
async fn undo_and_redo_step_over_a_deleted_file() {
    let bench = Bench::on_files();
    let cx = Bench::person();
    let file = bench.root.path().join("undone.wwt");
    bench.served.session().project().save_as(&cx, project_at(&file)).await.expect("saved");
    let bench = open_again(bench, &file).await;
    comment(&bench, &cx, "before the file").await;
    let removed = sound(&bench, &noise(&bench, "removed.wav", 2), Some(seconds(10))).await;
    bench.served.session().tapes().remove_file_run(&cx, removed.run).await.expect("removed");
    let undo = next(&bench).undo.expect("the removal");
    assert!(undo.over.is_empty(), "{undo:?}");
    assert_ne!(undo.edit.did, "add a comment");

    delete_all(&bench).await;
    let undo = next(&bench).undo.expect("the comment, made before the save of the deletion");
    assert_eq!((undo.edit.did.as_str(), undo.over.len()), ("add a comment", 2), "{undo:?}");
    let bench = open_again(bench, &file).await;
    let undo = next(&bench).undo.expect("the comment");
    assert_eq!(undo.edit.did, "add a comment");
    assert_eq!(undo.over.len(), 2, "the import and the removal: {undo:?}");
    bench.served.session().history().undo(&cx).await.expect("the comment");
    assert_eq!(next(&bench).undo, None, "nothing is left to undo");
    assert_eq!(next(&bench).redo.expect("the comment again").edit.did, "add a comment");
    bench.served.session().history().redo(&cx).await.expect("the comment again");

    // an import undone, then deleted: its redo is lost
    sound(&bench, &noise(&bench, "undone.wav", 3), Some(seconds(20))).await;
    bench.served.session().history().undo(&cx).await.expect("undone");
    assert!(next(&bench).redo.is_some(), "the import again");
    delete_all(&bench).await;
    let bench = open_again(bench, &file).await;
    assert_eq!(next(&bench).redo, None);
    assert_eq!(next(&bench).undo.expect("the comment").edit.did, "add a comment");
}

/// A track that an undo took back is no file: it is neither listed nor deleted.
#[tokio::test(start_paused = true)]
async fn an_undone_track_stays() {
    let project = Project::new().await;
    project.bench.agent_to_front().await;
    let made = one(&project.bench, TrackKind::Points).await;
    append(&project.bench, made, vec![item(1, volts(1.0))]).await.expect("open");
    finish(&project.bench, made).await.expect("its maker finishes it");
    let digest = |bench: &Bench| {
        let run = bench.commands.captures().store().read_run(made.run).expect("read");
        run.track_digest(made.track).expect("read")
    };
    let before = digest(&project.bench);
    let session = project.bench.served.session();
    session.history().undo(&Bench::agent()).await.expect("the agent's own entry");
    assert_eq!(project.off().await.count.get(), 2, "the files alone");
    assert_eq!(project.delete().await.expect("deleted").files.get(), 2);
    let state = project.bench.commands.captures().store().project().state();
    assert!(is_taken_off(&state, made.run) && !state.runs[&made.run].removed, "it keeps its bytes");
    let Project { bench, file, .. } = project;
    let bench = open_again(bench, &file).await;
    bench.agent_to_front().await;
    bench.served.session().history().redo(&Bench::agent()).await.expect("it can be shown again");
    assert!(!is_taken_off(&bench.commands.captures().store().project().state(), made.run));
    assert_eq!(digest(&bench), before);
}

#[tokio::test(start_paused = true)]
async fn what_stands_in_the_way_is_said() {
    let project = Project::new().await;
    let size = sw_project_file::bytes(&project.file);
    project.bench.commands.answer_disk_left(Count::<Byte, u64>::new(10));
    let told = project.refused().await;
    assert!(told.starts_with("the disk has 10 B free, this needs "), "{told}");
    assert!(sw_project_file::bytes(&project.file) >= size, "nothing was deleted");
    project.bench.commands.answer_disk_left(Count::<Byte, u64>::new(1 << 40));

    crate::record::record(&project.bench, crate::record::of_pw0(&["console[0].received"]))
        .await
        .expect("it records");
    assert_eq!(project.refused().await, "a recording runs: stop it first");
}

#[tokio::test(start_paused = true)]
async fn an_import_under_way_is_waited_for() {
    let project = Project::new().await;
    let (session, cx) = (project.bench.served.session(), Bench::person());
    let file = noise(&project.bench, "more.wav", 5);
    let reading = session.tapes().open_sound(&cx, path(&file), None, true).await.expect("opened");
    assert_eq!(project.off().await.count.get(), 2, "what is being read is not among them");
    assert_eq!(project.refused().await, "a file is being imported: wait for it to end");
    project.bench.read(reading).await;
    assert_eq!(project.delete().await.expect("deleted").files.get(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_project_without_a_file_is_saved_first() {
    let bench = Bench::on_files();
    let run = sound(&bench, &noise(&bench, "a.wav", 1), None).await.run;
    let (session, cx) = (bench.served.session(), Bench::person());
    session.tapes().remove_file_run(&cx, run).await.expect("removed");
    let told = session.project().off_timeline(&cx).await.expect("told");
    assert_eq!(told.count.get(), 1);
    assert_eq!(told.refused.expect("refused").as_str(), "the project has no file yet: save it first");
}

/// What went off the timeline after the look was named to nobody, so nothing is deleted.
#[tokio::test(start_paused = true)]
async fn another_list_than_the_one_seen_is_refused() {
    let project = Project::new().await;
    let seen = project.off().await.list;
    assert_eq!(project.off().await.list, seen, "the same files are the same list");
    let more = sound(&project.bench, &noise(&project.bench, "more.wav", 6), Some(seconds(30))).await;
    let (session, cx) = (project.bench.served.session(), Bench::person());
    assert_eq!(project.off().await.list, seen, "a file on the timeline is not of it");
    session.tapes().remove_file_run(&cx, more.run).await.expect("removed");
    let size = sw_project_file::bytes(&project.file);
    let answer = project.delete_seen(seen).await.expect_err("refused").to_string();
    assert!(answer.contains("the files off the timeline changed: look again"), "{answer}");
    assert_eq!(project.off().await.count.get(), 3, "all are still there");
    assert!(sw_project_file::bytes(&project.file) >= size);
    assert_eq!(project.delete().await.expect("deleted").files.get(), 3);
}

/// The save comes first and lets other calls run: a file taken off during it is no part of what was seen either.
#[tokio::test(start_paused = true)]
async fn a_file_that_goes_during_the_save_stops_the_deletion() {
    let Project { bench, file, .. } = Project::new().await;
    bench.served.session().project().save(&Bench::person()).await.expect("saved");
    let Bench { commands, served, device, hub, root, .. } = bench;
    drop((commands, served, device, hub));
    let tasks = Arc::new(HeldTasks::new(sw_commands::SAVE_TASK, Arc::new(crate::TokioTasks)));
    let bench = Bench::made_on(root, WALL_ZERO, |actors, clock, root| {
        let folders = sw_paths::Folders::under(root.to_owned());
        Commands::on_files(actors, clock, tasks.clone(), folders, [7; 16], Limits::default()).expect("an untitled project")
    });
    let (session, cx) = (bench.served.session(), Bench::person());
    session.open(&cx, project_at(&file)).await.expect("it opens");
    let more = sound(&bench, &noise(&bench, "more.wav", 6), Some(seconds(30))).await;
    let seen = session.project().off_timeline(&cx).await.expect("told");
    assert_eq!((seen.count.get(), &seen.refused), (2, &None));

    let project = session.project();
    let mut call = Box::pin(project.delete_off_timeline(&cx, seen.list));
    assert!(poll_once(&mut call).await.is_none(), "it waits for its job");
    let mut job = tasks.take().expect("the job");
    assert!(poll_once(&mut job).await.is_none(), "it stands in the save");
    session.tapes().remove_file_run(&cx, more.run).await.expect("removed");
    job.await;
    let answer = call.await.expect_err("refused").to_string();
    assert!(answer.contains("the files off the timeline changed: look again"), "{answer}");
    let left = session.project().off_timeline(&cx).await.expect("told");
    assert_eq!(left.count.get(), 3, "all are still there");
}

/// What fails once the files are gone is told beside what was freed, so nobody deletes them again.
#[tokio::test(start_paused = true)]
async fn a_failure_after_the_deletion_is_told_beside_it() {
    let project = Project::new().await;
    let before = content(&project.bench, project.stays).await;
    project.bench.commands.close_after_freeing();
    let freed = project.delete().await.expect("the files are gone");
    assert_eq!(freed.files.get(), 2);
    assert!(freed.bytes.get() > LONG, "{freed:?}");
    assert!(!freed.untidied.expect("it says what failed").is_empty());
    assert_eq!(project.off().await.count.get(), 0, "none is offered again");

    let Project { bench, file, stays } = project;
    let bench = again(bench);
    bench.served.session().open(&Bench::person(), project_at(&file)).await.expect("it opens");
    assert_eq!(content(&bench, stays).await, before);
    let off = bench.served.session().project().off_timeline(&Bench::person()).await.expect("told");
    assert_eq!(off.count.get(), 0, "gone in the file too");
}

/// An agent is asked about it, as about every command that loses data, and the question names the files.
#[tokio::test(start_paused = true)]
async fn an_agent_is_asked_first() {
    let project = Project::new().await;
    project.bench.agent_to_front().await;
    let served = project.bench.served.clone();
    let seen = project.off().await.list;
    let call = tokio::spawn(async move { served.session().project().delete_off_timeline(&Bench::agent(), seen).await });
    let asked = project.bench.pending().await.remove(0);
    assert_eq!(asked.path.as_str(), "session.project.delete_off_timeline");
    let says = asked.says.as_str();
    assert!(says.starts_with("wants to delete 2 files taken off the timeline for good ("), "{says}");
    assert!(says.contains("\"removed.wav\"") && says.contains("\"undone.wav\""), "{says}");
    assert_eq!(project.off().await.count.get(), 2, "nothing goes before the answer");
    project.bench.approve_next().await;
    assert_eq!(call.await.expect("it ends").expect("deleted").files.get(), 2);
}
