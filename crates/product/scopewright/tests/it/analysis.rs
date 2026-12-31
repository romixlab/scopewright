//! The analyses of the app's session (TL-17): a rate's filter on a burst's peak reads the field by the API snapshots
//! the app embeds, with nothing on disk. A view of an analysis reads its own project's data, whichever project is in
//! front (PLAT-8).

use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use scopewright::session::Session;
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{
    Analyses as _, AnalysesByKind, BurstsSettings, FIELD_PATH_MAX, FieldFilterOwned, RateSettingsOwned, ResultLane, SpectrogramSettings,
};
use sw_api::sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::{FilePathOwned, JobId, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_sound_testkit::Clip;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

use crate::keep::until;
use crate::settled::TestSession;
use crate::tabs::current;
use crate::ui::app_on;

/// Checks of a job's state at most while it runs on its thread.
const POLLS_MAX: u32 = 1_000_000;

/// Waits until `job` of `session` ends; how it ended.
pub(crate) fn ended(session: &Session, job: JobId) -> JobStateOwned {
    for _ in 0..POLLS_MAX {
        let info = block_on(session.served().session().jobs().one(&CallContext::local(), job)).expect("the job is listed");
        if info.state != JobStateOwned::Running {
            return info.state;
        }
        std::thread::yield_now();
    }
    panic!("job {job:?} still runs");
}

/// The track of three clicks at half of full scale, opened from a sound file in `dir`.
fn clicks(session: &Session, dir: &std::path::Path) -> TrackRef {
    let api = session.served().session();
    let cx = CallContext::local();
    let file = dir.join("crackle.wav");
    let samples = sw_sound_testkit::clicks(16, 57_600, &[28_800, 38_400, 48_000], 96);
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = block_on(api.tapes().open_sound(&cx, path, None, false)).expect("opened");
    assert_eq!(ended(session, opened.job), JobStateOwned::Done, "the clip is read");
    let run = opened.run;
    let described = session.commands().captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| sw_sound::is_sound(def)).expect("a sound track");
    TrackRef {
        run,
        track: sw_capture::eventfull_store::describe::track_def_id(def),
    }
}

/// The spectrogram of [clicks], computed.
pub(crate) fn spectrogram(session: &Session, dir: &std::path::Path) {
    let input = clicks(session, dir);
    let start = SpectrogramSettings::DEFAULT.into();
    let job = block_on(
        session
            .served()
            .session()
            .analyses()
            .start(&CallContext::local(), input, Some(ResultLane(0)), start),
    );
    assert_eq!(ended(session, job.expect("begun")), JobStateOwned::Done);
}

/// The bursts of [clicks], found.
pub(crate) fn bursts(session: &Session, dir: &std::path::Path) -> TrackRef {
    let input = clicks(session, dir);
    let api = session.served().session();
    let cx = CallContext::local();
    let job = block_on(api.analyses().start(&cx, input, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())).expect("begun");
    assert_eq!(ended(session, job), JobStateOwned::Done);
    AnalysesByKind::of(block_on(api.analyses().list(&cx)).expect("the bursts").into_inner())
        .bursts
        .first()
        .expect("one result")
        .output
}

#[test]
fn a_rate_filters_on_a_bursts_peak_by_the_embedded_snapshots() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let input = bursts(&session, dir.path());
    let field = MaxLen::<String, FIELD_PATH_MAX>::new("peak".to_owned()).expect("short");
    let filter = FieldFilterOwned { field, above: Some(0.25), below: None };
    let settings = RateSettingsOwned {
        filter: Some(filter),
        ..RateSettingsOwned::every(Nanos::new(350_000_000), Nanos::new(350_000_000))
    };
    let api = session.served().session();
    let job = block_on(api.analyses().start(&CallContext::local(), input, Some(ResultLane(0)), settings.into())).expect("the peak reads");
    assert_eq!(ended(&session, job), JobStateOwned::Done);
    let rates = AnalysesByKind::of(block_on(api.analyses().list(&CallContext::local())).expect("the rates").into_inner()).rates;
    assert_eq!(rates.first().expect("one result").windows.get(), 2, "{rates:?}");
}

/// A table of the bursts of one project keeps its rows while a new project is in front: it reads its own project's
/// store, never the one in front, where its run is not.
#[test]
fn a_table_keeps_its_project_s_rows_when_another_project_comes_to_the_front() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let output = bursts(&session, dir.path());
    let mut h = app_on(session.clone());
    let kind = MaxLen::new(sw_timeline_ui::EVENT_TABLE.to_owned()).expect("short");
    let source = Some(WidgetSourceOwned::Track(output));
    block_on(session.served().layouts().open_widget(&CallContext::local(), kind, source, None, None, None)).expect("a known kind");
    until(&mut h, "the table reads its track", |h| h.query_by_label_contains("Table of").is_some());
    let first = current(&session);

    h.get_by_label(sw_session_ui::NEW_PROJECT).click();
    until(&mut h, "a new project in front", |_| current(&session) != first);
    h.run_steps(4);
    assert!(h.query_by_label_contains("Table of").is_none(), "the new project has tiles of its own");
    block_on(session.served().session().attach(&CallContext::local(), first)).expect("open");
    until(&mut h, "the table with its track", |h| h.query_by_label_contains("Table of").is_some());
    assert!(
        h.query_by_label_contains("could not be read").is_none(),
        "no error for the project that was in front"
    );
}
