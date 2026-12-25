//! `session.exports` through the gate (FILE-15): the settings in force, a file written as a job, and where a path may
//! point for the person and for an agent.

use crate::Bench;
use crate::files::sound;
use crate::sound::{clip, path};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_items::export::{ExportDecimal, ExportSeparator, ExportSettings};
use sw_session_api::{
    EXPORT_FORMAT_ID_MAX, ExportRefused, ExportWhatOwned, Exports as _, JobId, JobStateOwned, Session as _, SessionError,
    SpectrumExportOwned, SpectrumWindow,
};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The id of a format.
fn id(format: &str) -> MaxLen<String, EXPORT_FORMAT_ID_MAX> {
    MaxLen::new(format.to_owned()).expect("a short id")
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

/// Starts the export of `what` as CSV to `to` for the caller of `cx`.
async fn start(
    bench: &Bench,
    cx: &CallContext,
    what: &ExportWhatOwned,
    (to, replace): (&str, bool),
) -> Result<JobId, CallError<SessionError>> {
    let session = bench.served.session();
    session
        .exports()
        .start(cx, what.clone(), id("csv"), ExportSettings::default(), path(to), replace)
        .await
}

#[tokio::test(start_paused = true)]
async fn an_export_is_a_job_that_writes_the_file_whole() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let to = bench.root.path().join("out");
    let to_text = to.to_str().expect("text");
    let job = start(&bench, &Bench::person(), &what, (to_text, false)).await.expect("started");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let written = std::fs::read_to_string(to.with_extension("csv")).expect("the extension of the format");
    assert!(written.contains("Frequency"), "{written}");

    let again = start(&bench, &Bench::person(), &what, (to_text, false)).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Exists))), "{again:?}");
    let job = start(&bench, &Bench::person(), &what, (to_text, true)).await.expect("written over");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
}

#[tokio::test(start_paused = true)]
async fn a_persons_relative_path_is_in_the_projects_folder() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let job = start(&bench, &Bench::person(), &what, ("tones.csv", false)).await.expect("started");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(
        bench.root.path().join("projects").join("tones.csv").is_file(),
        "not in the folder the app was started in"
    );
    let again = start(&bench, &Bench::person(), &what, ("tones.csv", false)).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Exists))), "{again:?}");
}

#[tokio::test(start_paused = true)]
async fn a_project_is_never_exported_over() {
    let bench = Bench::on_files();
    let what = spectrum(&bench).await;
    let to = bench.root.path().join("bench.WWT");
    let refused = start(&bench, &Bench::person(), &what, (to.to_str().expect("text"), true)).await;
    assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument: {refused:?}");
    assert!(!to.exists());
}

/// The agent's export of `what` to `to`, which the person approves.
async fn agent_exports(bench: &Bench, what: &ExportWhatOwned, to: &str) -> Result<JobId, CallError<SessionError>> {
    let served = Arc::clone(&bench.served);
    let (what, to) = (what.clone(), path(to));
    let call = tokio::spawn(async move {
        served
            .session()
            .exports()
            .start(&Bench::agent(), what, id("csv"), ExportSettings::default(), to, false)
            .await
    });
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

#[tokio::test(start_paused = true)]
async fn the_projects_settings_go_before_the_programs_and_a_calls_before_both() {
    let bench = Bench::new();
    let what = spectrum(&bench).await;
    let session = bench.served.session();
    let cx = Bench::person();
    let semicolon = ExportSettings {
        separator: Some(ExportSeparator::Semicolon),
        ..ExportSettings::default()
    };
    session.exports().set_project_settings(&cx, semicolon).await.expect("kept");
    let defaults = session.exports().defaults(&cx).await.expect("read");
    assert_eq!(defaults.project, semicolon);
    assert_eq!(defaults.program.separator, Some(ExportSeparator::Comma));

    // The comma as decimal sign agrees with the project's semicolon, not with the program's comma.
    let comma = ExportSettings { decimal: Some(ExportDecimal::Comma), ..ExportSettings::default() };
    let shown = session.exports().preview(&cx, what.clone(), id("csv"), comma).await.expect("a preview");
    assert!(
        shown.rows.iter().flat_map(|row| row.cells.iter().flatten()).any(|cell| cell.contains(',')),
        "{:?}",
        shown.rows
    );
    let both = ExportSettings { separator: Some(ExportSeparator::Comma), ..comma };
    let refused = session.exports().preview(&cx, what, id("csv"), both).await;
    assert!(
        matches!(refused, Err(CallError::Api(SessionError::Export { why: ExportRefused::SameMark }))),
        "{refused:?}"
    );
    let refused = session.exports().set_project_settings(&cx, comma).await;
    assert!(
        matches!(refused, Err(CallError::Api(SessionError::Export { why: ExportRefused::SameMark }))),
        "{refused:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_sound_is_offered_in_every_format() {
    let bench = Bench::new();
    let ExportWhatOwned::Spectrum(asked) = spectrum(&bench).await else {
        panic!("a spectrum")
    };
    let session = bench.served.session();
    let formats = session.exports().formats(&Bench::person()).await.expect("the formats");
    let offers = session.exports().offers(&Bench::person(), asked.track.track).await.expect("the offers");
    assert_eq!(offers.len(), formats.len());
    assert!(offers.iter().all(|offer| offer.off.is_none()), "{offers:?}");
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
    let job = start(&bench, &Bench::person(), &what, ("notes.md", false)).await.expect("a person names any file");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(projects.join("notes.md").is_file());
}
