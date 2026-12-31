//! The results of the analyses when a session leaves its project's store (TL-278): a save elsewhere takes them along
//! and computes nothing again, and a close lets the project open to write again in the same process.

use crate::analyses::analysed;
use crate::derived::{on_disk_with_spectrogram, spectrogram_saved};
use crate::joining::folder_project;
use crate::project::at;
use crate::spectrogram::{SMALL, shows, sound, sound_of};
use crate::{Bench, TokioTasks};
use std::sync::Arc;
use sw_analyses_api::{Analyses as _, ResultLane, SpectrogramInfo, SpectrogramSettings};
use sw_api::Scopewright as _;
use sw_session_api::{JobId, JobStateOwned, Jobs as _, Project as _, Session as _};
use sw_session_host::HeldTasks;
use sw_settings::SaveData;
use ww_si::Count;

/// The jobs of the bench's session that computed a spectrogram, or still do.
async fn computing(bench: &Bench) -> Vec<JobId> {
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("the jobs");
    jobs.iter().filter(|job| job.path.as_str().contains("analyses")).map(|job| job.id).collect()
}

/// The one spectrogram of the bench's session.
async fn only(bench: &Bench) -> SpectrogramInfo {
    let listed = analysed(&bench.served.session(), &Bench::person()).await.spectrograms;
    assert_eq!(listed.len(), 1, "one spectrogram: {listed:?}");
    listed.first().copied().expect("one")
}

/// Asserts that `made`, computed by the jobs `before`, is the session's spectrogram still: no job more, the same run,
/// drawn and unsaved.
async fn assert_moved(bench: &Bench, made: SpectrogramInfo, before: &[JobId]) {
    assert_eq!(computing(bench).await, before, "nothing is computed again");
    assert_eq!(only(bench).await, SpectrogramInfo { job: None, ..made }, "the same result");
    let store = bench.commands.captures().store().clone();
    assert!(shows(&store, made.output.run), "its lane shows");
    assert!(store.is_unsaved(made.output.run), "unsaved still");
}

/// A plain save leaves an unsaved spectrogram as it is, and a copy of the project takes it along; both read the same.
#[tokio::test(start_paused = true)]
async fn a_save_and_a_copy_compute_no_spectrogram_again() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let (file, copy) = (kept.path().join("first.wwt"), kept.path().join("copy.wwt"));
    let cx = Bench::person();
    let (bench, made) = on_disk_with_spectrogram(&file).await;
    let session = bench.served.session();
    let before = computing(&bench).await;
    assert!(!before.is_empty(), "computed by a job");

    session.project().save(&cx).await.expect("saved");
    assert_eq!(computing(&bench).await, before, "a save computes nothing");
    assert_eq!(only(&bench).await, made, "the same result");

    session.project().save_as(&cx, at(&copy)).await.expect("copied");
    assert_moved(&bench, made, &before).await;

    let next = session.analyses().start(&cx, made.input, Some(made.lane), SMALL.into()).await.expect("begun again");
    assert_eq!(bench.ended(next).await, JobStateOwned::Done, "the copy computes on");
}

/// The first save of a project kept as a folder of pieces joins it into one file, and takes its spectrogram along.
#[tokio::test(start_paused = true)]
async fn a_joined_project_computes_no_spectrogram_again() {
    let bench = Bench::on_files();
    let folder = bench.root.path().join("old.wwt");
    folder_project(&folder);
    let session = bench.served.session();
    let cx = Bench::person();
    session.open(&cx, at(&folder)).await.expect("opened");
    let input = sound(&bench).await;
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let (made, before) = (only(&bench).await, computing(&bench).await);

    session.project().save(&cx).await.expect("saved");
    assert!(folder.is_file(), "joined into one file");
    assert_moved(&bench, made, &before).await;
}

/// Computed, saved, closed and opened again in one process: the project opens to write, its spectrogram is computed from
/// its recipe and drawn, and asking for it again ends done.
#[tokio::test(start_paused = true)]
async fn a_project_closed_and_opened_again_draws_its_spectrogram_and_computes_on() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("test.wwt");
    let cx = Bench::person();
    let (bench, made) = on_disk_with_spectrogram(&file).await;
    let session = bench.served.session();
    session.project().save(&cx).await.expect("saved");
    session.project().close(&cx).await.expect("closed");
    session.open(&cx, at(&file)).await.expect("opened again");
    assert!(!session.current(&cx).await.expect("the session").read_only, "opened to write");

    let job = only(&bench).await.job.expect("computed from its recipe");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let again = only(&bench).await;
    assert_eq!(
        (again.input, again.settings, again.steps),
        (made.input, made.settings, made.steps),
        "the same result"
    );
    assert!(shows(bench.commands.captures().store(), again.output.run), "its lane shows");

    let other = SpectrogramSettings { fft: Count::new(2048), ..SMALL };
    let asked = session.analyses().start(&cx, made.input, Some(made.lane), other.into()).await.expect("begun");
    assert_eq!(bench.ended(asked).await, JobStateOwned::Done, "asking again answers");
    assert!(shows(bench.commands.captures().store(), only(&bench).await.output.run), "the new one shows");
}

/// Closes a project while its spectrogram, saved as `save` says, is still computed, then opens it again: the job stops,
/// the project opens to write, and no part of the spectrogram passes for the whole.
async fn closed_while_computing(save: SaveData) {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("test.wwt");
    let cx = Bench::person();
    {
        let bench = Bench::on_files();
        sound(&bench).await;
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    }
    let tasks = Arc::new(HeldTasks::new(sw_jobs::spectrogram::TASK, Arc::new(TokioTasks)));
    let bench = Bench::on_files_on(tasks.clone());
    bench.commands.use_analysis_settings(spectrogram_saved(save));
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let input = sound_of(&bench);
    session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    let held = tasks.take().expect("the job is held");
    session.project().save(&cx).await.expect("saved");
    session.project().close(&cx).await.expect("closed");
    session.open(&cx, at(&file)).await.expect("opened again");
    assert!(!session.current(&cx).await.expect("the session").read_only, "{save:?}: opened to write");

    held.await;
    let resumed = tasks.take().expect("computed again from its recipe");
    resumed.await;
    let job = only(&bench).await.job.expect("its job");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done, "{save:?}: computed whole");
    let again = only(&bench).await;
    assert!(again.steps.get() > 0, "{save:?}: with its steps");
    assert!(shows(bench.commands.captures().store(), again.output.run), "{save:?}: its lane shows");
}

#[tokio::test(start_paused = true)]
async fn a_close_stops_an_unsaved_spectrogram_still_computed() {
    closed_while_computing(SaveData::Never).await;
}

#[tokio::test(start_paused = true)]
async fn a_close_stops_a_saved_spectrogram_still_computed() {
    closed_while_computing(SaveData::Always).await;
}
