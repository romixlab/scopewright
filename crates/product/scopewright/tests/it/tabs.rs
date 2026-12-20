//! The project tabs (PLAT-8): a tab per open session at the top of the window, the panels following the focused
//! one; a project opened again focuses its tab, and closing an unsaved tab asks first.

use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SessionId, SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::{FilePathOwned, JobStateOwned, PROJECT_PATH_MAX, Project as _, ProjectPathOwned, Session as _, Tapes as _};
use sw_fake_device::FakePortwright;
use sw_session_ui::{ASK_CANCEL, ASK_DISCARD, ASK_TITLE, NEW_PROJECT};
use sw_sound_testkit::Clip;
use ve_theme::topbar::close_label;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::Nanos;

use scopewright::session::Session;

use crate::agents::StillClock;
use crate::analysis::ended;
use crate::keep::{asks, until, with_data};
use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ui::app_on;

/// The project file `file` as the session area takes it.
pub(crate) fn at(file: &Path) -> ProjectPathOwned {
    let text = file.to_str().expect("a scratch path is text").to_owned();
    ProjectPathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(text).expect("a scratch path is short"))
}

/// The open sessions, oldest first, with their names.
pub(crate) fn open(session: &Session) -> Vec<(SessionId, String)> {
    let list = block_on(session.served().session().list(&CallContext::local())).expect("readable");
    list.iter().map(|info| (info.id, info.name.as_str().to_owned())).collect()
}

/// The window's session.
pub(crate) fn current(session: &Session) -> SessionId {
    block_on(session.served().session().current(&CallContext::local())).expect("readable").id
}

/// Whether the tab named `name` is the focused one. The timeline's head names the session too, as a label: the tab is
/// the node with a selected state.
pub(crate) fn focused(h: &Harness<'static, Settled>, name: &str) -> bool {
    h.query_all_by_label(name)
        .find(|n| n.accesskit_node().toggled().is_some())
        .is_some_and(|tab| tab.accesskit_node().toggled() == Some(Toggled::True))
}

/// Clicks the close button of the oldest tab named `name`: two untitled sessions share a name.
fn close_first(h: &mut Harness<'static, Settled>, name: &str) {
    let label = close_label(name);
    h.query_all_by_label(&label).next().unwrap_or_else(|| panic!("no tab named {name}")).click();
}

/// The person records the UART receiver of `pw0` into the window's session and stops: a device track.
fn records_rx(session: &Session) {
    let cx = CallContext::local();
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("uart[0].rx".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    block_on(session.served().capture().record(&cx, spec)).expect("the receiver records");
    block_on(session.served().capture().stop(&cx)).expect("a recording runs");
}

/// Whether the timeline shows no lanes.
/// The accessible label of the info button on the bench's sound lane.
pub(crate) const SOUND_LANE: &str = "info on Sound";

/// Opens a short hum from a WAV file in `dir` at session time 0: an opened file's run keeps its lane across a save
/// and a reopen.
fn hum(session: &Session, dir: &Path) {
    let file = dir.join("hum.wav");
    let samples = sw_sound_testkit::clicks(16, 4_800, &[1_200, 2_400], 96);
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = block_on(session.served().session().tapes().open_sound(
        &CallContext::local(),
        path,
        Some(SessionTime::new(Nanos::new(0))),
        false,
    ))
    .expect("opened");
    assert_eq!(ended(session, opened.job), JobStateOwned::Done, "the hum is read");
}

fn timeline_empty(h: &Harness<'static, Settled>) -> bool {
    h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_some()
}

/// Two projects on disk under `root`: `bench.wwt` with a sound file, `empty.wwt` with nothing. The window
/// is on `empty.wwt`; `bench.wwt` is closed. A tab is named after its file's stem.
pub(crate) fn two_projects(root: &Path) -> TestSession {
    let session = TestSession::on_files_at("roman", [1; 16], (root.to_owned(), sw_commands::Limits::default()), Arc::new(StillClock))
        .expect("an untitled project");
    let cx = CallContext::local();
    let area = session.served().session();
    hum(&session, root);
    block_on(area.project().save_as(&cx, at(&root.join("bench.wwt")))).expect("saved");
    block_on(area.project().close(&cx)).expect("saved, nothing to ask");
    block_on(area.project().save_as(&cx, at(&root.join("empty.wwt")))).expect("an empty project saves");
    session
}

#[test]
fn two_projects_open_into_two_tabs_each_with_its_own_lanes() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = two_projects(root.path());
    let mut h = app_on(session.clone());
    until(&mut h, "the empty project's tab", |h| focused(h, "empty"));
    assert!(timeline_empty(&h), "the empty project has no lanes");

    let bench = block_on(session.served().session().open(&CallContext::local(), at(&root.path().join("bench.wwt")))).expect("opened");
    until(&mut h, "the opened project's tab, focused", |h| focused(h, "bench"));
    until(&mut h, "the timeline follows to the bench's lanes", |h| !timeline_empty(h));
    until(&mut h, "the bench's sound lane", |h| h.query_by_label(SOUND_LANE).is_some());
    assert!(h.query_by_label("empty").is_some(), "the empty project keeps its tab");
    assert_eq!(open(&session).len(), 2, "two sessions, one per project");
    h.snapshot_options("tabs_two_projects", &sw_ui_testkit::snapshot_options());

    h.get_by_label("empty").click();
    until(&mut h, "the empty project's tab, focused", |h| focused(h, "empty"));
    until(&mut h, "the timeline follows back, no lanes", timeline_empty);
    assert!(h.query_by_label(SOUND_LANE).is_none(), "the bench's lane stays in its tab");
    assert_ne!(current(&session), bench, "the window is on the empty project");
}

#[test]
fn opening_an_open_project_again_focuses_its_tab() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = two_projects(root.path());
    let area = session.served().session();
    let cx = CallContext::local();
    let bench = block_on(area.open(&cx, at(&root.path().join("bench.wwt")))).expect("opened");
    let mut h = app_on(session.clone());
    h.get_by_label("empty").click();
    until(&mut h, "the empty project's tab, focused", |h| focused(h, "empty"));

    let again = block_on(area.open(&cx, at(&root.path().join("bench.wwt")))).expect("opened");
    assert_eq!(again, bench, "the session that has it open");
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    assert_eq!(open(&session).len(), 2, "no second tab of the same project");
}

#[test]
fn closing_an_unsaved_tab_asks_save_discard_or_cancel() {
    let session = TestSession::new("roman", [1; 16]);
    with_data(&session);
    let mut h = app_on(session.clone());
    let unsaved = open(&session)[0].clone();
    h.get_by_label(NEW_PROJECT).click();
    until(&mut h, "a second tab", |_| open(&session).len() == 2);
    assert_ne!(current(&session), unsaved.0, "the new tab is focused");

    close_first(&mut h, &unsaved.1);
    asks(&mut h);
    assert_eq!(current(&session), unsaved.0, "the ask is on the tab it closes");
    h.get_by_label(ASK_CANCEL).click();
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert_eq!(open(&session).len(), 2, "Cancel keeps both tabs");

    close_first(&mut h, &unsaved.1);
    asks(&mut h);
    h.get_by_label(ASK_DISCARD).click();
    until(&mut h, "the unsaved tab closes on Discard", |_| open(&session).len() == 1);
    assert_ne!(open(&session)[0].0, unsaved.0, "the new one stays");
}

/// Opens "rig", then "bench" (similar to it, under `root`), until the comparison's tab is focused and its timeline
/// draws both projects' lanes (PLAT-32). Every invariant of the compare holds on return, so a caller that runs this
/// many times over checks only what it came for (PLAT-36).
fn rig_vs_bench(root: &Path) -> (TestSession, Harness<'static, Settled>) {
    let session = TestSession::on_files_at("roman", [1; 16], (root.to_owned(), sw_commands::Limits::default()), Arc::new(StillClock))
        .expect("an untitled project");
    let (area, cx) = (session.served().session(), CallContext::local());
    session.commands().mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    records_rx(&session);
    block_on(area.project().save_as(&cx, at(&root.join("bench.wwt")))).expect("saved");
    block_on(area.project().close(&cx)).expect("saved, nothing to ask");
    // A session of its own records on a clock of its own: the untitled one left after the close keeps bench's.
    let name = MaxLen::new("rig".to_owned()).expect("short");
    block_on(area.new(&cx, name)).expect("room for one more");
    records_rx(&session);
    assert_eq!(open(&session).len(), 1, "the empty untitled session left with the rig's");
    let tool = sw_settings::tool("0.0.0");
    let sets = vec![("projects.similar_opens".to_owned(), "compare".to_owned())];
    let sources = scopewright::Sources::new(&tool, vc_settings::Files::default(), |_| None, sets);
    let layered = scopewright::Layered::load(tool, sources);
    let mut h = crate::ui::app_started(session.clone(), layered);
    until(&mut h, "the rig's tab", |h| focused(h, "rig"));

    block_on(area.open(&cx, at(&root.join("bench.wwt")))).expect("opened");
    let notice = "bench is like rig: comparing them on one timeline";
    until(&mut h, "the notice", |h| h.query_by_label_contains(notice).is_some());
    until(&mut h, "a tab of the comparison", |_| open(&session).len() == 3);
    let comparison = block_on(area.current(&cx)).expect("readable");
    assert!(comparison.compares, "the window is on the comparison");
    assert_eq!(comparison.name.as_str(), "rig-vs-bench", "the tab's tag says it compares");
    until(&mut h, "the comparison's tab, focused", |h| focused(h, comparison.name.as_str()));
    let names: Vec<String> = open(&session).into_iter().map(|(_, name)| name).collect();
    assert!(
        names.contains(&"rig".to_owned()) && names.contains(&"bench".to_owned()),
        "each project keeps its session"
    );
    let compared = block_on(area.compared(&cx)).expect("a comparison");
    assert_eq!(compared.projects.len(), 2, "both projects on one timeline");
    until(&mut h, "the timeline shows the compared projects' lanes", |h| !timeline_empty(h));
    h.run_steps(2);
    (session, h)
}

#[test]
fn a_similar_project_opens_compared_with_the_open_one_in_a_tab_of_the_comparison() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h) = rig_vs_bench(root.path());
    // The tag is drawn on the tab, not named to accessibility: the snapshot shows it and the lanes apart.
    h.snapshot_options("tabs_comparison", &sw_ui_testkit::snapshot_options());
}

/// PLAT-36: the timeline once drew the compared projects' lanes in either order, at random from run to run, because
/// the tie-break fell through to the projects' random ids. Comparing the same pair many times over must draw them
/// in the same order every time.
#[test]
fn comparing_the_same_two_projects_draws_their_lanes_in_the_same_order_every_time() {
    const RUNS: usize = 10;
    let mut renders = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let root = tempfile::tempdir().expect("a scratch folder");
        let (_session, mut h) = rig_vs_bench(root.path());
        renders.push(h.render().expect("a render"));
    }
    for (run, image) in renders.iter().enumerate().skip(1) {
        assert_eq!(*image, renders[0], "run {run} drew the compared lanes in a different order than run 0");
    }
}

#[test]
fn a_project_another_window_writes_opens_read_only_and_its_tab_says_so() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let writer = two_projects(root.path());
    let cx = CallContext::local();
    block_on(writer.served().session().open(&cx, at(&root.path().join("bench.wwt")))).expect("the writer holds it");
    let reader = TestSession::on_files_at("roman", [8; 16], (root.path().to_owned(), sw_commands::Limits::default()), Arc::new(StillClock))
        .expect("an untitled project");
    let mut h = app_on(reader.clone());
    until(&mut h, "the untitled tab", |h| focused(h, "untitled"));

    block_on(reader.served().session().open(&cx, at(&root.path().join("bench.wwt")))).expect("opened to read");
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    let current = block_on(reader.served().session().current(&cx)).expect("readable");
    assert!(current.read_only, "the writer holds it");
    h.run_steps(2);
    // The tag is drawn on the tab, not named to accessibility: the snapshot shows it.
    h.snapshot_options("tabs_read_only", &sw_ui_testkit::snapshot_options());
}
