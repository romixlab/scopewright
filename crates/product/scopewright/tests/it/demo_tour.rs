//! The demo project with its tour as scripts (SCR-13), in the app: the XY view is there in its stretch alone, beside the
//! timeline.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::Session as _;
use sw_api::sw_view_api::View as _;
use sw_script_api::ScriptEntryStateOwned;
use sw_timeline_ui::DEMO_NAME;
use wire_weaver::CallContext;
use ww_si::Nanos;

use crate::agents::StillClock;
use crate::keep::until;
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{Settled, app_started, layered};

type App = Harness<'static, Settled>;

/// The title of the XY view's tab (sw_timeline_ui's xy::TITLE).
const XY_TITLE: &str = "XY view";
/// The script that opens it (sw_script's TOUR_XY).
const XY_SCRIPT: &str = "tour XY view";

fn has_xy(h: &App) -> bool {
    h.query_all_by_label(XY_TITLE).next().is_some()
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
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
    worker_beside();
    let mut h = app_started(session.clone(), layered(&[("start.script_tour", "true")]));
    block_on(session.served().session().demo(&CallContext::local())).expect("the demo opens");
    until(&mut h, "the demo in front", |h| focused(h, DEMO_NAME));
    h.run_steps(4);
    assert!(!has_xy(&h), "the demo opens with the timeline alone");

    play(&mut h, &session, 30);
    until(&mut h, "play is in the stretch", |_| state(&session) != ScriptEntryStateOwned::Idle);
    // the script has all the time it needs: a pause leaves no stretch
    block_on(session.served().view().pause(&CallContext::local())).expect("asked");
    until(&mut h, "the XY view", has_xy);
    play(&mut h, &session, 44);
    until(&mut h, "the XY view went", |h| !has_xy(h));
}
