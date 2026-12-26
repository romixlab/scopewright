//! The page "This project" of the Settings window (DATA-11): a setting is set for the project, holds at once, and is undone.

use crate::keep::until;
use crate::ui::{Settled, app};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;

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
