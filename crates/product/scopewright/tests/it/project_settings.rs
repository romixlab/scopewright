//! What the project sets, in the Settings window (DATA-11): on the page "This project", and beside the person's own value in
//! the rows of the other pages. A setting is set for the project, holds at once, and is undone.

use crate::keep::until;
use crate::ui::{Settled, app};
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use wire_weaver::CallContext;

/// The line of a row whose project's value holds.
const PROJECT_HOLDS: &str = "In use now: the value of this project";

/// Whether the project in front sets how lanes fold, and to what.
fn folds(h: &Harness<'_, Settled>) -> Option<bool> {
    let state = h.state();
    let app = state.app();
    let commands = app.session().commands();
    commands.own_timeline(commands.focused()).map(|timeline| timeline.fold_lanes)
}

fn click(h: &mut Harness<'static, Settled>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(30);
    h.get_by_label(label).click();
    h.run_steps(8);
}

#[test]
fn a_setting_of_the_project_is_set_and_reset_on_its_page() {
    let mut h = app();
    h.set_size(egui::vec2(1100.0, 1600.0));
    h.state_mut().app_mut().open_settings("project");
    h.run_steps(6);
    h.get_by_label_contains("Only you decide every other setting");
    assert_eq!(folds(&h), None);
    let own = h.state().app().settings().settings().timeline.fold_lanes;
    click(&mut h, "Set timeline.fold_lanes for this project");
    until(&mut h, "the project's own value", |h| folds(h).is_some());
    assert_eq!(folds(&h), Some(own), "it starts with what holds");
    assert!(h.query_by_label("Set timeline.fold_lanes for this project").is_none());
    click(&mut h, "Reset timeline.fold_lanes");
    until(&mut h, "the app's value again", |h| folds(h).is_none());
    h.get_by_label("Set timeline.fold_lanes for this project");
}

/// The app with its Settings window open at the page Timeline.
fn timeline_page() -> Harness<'static, Settled> {
    let mut h = app();
    h.set_size(egui::vec2(1100.0, 1600.0));
    h.state_mut().app_mut().open_settings("timeline");
    h.run_steps(6);
    h
}

/// How high a folded lane is in the project in front, in points, and in the person's own settings.
fn heights(h: &Harness<'_, Settled>) -> (u8, u8) {
    let state = h.state();
    let app = state.app();
    let commands = app.session().commands();
    let here = commands.settings_of(commands.focused()).timeline.folded_height.points();
    (here, app.settings().settings().timeline.folded_height.points())
}

/// Types `text` into the field of the project's value of the setting `key`.
fn enter(h: &mut Harness<'static, Settled>, key: &str, text: &str) {
    let name = format!("{key} in this project");
    let field = |h: &Harness<'static, Settled>| {
        let mut named = h.get_all_by_role(Role::TextInput);
        named
            .find(|field| field.accesskit_node().label().as_deref() == Some(name.as_str()))
            .expect("the project's field")
            .focus();
    };
    field(h);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    h.get_all_by_role(Role::TextInput)
        .find(|field| field.is_focused())
        .expect("it has the focus")
        .type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(8);
}

#[test]
fn a_row_shows_the_projects_value_beside_the_persons_and_sets_changes_and_takes_it_back() {
    let mut h = timeline_page();
    let own = h.state().app().settings().settings().timeline.fold_lanes;
    assert!(h.query_by_label_contains(PROJECT_HOLDS).is_none(), "the project sets nothing");
    click(&mut h, "Set timeline.fold_lanes for this project");
    until(&mut h, "the project's own value", |h| folds(h) == Some(own));
    h.run_steps(4);
    h.get_by_label_contains(PROJECT_HOLDS);
    assert!(h.query_by_label("Set timeline.fold_lanes for this project").is_none());

    click(&mut h, "timeline.fold_lanes in this project");
    until(&mut h, "the other value", |h| folds(h) == Some(!own));
    assert_eq!(h.state().app().settings().settings().timeline.fold_lanes, own, "the person's stays");

    let served = h.state().app().session().commands().clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("undone");
    until(&mut h, "one undo takes one change back", |h| folds(h) == Some(own));

    click(&mut h, "Take timeline.fold_lanes out of this project");
    until(&mut h, "the person's value again", |h| folds(h).is_none());
    h.run_steps(4);
    h.get_by_label("Set timeline.fold_lanes for this project");
    assert!(h.query_by_label_contains(PROJECT_HOLDS).is_none());
}

#[test]
fn a_number_of_the_project_is_typed_in_the_row_and_a_wrong_one_is_refused_there() {
    let mut h = timeline_page();
    assert_eq!(heights(&h), (22, 22));
    click(&mut h, "Set timeline.folded_height for this project");
    until(&mut h, "the project's own value", |h| h.query_by_label_contains(PROJECT_HOLDS).is_some());
    enter(&mut h, "timeline.folded_height", "28");
    until(&mut h, "the project's new value", |h| heights(h) == (28, 22));
    enter(&mut h, "timeline.folded_height", "90");
    h.get_by_label_contains("timeline.folded_height was not set for the project");
    assert_eq!(heights(&h), (28, 22), "90 is refused");
}

#[test]
fn a_row_that_no_project_may_set_has_nothing_of_the_project() {
    let h = timeline_page();
    h.get_by_label("timeline.spotlight");
    assert!(h.query_by_label("Set timeline.spotlight for this project").is_none());
    for key in ["spectrogram_levels", "fold_lanes", "folded_height"] {
        h.get_by_label(&format!("Set timeline.{key} for this project"));
    }
}
