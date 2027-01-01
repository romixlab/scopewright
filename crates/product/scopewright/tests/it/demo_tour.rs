//! The demo project with its tour as scripts (SCR-13), in the app: the XY view is there in its stretch alone, beside the
//! timeline, also while another project is open.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::Session as _;
use sw_api::sw_view_api::View as _;
use sw_commands::Limits;
use sw_script_api::ScriptEntryStateOwned;
use sw_timeline_ui::DEMO_NAME;
use wire_weaver::CallContext;
use ww_si::Nanos;

use crate::agents::StillClock;
use crate::keep::until;
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::tabs::{focused, hum, open};
use crate::ui::{Settled, app_started, layered};

type App = Harness<'static, Settled>;

/// The title of an XY view before it names its tracks (sw_timeline_ui's xy::TITLE).
const XY_TITLE: &str = "XY view";
/// The script that opens it (sw_script's TOUR_XY).
const XY_SCRIPT: &str = "tour XY view";

fn has_xy(h: &App) -> bool {
    // not by the label of its tab, which names the tracks once it draws them
    h.state().app().shell().widgets().any(|widget| widget.base_title() == XY_TITLE)
}

/// Whether the XY view is there.
///
/// # Panics
///
/// When its script failed, with what it said.
fn opened(h: &App, session: &TestSession) -> bool {
    let state = state(session);
    assert!(!matches!(state, ScriptEntryStateOwned::Failed { .. }), "{state:?}");
    has_xy(h)
}

/// How the XY view's script went last.
fn state(session: &TestSession) -> ScriptEntryStateOwned {
    let list = session.commands().script_entries();
    let is_it = |name: &str| name == XY_SCRIPT;
    let entry = list.entries.iter().find(|entry| entry.name.as_ref().is_some_and(|name| is_it(name.as_str())));
    entry.expect("on the timeline").state.clone()
}

fn plays(h: &App) -> bool {
    h.query_by_role_and_label(Role::Button, "Pause").is_some()
}

/// Plays from `at` seconds into the demo, which begins at 0 on this clock.
fn play(h: &mut App, session: &TestSession, at: i64) {
    let from = SessionTime::new(Nanos::new(at * 1_000_000_000));
    block_on(session.served().view().play(&CallContext::local(), Some(from), None, 1)).expect("asked");
    until(h, "it plays", plays);
}

#[test]
fn the_xy_view_of_the_tour_opens_and_goes_with_its_stretch() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let place = (root.path().to_owned(), Limits::default());
    let session = TestSession::on_files_at("roman", [1; 16], place, Arc::new(StillClock)).expect("an untitled project");
    // a project with something in it stays open beside the demo, and has a timeline of its own
    hum(&session, &root.path().join("hum.wav"), SessionTime::new(Nanos::new(0)));
    worker_beside();
    let mut h = app_started(session.clone(), layered(&[("start.script_tour", "true")]));
    block_on(session.served().session().demo(&CallContext::local(), None)).expect("the demo opens");
    until(&mut h, "the demo in front", |h| focused(h, DEMO_NAME));
    assert_eq!(open(&session).len(), 2, "the first project is open still");
    h.run_steps(4);
    assert!(!has_xy(&h), "the demo opens with the timeline alone");

    play(&mut h, &session, 30);
    until(&mut h, "play is in the stretch", |_| state(&session) != ScriptEntryStateOwned::Idle);
    // the script has all the time it needs: a pause leaves no stretch
    block_on(session.served().view().pause(&CallContext::local())).expect("asked");
    until(&mut h, "the XY view", |h| opened(h, &session));
    play(&mut h, &session, 44);
    until(&mut h, "the XY view went", |h| !has_xy(h));
}
