//! The demo's XY view is a tile beside the timeline (PLAT-59, PLAT-60), which stays in front, and the person's own tiles
//! are as they were once the demo is over.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use serde_json::Value;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, Face, SessionId};
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_timeline_ui::DEMO_NAME;
use ve_app::Side;
use wire_weaver::{CallContext, ConnectionId};

use crate::desks::{quit_kept, shown};
use crate::keep::until;
use crate::project_layout::{on_files, quit};
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{Settled, app_resumed, app_saved, app_saved_with, app_started, defaults};

/// The title of the XY view's tab (sw_timeline_ui's xy::TITLE).
const XY_TITLE: &str = "XY view";

/// A lane of the loop's PWM scene (sw_demo's PWM_LABELS), the only one with an XY pair.
const PWM_LANE: &str = "PWM X";

/// What the head of each lane of a timeline holds.
const LANE: &str = "info on ";

/// Most frames a scene of the loop takes to come: two loops' worth at the loop's longest step.
const LOOP_FRAMES_MAX: usize = 1_300;

/// The session whose desk is in front.
fn front(h: &Harness<'static, Settled>) -> SessionId {
    let app = h.state().app();
    let number = app.shell().owner().trim_start_matches(|c: char| !c.is_ascii_digit());
    SessionId(number.parse().expect("a session's number"))
}

/// Puts the devices left of the timeline, as a person's own tiles, and gives the desk's shape.
fn own_tiles(h: &mut Harness<'static, Settled>) -> Value {
    let devices = Box::new(sw_devices_ui::DevicesWidget::default());
    h.state_mut().app_mut().shell_mut().open_widget_beside(devices, Side::Left, 0.3);
    h.run_steps(2);
    shown(h, front(h))
}

/// Steps until the loop's PWM scene shows, or no longer does.
fn until_pwm(h: &mut Harness<'static, Settled>, shows: bool) {
    for _ in 0..LOOP_FRAMES_MAX {
        if h.query_by_label(PWM_LANE).is_some() == shows {
            // the window reads the scene the frame after the loop began it
            h.run_steps(2);
            return;
        }
        h.step();
    }
    panic!("the PWM scene within {LOOP_FRAMES_MAX} frames: {shows}");
}

/// Whether an XY view is open.
fn has_xy(h: &Harness<'static, Settled>) -> bool {
    h.query_all_by_label(XY_TITLE).next().is_some()
}

/// Opens the demo project, as Try the demo does, and waits for its XY view.
fn demo_opened(h: &mut Harness<'static, Settled>, session: &TestSession) {
    block_on(session.served().session().demo(&CallContext::local(), None)).expect("the demo opens");
    until(h, "the demo in front", |h| focused(h, DEMO_NAME));
    until(h, "its XY view", has_xy);
    h.run_steps(2);
}

#[test]
fn the_loop_opens_its_xy_view_beside_the_tiles_for_its_scene_alone() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_started(session, defaults());
    let own = own_tiles(&mut h);
    assert!(!has_xy(&h), "the first scene has no pair");
    until_pwm(&mut h, true);
    let during = shown(&h, front(&h));
    assert_eq!(during["dir"], "Horizontal", "{during}");
    assert_eq!(during["parts"][0][1], own, "the person's tiles as they were, on the left: {during}");
    assert_eq!(during["parts"][1][1], "DemoXyWidget", "{during}");
    assert!(h.query_by_label(PWM_LANE).is_some(), "the timeline stays in view");
    until_pwm(&mut h, false);
    assert_eq!(shown(&h, front(&h)), own, "the view went with its scene");
}

#[test]
fn a_quit_within_the_loop_s_scene_keeps_the_person_s_tiles_alone() {
    let mut h = app_saved_with(None, defaults());
    let own = own_tiles(&mut h);
    until_pwm(&mut h, true);
    assert!(has_xy(&h), "the loop's view is open");
    let storage = quit_kept(&mut h);
    drop(h);

    let mut h = app_saved(Some(storage));
    h.run_steps(2);
    assert_eq!(shown(&h, front(&h)), own, "without the loop's view");
}

#[test]
fn the_demo_project_has_tiles_of_its_own_and_gives_the_person_s_back() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_resumed(session.clone(), None);
    let own = own_tiles(&mut h);
    demo_opened(&mut h, &session);
    let demo = shown(&h, front(&h));
    assert_eq!(demo["dir"], "Horizontal", "{demo}");
    assert_eq!(
        (&demo["parts"][0][1], &demo["parts"][1][1]),
        (&"TimelinePanel".into(), &"XyWidget".into()),
        "the timeline and its XY view, none of the person's: {demo}"
    );
    until(&mut h, "the XY view drawn", |h| h.query_by_label("Phosphor").is_some());
    let toggled = |label| h.get_by_label(label).accesskit_node().toggled();
    assert_eq!(toggled("Phosphor"), Some(egui::accesskit::Toggled::True), "it opens with the phosphor on");
    assert_eq!(toggled("Selection"), Some(egui::accesskit::Toggled::False), "without a selection's outline");
    assert!(h.query_by_label("For ever").is_some(), "and keeps its light");
    until(&mut h, "the timeline's lanes in view", |h| h.query_all_by_label_contains(LANE).next().is_some());

    block_on(session.served().session().project().discard_and_close(&CallContext::local())).expect("closed");
    until(&mut h, "the untitled project", |h| focused(h, "untitled"));
    h.run_steps(2);
    assert_eq!(shown(&h, front(&h)), own, "the person's tiles are back");
}

#[test]
fn a_quit_in_the_demo_project_goes_on_with_the_person_s_tiles() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(root.path());
    let mut h = app_resumed(session.clone(), None);
    let own = own_tiles(&mut h);
    demo_opened(&mut h, &session);
    let storage = quit_kept(&mut h);
    quit(h, session);

    let session = on_files(root.path());
    let mut h = app_resumed(session.clone(), Some(storage));
    h.run_steps(2);
    assert_eq!(shown(&h, front(&h)), own, "not the demo's");
}

/// The demo's XY view may reach its desk before the demo is in front, as when an agent opens the demo behind the project.
#[test]
fn a_demo_whose_desk_was_there_before_it_showed_gives_the_person_s_tiles_back() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_resumed(session.clone(), None);
    let own = own_tiles(&mut h);
    let before = front(&h);
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(1), &joining, commands.now()).expect("the agent joins");
    let agent = CallContext::local().with_connection(ConnectionId(1));
    block_on(session.served().session().demo(&agent, None)).expect("the demo opens");
    until(&mut h, "the demo's desk behind the person's", |h| h.state().app().shell().owners().count() == 2);
    assert_eq!(front(&h), before, "the person stays on their project");

    let close = || block_on(session.served().session().project().discard_and_close(&CallContext::local())).expect("closed");
    close();
    until(&mut h, "the demo in front", |h| focused(h, DEMO_NAME));
    h.run_steps(2);
    close();
    until(&mut h, "the untitled project", |h| focused(h, "untitled"));
    h.run_steps(2);
    assert_eq!(shown(&h, front(&h)), own, "the person's tiles are back");
}
