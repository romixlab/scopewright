//! The start page's demo loop in the app (PLAT-56): while it plays, the project's tab and the start card say Demo;
//! New project and Close end it for the rest of the run and leave an empty untitled project.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use sw_session_ui::{ASK_DISCARD, NEW_PROJECT};
use sw_timeline_ui::{DEMO_NAME, DEMO_TITLE, EMPTY_TITLE};
use ve_theme::topbar::close_label;

use crate::keep::until;
use crate::settled::TestSession;
use crate::tabs::{focused, open};
use crate::ui::{Settled, app_started, defaults};

/// The label of the loop's first scene's track (sw_demo's GPIO_LABEL).
const SCENE_LANE: &str = "GPIO port";

/// The title of the XY view's tab (sw_timeline_ui's xy::TITLE).
const XY_TITLE: &str = "XY view";

/// The frames a test watches for the loop to come back once it ended.
const WATCH_FRAMES: usize = 20;

/// The app of a first start over `session`, the demo loop playing in its empty untitled project.
fn playing(session: &TestSession) -> Harness<'static, Settled> {
    let mut h = app_started(session.clone(), defaults());
    until(&mut h, "the loop's scene", |h| h.query_by_label(SCENE_LANE).is_some());
    h
}

/// Asserts that the window shows an empty untitled project without the loop, for [WATCH_FRAMES] frames.
fn untitled_without_loop(h: &mut Harness<'static, Settled>, session: &TestSession) {
    until(h, "the plain start card", |h| h.query_by_label(EMPTY_TITLE).is_some());
    for _ in 0..WATCH_FRAMES {
        h.step();
        assert!(h.query_by_label(SCENE_LANE).is_none(), "the loop stays ended");
        assert!(h.query_by_label(DEMO_TITLE).is_none(), "the start card is the plain one");
    }
    assert!(focused(h, "untitled"), "the tab says untitled");
    let names: Vec<String> = open(session).into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["untitled"], "one empty untitled project");
}

#[test]
fn the_demo_loop_names_the_project_and_the_start_card_demo() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = playing(&session);
    until(&mut h, "the tab named Demo", |h| focused(h, DEMO_NAME));
    h.get_by_label(DEMO_TITLE);
    assert!(h.query_by_label(EMPTY_TITLE).is_none(), "the start card says the demo plays");
    assert_eq!(open(&session)[0].1, "untitled", "the session keeps its own name: only the window says Demo");
}

#[test]
fn new_project_ends_the_demo_loop_for_the_run_in_an_empty_untitled_project() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = playing(&session);
    h.get_by_label(NEW_PROJECT).click();
    untitled_without_loop(&mut h, &session);
}

#[test]
fn closing_the_demo_ends_the_loop_and_leaves_an_empty_untitled_project() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = playing(&session);
    until(&mut h, "the tab named Demo", |h| focused(h, DEMO_NAME));
    h.get_by_label(&close_label(DEMO_NAME)).click();
    untitled_without_loop(&mut h, &session);
}

#[test]
fn close_session_ends_the_demo_loop_too() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = playing(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    untitled_without_loop(&mut h, &session);
}

/// Try the demo opens the demo project as it did (PLAT-60); closing it, its scenes discarded, leaves an empty untitled
/// project, the loop not back over it.
#[test]
fn closing_the_demo_project_leaves_an_empty_untitled_project_without_the_loop() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = playing(&session);
    h.get_by_label("Try the demo").click();
    until(&mut h, "the demo project", |_| open(&session).iter().map(|(_, name)| name.as_str()).eq(["Demo"]));
    // The XY view opens once the demo answered: by then the strip read the sessions again, so the tab is the demo
    // project's, not the one of the empty session the loop played in, which it replaced.
    until(&mut h, "the demo project's XY view", |h| h.query_all_by_label(XY_TITLE).next().is_some());
    until(&mut h, "its tab", |h| focused(h, DEMO_NAME));
    h.get_by_label(&close_label(DEMO_NAME)).click();
    // The ask's answers are off in its first frame, while the close's read is on its way.
    let discard_on = |h: &Harness<'static, Settled>| h.query_by_label(ASK_DISCARD).is_some_and(|n| !n.accesskit_node().is_disabled());
    until(&mut h, "the close ask", discard_on);
    h.get_by_label(ASK_DISCARD).click();
    until(&mut h, "the untitled project", |_| {
        open(&session).iter().map(|(_, name)| name.as_str()).eq(["untitled"])
    });
    // The XY view stays in front of the timeline: its tab shows the timeline again.
    let title = scopewright::pages::Page::Timeline.title();
    let rail = crate::ui::rail_button(&h, title).rect();
    h.query_all_by_label(title).find(|n| n.rect() != rail).expect("the timeline's tab").click();
    untitled_without_loop(&mut h, &session);
}
