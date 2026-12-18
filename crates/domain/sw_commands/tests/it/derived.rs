//! Derived tracks saved by the setting of their kind (TL-230): a result left out stays in RAM as an unsaved run,
//! counted in the session's memory, and is computed again when the project opens; one the setting saves opens with
//! its data.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::{clicks, ended};
use crate::memory::storage;
use crate::project::at;
use crate::session::refused;
use crate::spectrogram::{SMALL, shows, sound};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_session_api::{
    Analyses as _, BurstsSettings, JobStateOwned, Project as _, RateSettingsOwned, ResultLane, Session as _, SessionError, SpectrogramInfo,
};
use sw_settings::{AnalysisKind, AnalysisSettings, Bytes, SaveData};
use ww_si::Nanos;

/// The default analysis settings with the spectrogram's data saved as `save` says.
fn spectrogram_saved(save: SaveData) -> AnalysisSettings {
    AnalysisSettings {
        spectrogram: AnalysisKind { save, ..AnalysisSettings::default().spectrogram },
        ..AnalysisSettings::default()
    }
}

/// The bytes the files under `path` take, a file or a folder.
fn bytes_under(path: &Path) -> u64 {
    let Ok(meta) = std::fs::metadata(path) else { return 0 };
    if !meta.is_dir() {
        return meta.len();
    }
    let entries = std::fs::read_dir(path).expect("a folder reads");
    entries.map(|entry| bytes_under(&entry.expect("an entry").path())).sum()
}

/// The bytes project `file` takes on disk, with its folder of files.
fn project_bytes(file: &Path) -> u64 {
    let files = file.with_file_name(format!("{}.files", file.file_stem().and_then(|s| s.to_str()).expect("a name")));
    bytes_under(file) + bytes_under(&files)
}

/// Computes the spectrogram of a sound file as `settings` say and saves the session to `file`: the spectrogram, and the
/// bytes its unsaved run held when it was one.
async fn saved_with(settings: AnalysisSettings, file: &Path) -> (SpectrogramInfo, Option<u64>) {
    let bench = Bench::on_files();
    bench.commands.use_analysis_settings(settings);
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    let before = storage(&bench).await;
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let made = analysed(&session, &cx).await.spectrograms.first().copied().expect("one spectrogram");
    let store = bench.commands.captures().store().clone();
    let held = store.is_unsaved(made.output.run).then(|| {
        let held = store.unsaved_held(made.output.run).expect("an unsaved run holds");
        assert!(held.bytes > 0, "it holds its data in RAM: {held:?}");
        held.bytes
    });
    if let Some(held) = held {
        let after = storage(&bench).await;
        let grew = after.in_memory.get().saturating_sub(before.in_memory.get());
        assert!(grew >= held, "the session's RAM counts the unsaved run: {grew} of {held}");
    }
    session.project().save_as(&cx, at(file)).await.expect("saved");
    assert!(shows(&store, made.output.run), "its lane still shows after the save");
    (made, held)
}

/// A bench with project `file` saved with a sound file and opened again, and the spectrogram computed of its sound.
async fn on_disk_with_spectrogram(file: &Path) -> (Bench, SpectrogramInfo) {
    let cx = Bench::person();
    {
        let bench = Bench::on_files();
        sound(&bench).await;
        bench.served.session().project().save_as(&cx, at(file)).await.expect("saved");
    }
    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(file)).await.expect("opened");
    let input = crate::spectrogram::sound_of(&bench);
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let made = analysed(&session, &cx).await.spectrograms.first().copied().expect("one spectrogram");
    (bench, made)
}

/// Saved both ways: left out, the project is smaller by about the spectrogram, and opened again computes it as a job
/// to the same steps; saved, it opens with its data and no job.
#[tokio::test(start_paused = true)]
async fn a_spectrogram_is_left_out_by_default_and_saved_when_the_setting_says() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let (left_file, saved_file) = (kept.path().join("left.wwt"), kept.path().join("saved.wwt"));
    let cx = Bench::person();
    let (left, held) = saved_with(AnalysisSettings::default(), &left_file).await;
    let held = held.expect("by default a spectrogram is an unsaved run");
    let (saved, none) = saved_with(spectrogram_saved(SaveData::Always), &saved_file).await;
    assert_eq!(none, None, "saved by its setting, it is written into the project");
    let (left_bytes, saved_bytes) = (project_bytes(&left_file), project_bytes(&saved_file));
    assert!(
        saved_bytes >= left_bytes + held / 2,
        "the saved project holds the spectrogram: {saved_bytes} vs {left_bytes}, the run held {held}"
    );

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&left_file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.spectrograms;
    let job = listed.first().and_then(|found| found.job).expect("computed again as a job");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let again = analysed(&session, &cx).await.spectrograms.first().copied().expect("one");
    assert_eq!((again.input, again.settings, again.steps), (left.input, left.settings, left.steps), "the same lane");
    let store = bench.commands.captures().store().clone();
    assert!(shows(&store, again.output.run), "its lane shows");
    assert!(store.is_unsaved(again.output.run), "left out again at the next save");

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&saved_file)).await.expect("opened");
    let found = analysed(&session, &cx).await.spectrograms.first().copied().expect("the saved spectrogram");
    assert_eq!(found, SpectrogramInfo { job: None, ..saved }, "found with its data, not computed again");
}

/// A spectrogram left out at its start is kept by a later save of the project on disk once its setting says so: not
/// while it holds more than `under`, then once the setting allows its size.
#[tokio::test(start_paused = true)]
async fn a_later_save_keeps_an_unsaved_spectrogram_its_setting_now_saves() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let made = {
        let (bench, made) = on_disk_with_spectrogram(&file).await;
        let session = bench.served.session();
        let store = bench.commands.captures().store().clone();
        let held = store.unsaved_held(made.output.run).expect("unsaved by default").bytes;
        assert!(storage(&bench).await.in_memory.get() >= held, "a project on disk counts the unsaved run in RAM");

        bench.commands.use_analysis_settings(spectrogram_saved(SaveData::Under(Bytes::new(held - 1))));
        session.project().save(&cx).await.expect("saved");
        assert!(store.is_unsaved(made.output.run), "larger than the setting allows: left out");
        bench.commands.use_analysis_settings(spectrogram_saved(SaveData::Under(Bytes::new(held))));
        session.project().save(&cx).await.expect("saved");
        assert!(!store.is_unsaved(made.output.run), "within the setting: kept");
        assert!(shows(&store, made.output.run), "its lane shows");
        made
    };
    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let found = analysed(&session, &cx).await.spectrograms.first().copied().expect("the kept spectrogram");
    assert_eq!(found, SpectrogramInfo { job: None, ..made }, "opens with its data");
    session
        .analyses()
        .drop(&cx, found.input, sw_session_api::AnalysisKind::Spectrogram, ResultLane(0))
        .await
        .expect("dropped");
    let store = bench.commands.captures().store().clone();
    assert!(!shows(&store, found.output.run), "a kept spectrogram drops as any saved result");
}

/// A dropped spectrogram that was never saved lets its RAM go (TL-234).
#[tokio::test(start_paused = true)]
async fn a_dropped_unsaved_spectrogram_lets_its_ram_go() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    let store = bench.commands.captures().store().clone();
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let first = analysed(&session, &cx).await.spectrograms.first().map(|s| s.output.run).expect("one");
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun again");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(!store.unsaved_runs().contains(&first), "the replaced one is discarded");
    session
        .analyses()
        .drop(&cx, input, sw_session_api::AnalysisKind::Spectrogram, ResultLane(0))
        .await
        .expect("dropped");
    assert!(store.unsaved_runs().is_empty(), "nothing unsaved is left");
    assert_eq!(store.unsaved_total().expect("counted").0, 0, "no RAM held for it");
}

/// A result over an unsaved one is unsaved too, whatever its own setting: a saved run may not read an unsaved one.
#[tokio::test(start_paused = true)]
async fn a_rate_of_unsaved_bursts_is_unsaved() {
    let bench = Bench::on_files();
    let never = AnalysisKind { save: SaveData::Never, ..AnalysisSettings::default().rate };
    bench
        .commands
        .use_analysis_settings(AnalysisSettings { bursts: never, ..AnalysisSettings::default() });
    let session = bench.served.session();
    let cx = Bench::person();
    let input = clicks(&bench).await;
    let job = session
        .analyses()
        .start(&cx, input, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())
        .await
        .expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let bursts = analysed(&session, &cx).await.bursts.first().expect("one").output;
    let store = bench.commands.captures().store().clone();
    assert!(store.is_unsaved(bursts.run), "bursts left out by their setting");
    let every = RateSettingsOwned::every(Nanos::new(350_000_000), Nanos::new(350_000_000));
    let job = session.analyses().start(&cx, bursts, Some(ResultLane(0)), every.into()).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let rate = analysed(&session, &cx).await.rates.first().expect("one").output;
    assert!(store.is_unsaved(rate.run), "a rate of unsaved bursts is unsaved");
}

/// A copy of a project on disk leaves its unsaved spectrogram behind, and computes it again in the copy.
#[tokio::test(start_paused = true)]
async fn a_copy_of_a_project_on_disk_computes_its_unsaved_spectrogram_again() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let (file, copy) = (kept.path().join("first.wwt"), kept.path().join("copy.wwt"));
    let cx = Bench::person();
    {
        let bench = Bench::on_files();
        sound(&bench).await;
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    }
    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let input = crate::spectrogram::sound_of(&bench);
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let made = analysed(&session, &cx).await.spectrograms.first().copied().expect("one spectrogram");
    session.project().save_as(&cx, at(&copy)).await.expect("copied");
    let listed = analysed(&session, &cx).await.spectrograms;
    let job = listed.first().and_then(|found| found.job).expect("computed again in the copy");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let again = analysed(&session, &cx).await.spectrograms.first().copied().expect("one");
    assert_eq!((again.settings, again.steps), (made.settings, made.steps), "the same lane");
    let store = bench.commands.captures().store().clone();
    assert!(shows(&store, again.output.run), "its lane shows in the copy");
}

/// A result a save kept into the project drops at once, before the project opens again.
#[tokio::test(start_paused = true)]
async fn a_result_a_save_kept_drops_at_once() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let (bench, made) = on_disk_with_spectrogram(&file).await;
    let session = bench.served.session();
    let store = bench.commands.captures().store().clone();
    bench.commands.use_analysis_settings(spectrogram_saved(SaveData::Always));
    session.project().save(&cx).await.expect("saved");
    assert!(!store.is_unsaved(made.output.run), "kept by the save");
    bench.commands.captures().drop_run(made.output.run).expect("a kept result drops");
    assert!(!shows(&store, made.output.run), "nothing shows it");
}

/// `session.analyses.keep` keeps a spectrogram its setting leaves out: the save writes its data and the project opens
/// with it (TL-242). A track no analysis writes is not found.
#[tokio::test(start_paused = true)]
async fn a_kept_spectrogram_is_saved_whatever_its_setting() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let made = {
        let (bench, made) = on_disk_with_spectrogram(&file).await;
        let session = bench.served.session();
        let store = bench.commands.captures().store().clone();
        assert!(store.is_unsaved(made.output.run), "left out by default");
        assert_eq!(refused(session.analyses().keep(&cx, made.input).await), Some(SessionError::NotFound), "the sound");
        session.analyses().keep(&cx, made.output).await.expect("kept");
        assert!(!store.is_unsaved(made.output.run), "saved into the project's folder");
        session.analyses().keep(&cx, made.output).await.expect("kept already");
        session.project().save(&cx).await.expect("saved");
        made
    };
    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let found = analysed(&session, &cx).await.spectrograms.first().copied().expect("the kept spectrogram");
    assert_eq!(found, SpectrogramInfo { job: None, ..made }, "opens with its data, not computed again");
}

/// An untitled session's first Save As keeps an unsaved spectrogram its setting saves, and one the person kept: the
/// copy opens with their data (TL-230, TL-242).
#[tokio::test(start_paused = true)]
async fn an_untitled_save_as_keeps_what_the_setting_or_the_person_keeps() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    for keep in [false, true] {
        let file = kept.path().join(format!("ice-{keep}.wwt"));
        let cx = Bench::person();
        let made = {
            let bench = Bench::on_files();
            let save = if keep {
                SaveData::Never
            } else {
                SaveData::Under(Bytes::new(u64::MAX))
            };
            bench.commands.use_analysis_settings(spectrogram_saved(save));
            let session = bench.served.session();
            let input = sound(&bench).await;
            let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
            assert_eq!(bench.ended(job).await, JobStateOwned::Done);
            let made = analysed(&session, &cx).await.spectrograms.first().copied().expect("one spectrogram");
            if keep {
                session.analyses().keep(&cx, made.output).await.expect("kept");
            }
            session.project().save_as(&cx, at(&file)).await.expect("saved");
            made
        };
        let bench = Bench::on_files();
        let session = bench.served.session();
        session.open(&cx, at(&file)).await.expect("opened");
        let found = analysed(&session, &cx).await.spectrograms.first().copied().expect("the kept spectrogram");
        assert_eq!(found, SpectrogramInfo { job: None, ..made }, "kept by {keep}: opens with its data");
    }
}
