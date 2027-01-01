//! Programs over tracks (DEC-7): one the person allowed reads a lane or a span of it, its tracks are results as those of a
//! built-in analysis, and a bad one ends its own job only. The programs are real processes.

use super::named::{answer, asked};
use super::served::{GRANTS, allow};
use super::{ExportsApart, NO_LIMIT, PROGRAM, ended, install};
use crate::Bench;
use crate::analyses::{analysed, assert_matches_the_menu};
use crate::project::at;
use crate::split::converter;
use eventfull_module_host::{Grants, Relay};
use std::path::PathBuf;
use std::sync::Arc;
use sw_analyses_api::{Analyses as _, AnalysisKind, AnalysisSettingsOwned, ProgrammedInfoOwned, ProgrammedSettingsOwned, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, Effects, SessionTime, TimeRange, TrackRef};
use sw_commands::Limits;
use sw_export_programs::ModuleKeys;
use sw_program_testkit::SCALE;
use sw_session_api::{JobId, JobStateOwned, Jobs as _, Project as _, Session as _, SessionError};
use sw_settings::ExportsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

const TRACKS_PROGRAM: &str = env!("CARGO_BIN_EXE_sw_test_tracks");
const TRACKS: &str = "tech.vhrd.test-tracks";
/// The version the program says it has.
const VERSION: &str = "1.0.0";
/// The samples of the input, 1 ms apart.
const SAMPLES: i16 = 100;
/// The settings of the honest analysis that are not its own.
const TRIPLE: &str = r#"{"tech.vhrd.test-tracks.scale":{"factor":3.0}}"#;

/// A bench within `limits` with the program in the person's folder, looked for and not allowed; and a track it can read.
fn installed_within(limits: Limits) -> (Bench, TrackRef) {
    let (bench, input, _program) = installed_with(limits, None);
    (bench, input)
}

/// [installed_within], in a build with `keys`; and where the program lies.
fn installed_with(limits: Limits, keys: Option<ModuleKeys>) -> (Bench, TrackRef, PathBuf) {
    let tasks = Arc::new(ExportsApart(tokio::runtime::Handle::current()));
    let bench = Bench::on_files_with([7; 16], crate::WALL_ZERO, limits, tasks);
    let program = install(&bench, "tracks", TRACKS_PROGRAM);
    if let Some(keys) = keys {
        bench.commands.trust_module_keys(keys);
    }
    // a slow PC is no fault of the program
    bench
        .commands
        .use_export_settings(&ExportsSettings { answer_max: NO_LIMIT, ..ExportsSettings::default() });
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
    let (capture, mut writer, input) = converter(&bench, 1);
    writer.push_samples(&(0..SAMPLES).collect::<Vec<i16>>()).expect("written");
    drop(writer);
    capture.close().expect("closed");
    (bench, input, program)
}

/// A bench of a build with `keys` whose program, allowed by the person, runs an analysis that never ends; where the program lies,
/// and the job.
pub(super) async fn stuck(keys: ModuleKeys) -> (Bench, PathBuf, JobId) {
    let (bench, input, program_file) = installed_with(Limits::default(), Some(keys));
    allow(&bench, TRACKS, GRANTS);
    let job = start(&bench, &Bench::person(), (input, program("stuck", ""))).await.expect("begun");
    (bench, program_file, job)
}

/// [installed_within] the usual limits, and allowed by the person with `grants`.
fn allowed_with(grants: Grants) -> (Bench, TrackRef) {
    let (bench, input) = installed_within(Limits::default());
    allow(&bench, TRACKS, grants);
    (bench, input)
}

/// The analysis `id` of the program with `settings`.
fn program(id: &str, settings: &str) -> AnalysisSettingsOwned {
    AnalysisSettingsOwned::Program(ProgrammedSettingsOwned {
        program: MaxLen::new(TRACKS.to_owned()).expect("short"),
        pipeline: MaxLen::new(id.to_owned()).expect("short"),
        settings: MaxLen::new(settings.to_owned()).expect("short"),
    })
}

/// The start of `settings` over `input` on its first lane, by `cx`.
async fn start(
    bench: &Bench,
    cx: &CallContext,
    (input, settings): (TrackRef, AnalysisSettingsOwned),
) -> Result<JobId, CallError<SessionError>> {
    bench.served.session().analyses().start(cx, input, Some(ResultLane(0)), settings).await
}

/// The session's results of programs.
async fn results(bench: &Bench) -> Vec<ProgrammedInfoOwned> {
    analysed(&bench.served.session(), &Bench::person()).await.programmed
}

/// The session's one result of a program.
async fn one(bench: &Bench) -> ProgrammedInfoOwned {
    let mut all = results(bench).await;
    assert_eq!(all.len(), 1, "one result: {all:?}");
    all.remove(0)
}

/// The numbers the track `at` of samples holds.
fn values(bench: &Bench, at: TrackRef) -> Vec<f32> {
    let held = bench.commands.captures().store().read_run(at.run).expect("the run reads");
    let read = held.chain_of(at.track).samples::<f32>(at.track, None).expect("its samples");
    read.runs.into_iter().flat_map(|run| run.values).collect()
}

/// The input times `factor`.
fn times(factor: f32) -> Vec<f32> {
    (0..SAMPLES).map(|value| f32::from(value) * factor).collect()
}

fn ms(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

/// Why the job of the analysis `id` failed. Its lane may show nothing of it, and the honest one must work after it.
async fn fails(bench: &Bench, input: TrackRef, id: &str) -> String {
    let job = start(bench, &Bench::person(), (input, program(id, ""))).await.expect("begun");
    let JobStateOwned::Failed { error } = ended(bench, job).await else {
        panic!("{id} did not fail")
    };
    let left = one(bench).await;
    assert_eq!((left.written.get(), left.version.as_str()), (0, ""), "{id} left something");
    let job = start(bench, &Bench::person(), (input, program(SCALE, ""))).await.expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done, "the honest one after {id}");
    error.to_string()
}

#[tokio::test]
async fn an_allowed_program_gives_tracks_and_new_settings_replace_them() {
    let (bench, input) = allowed_with(GRANTS);
    let job = start(&bench, &Bench::person(), (input, program(SCALE, ""))).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let first = one(&bench).await;
    assert_eq!((first.input, first.version.as_str(), first.span), (input, VERSION, None));
    assert_eq!(values(&bench, first.output), times(2.0), "its own settings");
    assert_eq!(first.more.len(), 1, "the track of its item");
    assert_eq!(first.written.get(), u64::from(SAMPLES.unsigned_abs()) + 1, "the samples and the item");

    let job = start(&bench, &Bench::person(), (input, program(SCALE, TRIPLE))).await.expect("begun again");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let second = one(&bench).await;
    assert_eq!(second.settings.settings.as_str(), TRIPLE);
    assert_eq!(values(&bench, second.output), times(3.0));
    assert_eq!(second.output.track, first.output.track, "on the same lane");

    let session = bench.served.session();
    session
        .analyses()
        .drop(&Bench::person(), input, AnalysisKind::Program, ResultLane(0))
        .await
        .expect("dropped");
    assert_eq!(results(&bench).await, Vec::new());
}

#[tokio::test]
async fn a_program_is_offered_and_started_only_once_it_is_allowed() {
    let (bench, input) = installed_within(Limits::default());
    let cx = Bench::person();
    let offered = async || {
        let offers = bench.served.session().analyses().offers(&cx, input.track).await.expect("read").into_inner();
        let ours = |id: &str| id.starts_with("analyse.program.") && id.ends_with(SCALE);
        offers.into_iter().find(|offer| ours(offer.id.as_str()))
    };
    assert!(offered().await.is_none(), "nobody allowed it");
    let refused = start(&bench, &cx, (input, program(SCALE, ""))).await.expect_err("nobody allowed it");
    assert!(refused.to_string().contains("no program allowed on this PC"), "{refused}");
    assert_eq!(results(&bench).await, Vec::new());

    allow(&bench, TRACKS, GRANTS);
    let offer = offered().await.expect("it is offered");
    assert!(offer.off.is_none(), "{offer:?}");
    assert_matches_the_menu(&bench, &cx, input.track).await;
}

#[tokio::test]
async fn settings_the_program_does_not_have_are_refused_before_it_starts() {
    let (bench, input) = allowed_with(GRANTS);
    let unknown = [r#"{"other":{}}"#, r#"{"tech.vhrd.test-tracks.scale":{"factor":"much"}}"#, "[]"];
    for settings in unknown {
        let refused = start(&bench, &Bench::person(), (input, program(SCALE, settings))).await;
        assert!(refused.is_err(), "{settings}");
    }
    assert_eq!(results(&bench).await, Vec::new(), "no lane of it");
}

#[tokio::test]
async fn a_program_over_a_span_gets_the_span_alone() {
    let (bench, input) = allowed_with(GRANTS);
    let span = TimeRange::new(ms(20), ms(60)).expect("a range");
    let session = bench.served.session();
    let job = session
        .analyses()
        .start_span(&Bench::person(), input, span, program(SCALE, ""))
        .await
        .expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let made = one(&bench).await;
    assert_eq!(made.span, Some(span));
    let values = values(&bench, made.output);
    assert!(values.contains(&(30.0 * 2.0)), "what lies in the span: {values:?}");
    let outside = |value: &f32| *value < 19.0 * 2.0 || *value > 61.0 * 2.0;
    assert!(!values.iter().any(outside), "nothing of the rest reached it: {values:?}");
}

#[tokio::test]
async fn a_saved_project_names_the_program_the_version_and_the_settings() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("scaled.wwt");
    let cx = Bench::person();
    let made = {
        let (bench, input) = allowed_with(GRANTS);
        let job = start(&bench, &cx, (input, program(SCALE, TRIPLE))).await.expect("begun");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
        let made = one(&bench).await;
        let session = bench.served.session();
        session.analyses().keep(&cx, made.output).await.expect("its data is saved too");
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        made
    };
    let bench = Bench::on_files();
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    let found = one(&bench).await;
    assert_eq!((&found.settings, &found.version), (&made.settings, &made.version), "without the program on this PC");
    assert_eq!(values(&bench, found.output), times(3.0));
}

#[tokio::test]
async fn a_program_that_crashes_ends_with_a_reason() {
    let (bench, input) = allowed_with(GRANTS);
    let why = fails(&bench, input, "crash").await;
    assert!(why.starts_with("the program gave no whole result: \""), "{why}");
}

#[tokio::test]
async fn a_program_that_sends_more_than_the_session_takes_is_ended() {
    let (bench, input) = installed_within(Limits { added_max: Count::new(1 << 20), ..Limits::default() });
    allow(&bench, TRACKS, GRANTS);
    let why = fails(&bench, input, "flood").await;
    assert!(why.contains("the program sent more than the session takes"), "{why}");
}

#[tokio::test]
async fn a_cancel_ends_a_program_that_hangs() {
    let (bench, input) = allowed_with(GRANTS);
    let job = start(&bench, &Bench::person(), (input, program("stuck", ""))).await.expect("begun");
    bench.served.session().jobs().cancel(&Bench::person(), job).await.expect("asked to stop");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);
}

#[tokio::test]
async fn an_agent_asks_before_a_program_with_the_network_gets_a_track() {
    let (bench, input) = allowed_with(Grants { network: true, ..GRANTS });
    let call = {
        let served = bench.served.clone();
        tokio::spawn(async move {
            let session = served.session();
            session.analyses().start(&Bench::agent(), input, Some(ResultLane(0)), program(SCALE, "")).await
        })
    };
    let approval = asked(&bench, &call).await;
    assert!(approval.effects.contains(Effects::OUTBOUND), "the question says it");
    assert_eq!(results(&bench).await, Vec::new(), "nothing runs before the answer");
    answer(&bench, &approval, AnswerOwned::Once).await;
    let job = call.await.expect("no panic").expect("the person said yes");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
}

/// The person agreed to one start. A new span would send the data again, and nobody was asked about that.
#[tokio::test]
async fn a_program_with_the_network_runs_again_only_by_a_start() {
    let (bench, input) = allowed_with(Grants { network: true, ..GRANTS });
    let cx = Bench::person();
    let job = start(&bench, &cx, (input, program(SCALE, ""))).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let made = one(&bench).await;
    let span = TimeRange::new(ms(20), ms(60)).expect("a range");
    let refused = bench.served.session().analyses().set_span(&cx, made.output.track, Some(span)).await;
    let refused = refused.expect_err("nobody judged that call as sending data out");
    assert!(refused.to_string().contains("start it yourself"), "{refused}");
}
