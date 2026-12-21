//! The analyses of the app's session (TL-17): a rate's filter on a burst's peak reads the field by the API snapshots
//! the app embeds, with nothing on disk.

use futures_lite::future::block_on;
use scopewright::session::Session;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::TrackRef;
use sw_api::sw_session_api::{
    Analyses as _, AnalysesByKind, BurstsSettings, FIELD_PATH_MAX, FieldFilterOwned, FilePathOwned, JobId, JobStateOwned, Jobs as _,
    PROJECT_PATH_MAX, RateSettingsOwned, ResultLane, Session as _, Tapes as _,
};
use sw_sound_testkit::Clip;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

use crate::settled::TestSession;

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

/// The bursts of three clicks at half of full scale, opened from a sound file in `dir` and found.
fn bursts(session: &Session, dir: &std::path::Path) -> TrackRef {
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
    let def = described.tracks.values().next().expect("a sound track");
    let input = TrackRef {
        run,
        track: sw_capture::eventfull_store::describe::track_def_id(def),
    };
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
