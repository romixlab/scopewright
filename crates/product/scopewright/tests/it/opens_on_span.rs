//! Where the timeline stands: a project opens on the span of its recordings (PLAT-8), so does a comparison (PLAT-32),
//! and Fit all brings it back there (TL-139), wherever in the session's time they lie.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionTime, TapeRun};
use sw_api::sw_capture_api::{Capture as _, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, TrackKind};
use sw_api::sw_session_api::{AlignmentOwned, Project as _, Session as _, Tapes as _};
use sw_commands::Limits;
use sw_session_host::Clock;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use wire_weaver::prelude::MaxLen;
use ww_si::Nanos;

use crate::keep::until;
use crate::settled::TestSession;
use crate::tabs::{at, focused, hum, timeline_empty};
use crate::ui::Settled;
use crate::ui::app_on;

/// Where the bench project's first sound starts, far past the 10 s an empty timeline shows.
const FIRST: SessionTime = SessionTime::new(Nanos::new(100_000_000_000));
/// Where its last sound starts.
const LAST: SessionTime = SessionTime::new(Nanos::new(103_000_000_000));
/// How long a sound of [hum] is, in nanoseconds.
const HUM_NS: i64 = 100_000_000;

/// A session clock that stands an hour into the session, long after its recordings.
pub(crate) struct HourClock;

impl Clock for HourClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(3_600_000_000_000))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// A session on files under `root`, with nothing recorded.
fn untitled(root: &Path) -> TestSession {
    TestSession::on_files_at("roman", [1; 16], (root.to_owned(), Limits::default()), Arc::new(HourClock)).expect("an untitled project")
}

/// A session on files under `root`, with sounds of two files at [FIRST] and [LAST].
fn recorded(root: &Path) -> TestSession {
    let session = untitled(root);
    hum(&session, &root.join("first.wav"), FIRST);
    hum(&session, &root.join("last.wav"), LAST);
    session
}

/// Whether the timeline shows all of `start` to `end`, in nanoseconds, with at most a fifth of its length beside it.
fn fits(h: &Harness<'static, Settled>, (start, end): (i64, i64)) -> bool {
    let room = (end - start) / 5;
    sw_timeline_ui::shown_span(&h.ctx)
        .is_some_and(|(from, to)| from.raw() <= start && end <= to.raw() && (to.raw() - from.raw()) - (end - start) <= room)
}

/// Checks that the timeline [fits] `span`, saying what it shows.
fn check_fits(h: &Harness<'static, Settled>, span: (i64, i64)) {
    assert!(fits(h, span), "the view shows {:?}, not {span:?}", sw_timeline_ui::shown_span(&h.ctx));
}

/// A project opened from File, Recent stands on its recordings from the first frame its lanes draw, and stays there.
#[test]
fn a_project_opened_from_recent_stands_on_its_recordings() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = recorded(root.path());
    let (area, cx) = (session.served().session(), CallContext::local());
    block_on(area.project().save_as(&cx, at(&root.path().join("projects").join("bench.wwt")))).expect("saved");
    block_on(area.project().close(&cx)).expect("saved, nothing to ask");
    let mut h = app_on(session);
    h.run_steps(4);
    assert!(timeline_empty(&h), "the window starts on an empty project");
    h.get_by_label("File").click();
    h.run_steps(2);
    h.get_by_label("Recent").click();
    until(&mut h, "the project is listed", |h| h.query_by_label("bench").is_some());
    h.run_steps(2);
    h.get_by_label_contains("bench").click();
    until(&mut h, "the project's tab, focused", |h| focused(h, "bench"));
    until(&mut h, "its lanes", |h| !timeline_empty(h));
    let span = (FIRST.raw(), LAST.raw() + HUM_NS);
    until(&mut h, "the view on the recordings", |h| fits(h, span));
    h.run_steps(60);
    check_fits(&h, span);
}

/// A comparison stands on the recordings of the projects it compares.
#[test]
fn a_comparison_stands_on_its_projects_recordings() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = untitled(root.path());
    let (area, cx) = (session.served().session(), CallContext::local());
    for (name, start) in [("bench", FIRST), ("rig", LAST)] {
        // A session of its own: the untitled one a close leaves counts the closed project's runs and clock.
        let own = MaxLen::new(name.to_owned()).expect("short");
        block_on(area.new(&cx, own)).expect("room for one more");
        hum(&session, &root.path().join(name).with_extension("wav"), start);
        block_on(area.project().save_as(&cx, at(&root.path().join(name).with_extension("wwt")))).expect("saved");
        block_on(area.project().close(&cx)).expect("saved, nothing to ask");
    }
    let opened = ["bench.wwt", "rig.wwt"].map(|file| block_on(area.open(&cx, at(&root.path().join(file)))).expect("opened"));
    let mut h = app_on(session.clone());
    let sessions = MaxLen::new(opened.to_vec()).expect("two");
    block_on(area.compare(&cx, sessions, AlignmentOwned::Wall)).expect("compared");
    until(&mut h, "the comparison's tab, focused", |h| focused(h, "bench-vs-rig"));
    until(&mut h, "both projects' lanes", |h| !timeline_empty(h));
    h.run_steps(60);
    check_fits(&h, (FIRST.raw(), LAST.raw() + HUM_NS));
}

/// Fit all, first in the width menu, fits the recordings: not the session's hour around them.
#[test]
fn fit_all_fits_the_recordings_and_not_the_sessions_time() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let mut h = app_on(recorded(root.path()));
    until(&mut h, "the lanes", |h| !timeline_empty(h));
    h.run_steps(4);
    h.get_by_label_contains("view width").click();
    h.run_steps(3);
    h.get_by_label("1 µs").click();
    h.run_steps(60);
    let span = (FIRST.raw(), LAST.raw() + HUM_NS);
    assert!(!fits(&h, span), "zoomed in");
    h.get_by_label_contains("view width").click();
    h.run_steps(3);
    h.get_by_label("Fit all").click();
    h.run_steps(60);
    check_fits(&h, span);
}

/// Fit all fits a track a script still fills up to its last item, not to the session's now, an hour on; the bottom bar
/// names who fills it until the run ends (SCR-1).
#[test]
fn fit_all_fits_a_track_still_filled_to_its_last_item() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = untitled(root.path());
    let (served, cx) = (session.served(), CallContext::local());
    let named = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let track = NewTrackOwned {
        name: named("marks"),
        kind: TrackKind::Points,
        unit: named(""),
        sampled: None,
    };
    let tracks = NewTracksOwned { tape: None, tracks: MaxLen::new(vec![track]).expect("one") };
    let track = block_on(served.capture().create_tracks(&cx, tracks)).expect("made")[0];
    let item = |at| MadeItemOwned {
        at,
        end: None,
        value: MadeValueOwned::Text(MaxLen::new("mark".to_owned()).expect("short")),
    };
    let items = MaxLen::new(vec![item(FIRST), item(LAST)]).expect("two");
    block_on(served.capture().append(&cx, track, items)).expect("they fit");
    let mut h = app_on(session.clone());
    until(&mut h, "the lanes", |h| !timeline_empty(h));
    until(&mut h, "who writes, on the bar", |h| h.query_by_label("roman writes tracks").is_some());
    h.get_by_label_contains("view width").click();
    h.run_steps(3);
    h.get_by_label("Fit all").click();
    h.run_steps(60);
    check_fits(&h, (FIRST.raw(), LAST.raw()));
    let tapes = block_on(served.session().tapes().list(&cx)).expect("the tapes");
    let tape = tapes
        .iter()
        .find(|tape| tape.runs.iter().any(|run| run.run == track.run))
        .expect("its run is on one")
        .tape;
    block_on(served.capture().finish(&cx, TapeRun { tape, run: track.run })).expect("it ends");
    until(&mut h, "nobody writes", |h| h.query_by_label("roman writes tracks").is_none());
}
