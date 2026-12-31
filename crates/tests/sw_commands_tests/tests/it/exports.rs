//! `session.exports` through the gate (FILE-15): the settings in force, a file written as a job, and where a path may
//! point for the person and for an agent.

use crate::Bench;
use crate::files::sound;
use crate::sound::{clip, path};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_exports_api::{
    EXPORT_FORMAT_ID_MAX, EXPORT_SETTINGS_MAX, ExportKind, ExportPreviewOwned, ExportRefused, ExportTargetOwned, ExportWhatOwned,
    Exports as _, SeriesExportOwned, SpectrumExportOwned,
};
use sw_session_api::{JobId, JobStateOwned, Session as _, SessionError, SpectrumWindow};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The name the commands have for the app's own `format`.
pub(crate) fn id(format: &str) -> MaxLen<String, EXPORT_FORMAT_ID_MAX> {
    MaxLen::new(format!("tech.vhrd.scopewright/{format}")).expect("a short id")
}

/// The settings of a call or a project, as JSON by group.
pub(crate) fn settings(json: &str) -> MaxLen<String, EXPORT_SETTINGS_MAX> {
    MaxLen::new(json.to_owned()).expect("a short text")
}

/// The spectrum of all of a sound clip opened into the session of `bench`.
async fn spectrum(bench: &Bench) -> ExportWhatOwned {
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let TapeRun { run, .. } = sound(bench, file.to_str().expect("text"), None).await;
    let described = bench.commands.captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    ExportWhatOwned::Spectrum(SpectrumExportOwned {
        track: sw_api_types::TrackRef {
            run,
            track: sw_capture::eventfull_store::describe::track_def_id(def),
        },
        span: None,
        fft: Count::new(256),
        window: SpectrumWindow::Hann,
        channels: MaxLen::new(Vec::new()).expect("none"),
    })
}

/// Starts the export of `what` as CSV to `to`, over the files `replace` names, for the caller of `cx`.
pub(crate) async fn start(
    bench: &Bench,
    cx: &CallContext,
    what: &ExportWhatOwned,
    (to, replace): (&str, &[&str]),
) -> Result<JobId, CallError<SessionError>> {
    let session = bench.served.session();
    let there = |named: &&str| ExportTargetOwned { path: path(named), exists: true };
    let files = MaxLen::new(replace.iter().map(there).collect()).expect("few files");
    session.exports().start(cx, what.clone(), id("csv"), settings(""), path(to), files).await
}

#[tokio::test(start_paused = true)]
async fn an_export_is_a_job_that_writes_the_file_whole() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let to = bench.root.path().join("out");
    let to_text = to.to_str().expect("text");
    let csv = to.with_extension("csv");
    let csv_text = csv.to_str().expect("text");
    let job = start(&bench, &Bench::person(), &what, (to_text, &[])).await.expect("started");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let written = std::fs::read_to_string(to.with_extension("csv")).expect("the extension of the format");
    assert!(written.contains("Frequency"), "{written}");

    let again = start(&bench, &Bench::person(), &what, (to_text, &[])).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Exists))), "{again:?}");
    let other = start(&bench, &Bench::person(), &what, (to_text, &["other.csv"])).await;
    assert!(matches!(other, Err(CallError::Api(SessionError::Exists))), "another file is named: {other:?}");
    let job = start(&bench, &Bench::person(), &what, (to_text, &[csv_text])).await.expect("written over");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
}

#[tokio::test(start_paused = true)]
async fn a_persons_relative_path_is_in_the_projects_folder() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let job = start(&bench, &Bench::person(), &what, ("tones.csv", &[])).await.expect("started");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(
        bench.root.path().join("projects").join("tones.csv").is_file(),
        "not in the folder the app was started in"
    );
    let again = start(&bench, &Bench::person(), &what, ("tones.csv", &[])).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Exists))), "{again:?}");
}

#[tokio::test(start_paused = true)]
async fn a_project_is_never_exported_over() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let to = bench.root.path().join("bench.WWT");
    let refused = start(&bench, &Bench::person(), &what, (to.to_str().expect("text"), &[to.to_str().expect("text")])).await;
    assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument: {refused:?}");
    assert!(!to.exists());
}

/// The agent's export of `what` to `to`, which the person approves.
pub(crate) async fn agent_exports(bench: &Bench, what: &ExportWhatOwned, to: &str) -> Result<JobId, CallError<SessionError>> {
    let served = Arc::clone(&bench.served);
    let (what, to, none) = (what.clone(), path(to), MaxLen::default());
    let call =
        tokio::spawn(async move { served.session().exports().start(&Bench::agent(), what, id("csv"), settings(""), to, none).await });
    bench.approve_next().await;
    call.await.expect("the task ends")
}

#[tokio::test(start_paused = true)]
async fn an_agent_writes_only_where_it_may() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let to = bench.root.path().join("outside.csv");
    let refused = agent_exports(&bench, &what, to.to_str().expect("text")).await;
    assert!(matches!(refused, Err(CallError::Api(SessionError::PathRefused))), "{refused:?}");
    assert!(!to.exists());
    let job = agent_exports(&bench, &what, "tones").await.expect("in the projects folder");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(bench.root.path().join("projects").join("tones.csv").is_file());
}

/// Any row of `shown` that has a comma in a cell.
fn has_comma(shown: &ExportPreviewOwned) -> bool {
    shown.rows.iter().flat_map(|row| row.cells.iter().flatten()).any(|cell| cell.contains(','))
}

#[tokio::test(start_paused = true)]
async fn the_projects_settings_go_before_the_programs_and_a_calls_before_both() {
    let bench = Bench::new();
    let what = spectrum(&bench).await;
    let session = bench.served.session();
    let cx = Bench::person();
    let semicolon = settings(r#"{"eventfull.csv":{"separator":"Semicolon"}}"#);
    session.exports().set_project_settings(&cx, semicolon.clone()).await.expect("kept");
    let defaults = session.exports().defaults(&cx).await.expect("read");
    assert_eq!(defaults.project, semicolon);
    assert!(defaults.module.contains(r#""separator":"Comma""#), "{}", defaults.module.as_str());

    // The comma as decimal sign agrees with the project's semicolon, not with the comma the module starts with.
    let comma = settings(r#"{"eventfull.text":{"decimal_sign":"Comma"}}"#);
    let shown = session.exports().preview(&cx, what.clone(), id("csv"), comma).await.expect("a preview");
    assert!(has_comma(&shown) && shown.says_refused.is_none(), "{shown:?}");

    let both = settings(r#"{"eventfull.text":{"decimal_sign":"Comma"},"eventfull.csv":{"separator":"Comma"}}"#);
    let shown = session.exports().preview(&cx, what.clone(), id("csv"), both.clone()).await.expect("a preview");
    let refused = shown.says_refused.expect("two marks of one kind");
    assert!(!refused.group.is_empty() && !refused.reason.is_empty(), "{refused:?}");
    let listed = session.exports().text(&cx, what, both).await;
    assert!(listed.is_ok(), "the clipboard's cells are parted by tabs: {listed:?}");
}

#[tokio::test(start_paused = true)]
async fn settings_of_a_module_that_is_not_here_are_kept_and_no_object_is_refused() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let unknown = settings(r#"{"org.example.parquet":{"level":7}}"#);
    session.exports().set_project_settings(&cx, unknown.clone()).await.expect("kept");
    assert_eq!(session.exports().defaults(&cx).await.expect("read").project, unknown);
    for wrong in ["[]", "{", r#"{"eventfull.csv":3}"#] {
        let refused = session.exports().set_project_settings(&cx, settings(wrong)).await;
        assert!(
            matches!(refused, Err(CallError::Api(SessionError::Export { why: ExportRefused::Settings }))),
            "{wrong}: {refused:?}"
        );
    }
    assert_eq!(session.exports().defaults(&cx).await.expect("read").project, unknown, "a refusal changes nothing");
}

#[tokio::test(start_paused = true)]
async fn the_files_an_export_would_write_are_told_with_those_there() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let to = bench.root.path().join("out");
    let session = bench.served.session();
    let cx = Bench::person();
    let asked = async || {
        let to = path(to.to_str().expect("text"));
        session.exports().targets(&cx, what.clone(), id("csv"), settings(""), to).await
    };
    let told =
        |targets: &[ExportTargetOwned]| -> Vec<_> { targets.iter().map(|file| (PathBuf::from(&*file.path.0), file.exists)).collect() };
    let csv = to.with_extension("csv");
    assert_eq!(told(&asked().await.expect("told")), [(csv.clone(), false)]);
    assert!(!csv.exists(), "nothing is written to tell it");
    std::fs::write(&csv, "there").expect("written");
    assert_eq!(told(&asked().await.expect("told")), [(csv, true)]);
}

#[tokio::test(start_paused = true)]
async fn a_sounds_spectrum_is_offered_in_every_format_of_tables() {
    let bench = Bench::new();
    let ExportWhatOwned::Spectrum(asked) = spectrum(&bench).await else {
        panic!("a spectrum")
    };
    let session = bench.served.session();
    let formats = session.exports().formats(&Bench::person()).await.expect("the formats");
    let offers = session.exports().offers(&Bench::person(), asked.track.track).await.expect("the offers");
    let spectra: Vec<_> = offers.iter().filter(|offer| offer.kind == ExportKind::Spectrum).collect();
    let mut given: Vec<_> = spectra.iter().map(|offer| offer.format.as_str()).collect();
    given.sort_unstable();
    assert_eq!(
        given,
        ["arrow", "csv", "json", "mcap", "npz", "tsv", "xlsx"].map(|format| format!("tech.vhrd.scopewright/{format}"))
    );
    let off: Vec<_> = spectra.iter().filter(|offer| offer.off.is_some()).collect();
    let [mcap] = off.as_slice() else {
        panic!("one format is off: {off:?}")
    };
    assert!(mcap.format.as_str().ends_with("/mcap"), "a file of messages with a time: {mcap:?}");
    assert!(mcap.off.as_ref().is_some_and(|why| why.as_str().contains("these rows have none")), "{mcap:?}");
    let known = |id: &str| formats.iter().any(|format| format.id.as_str() == id);
    assert!(offers.iter().all(|offer| known(&offer.format)), "{offers:?}");
}

#[tokio::test(start_paused = true)]
async fn an_agent_exports_a_file_of_the_format_alone() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let projects = bench.root.path().join("projects");
    for name in ["notes.md", "tones.csv.txt", ".tones.csv", ".kept/tones.csv"] {
        let refused = agent_exports(&bench, &what, name).await;
        assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument, {name}: {refused:?}");
        assert!(!projects.join(name).exists(), "{name}");
    }
    let job = start(&bench, &Bench::person(), &what, ("notes.md", &[])).await.expect("a person names any file");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(projects.join("notes.md").is_file());
}

/// SigMF is two files named once: a person is asked for the first name, an agent names both, and either gets both or none
/// (FILE-25).
#[tokio::test(start_paused = true)]
async fn a_recording_goes_out_as_sigmf_in_two_files_named_once() {
    let bench = Bench::on_files();
    let made = crate::made::samples::three(&bench).await;
    let what = ExportWhatOwned::Series(SeriesExportOwned { track: made, span: None, channels: MaxLen::default() });
    let projects = bench.root.path().join("projects");
    let session = bench.served.session();
    let targets = session
        .exports()
        .targets(&Bench::person(), what.clone(), id("sigmf"), settings(""), path("take.sigmf-data"))
        .await;
    let targets = targets.expect("told");
    let named: Vec<_> = targets.iter().map(|file| PathBuf::from(&*file.path.0)).collect();
    assert_eq!(named, [projects.join("take.sigmf-data"), projects.join("take.sigmf-meta")]);

    let samples: Vec<u8> = [1.0_f64, 3.25, 2.0].into_iter().flat_map(f64::to_le_bytes).collect();
    let person = Bench::person();
    let job = session
        .exports()
        .start(&person, what.clone(), id("sigmf"), settings(""), path("take.sigmf-data"), targets)
        .await;
    assert_eq!(bench.ended(job.expect("started")).await, JobStateOwned::Done);
    assert_eq!(std::fs::read(&named[0]).expect("the samples"), samples);
    let meta = std::fs::read(&named[1]).expect("the description");
    let meta: serde_json::Value = serde_json::from_slice(&meta).expect("JSON");
    assert_eq!(meta["global"]["core:datatype"], "rf64_le");

    let agent = async |name: &str, files: &[&str]| {
        let there = |file: &&str| ExportTargetOwned { path: path(file), exists: false };
        let files = MaxLen::new(files.iter().map(there).collect()).expect("few files");
        let (served, what, to) = (Arc::clone(&bench.served), what.clone(), path(name));
        let call = tokio::spawn(async move {
            let session = served.session();
            session.exports().start(&Bench::agent(), what, id("sigmf"), settings(""), to, files).await
        });
        bench.approve_next().await;
        let job = call.await.expect("the task ends").expect("begun");
        bench.ended(job).await
    };
    let ended = agent("agent.sigmf-data", &["agent.sigmf-data", "agent.sigmf-meta"]).await;
    assert_eq!(ended, JobStateOwned::Done);
    assert_eq!(std::fs::read(projects.join("agent.sigmf-data")).expect("the samples"), samples);
    assert!(projects.join("agent.sigmf-meta").is_file());

    let ended = agent("half.sigmf-data", &["half.sigmf-data"]).await;
    let JobStateOwned::Failed { error } = &ended else {
        panic!("a file nobody agreed to: {ended:?}")
    };
    assert!(error.contains("half.sigmf-meta"), "{ended:?}");
    assert!(!projects.join("half.sigmf-data").exists(), "no samples without their description");
}

/// A series a script made is exported as a recorded one: each sample a row, its value exact, its unit named (SCR-1).
#[tokio::test(start_paused = true)]
async fn the_samples_a_script_made_are_exported_exactly() {
    let bench = Bench::new();
    let made = crate::made::samples::three(&bench).await;
    let what = ExportWhatOwned::Series(SeriesExportOwned { track: made, span: None, channels: MaxLen::default() });
    let shown = bench.served.session().exports().preview(&Bench::agent(), what, id("csv"), settings("")).await;
    let shown = shown.expect("a preview");
    let last = |row: &sw_exports_api::ExportRowOwned| row.cells.last().cloned().flatten().map(|cell| cell.to_string());
    let values: Vec<_> = shown.rows.iter().filter_map(last).collect();
    assert_eq!(values, ["1", "3.25", "2"], "{shown:?}");
}

#[tokio::test(start_paused = true)]
async fn an_agent_on_another_pc_is_told_targets_by_their_whole_path() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let far = crate::ended::far(&bench);
    std::fs::create_dir_all(bench.root.path().join("projects/sub")).expect("a folder");
    let session = bench.served.session();
    let targets = session.exports().targets(&far, what.clone(), id("csv"), settings(""), path("sub/out")).await;
    let targets = targets.expect("told");
    let named: Vec<_> = targets.iter().map(|file| PathBuf::from(&*file.path.0)).collect();
    let projects = bench.root.path().canonicalize().expect("it is there").join("projects");
    assert_eq!(named, [projects.join("sub").join("out.csv")]);

    // what it was told is what it agrees to
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move {
        let exports = served.session();
        exports.exports().start(&far, what, id("csv"), settings(""), path("sub/out"), targets).await
    });
    bench.approve_next().await;
    let job = call.await.expect("the task ends").expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(bench.root.path().join("projects/sub/out.csv").is_file());
}
