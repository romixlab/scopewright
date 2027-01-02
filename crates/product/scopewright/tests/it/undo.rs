//! Undo and Redo of the project in front (DATA-12): the keys, and the entries of the Edit menu that name the change.

use crate::ui::{Settled, app};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::Data as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

type Window = Harness<'static, Settled>;

/// Whether the project in front sets how lanes fold.
fn is_set(h: &Window) -> bool {
    let state = h.state();
    let app = state.app();
    let commands = app.session().commands();
    commands.own_timeline(commands.focused()).is_some()
}

fn set(h: &mut Window) {
    let served = h.state().app().session().commands().clone().served();
    let key = MaxLen::new("timeline.fold_lanes".to_owned()).expect("short");
    let value = MaxLen::new("true".to_owned()).expect("short");
    block_on(served.data().set_setting(&CallContext::local(), key, Some(value))).expect("set");
    h.run_steps(4);
}

fn press(h: &mut Window, modifiers: Modifiers) {
    h.key_press_modifiers(modifiers, Key::Z);
    h.run_steps(8);
}

#[test]
fn the_keys_take_back_and_do_again() {
    let mut h = app();
    h.run_steps(4);
    set(&mut h);
    assert!(is_set(&h));
    press(&mut h, Modifiers::COMMAND);
    assert!(!is_set(&h), "taken back");
    press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(is_set(&h), "done again");
}

#[test]
fn the_edit_menu_names_the_change() {
    let mut h = app();
    h.run_steps(4);
    set(&mut h);
    h.get_by_label("Edit").click();
    h.run_steps(2);
    h.get_by_label_contains("Undo: set timeline.fold_lanes").click();
    h.run_steps(8);
    assert!(!is_set(&h), "taken back");
    h.get_by_label("Edit").click();
    h.run_steps(2);
    h.get_by_label_contains("Redo: set timeline.fold_lanes").click();
    h.run_steps(8);
    assert!(is_set(&h), "done again");
}

/// Opens the history from the Edit menu.
fn open_history(h: &mut Window) {
    h.get_by_label("Edit").click();
    h.run_steps(2);
    crate::ui::rail_button(h, "Undo history").click();
    h.run_steps(8);
}

#[test]
fn a_click_in_the_history_goes_back_and_forward() {
    let mut h = app();
    h.run_steps(4);
    set(&mut h);
    open_history(&mut h);
    h.get_by_label("Revert: set timeline.fold_lanes");
    h.get_by_label("Before your first change").click();
    h.run_steps(8);
    assert!(!is_set(&h), "gone back before it");
    h.get_by_label("Went over 1 change");
    h.get_by_label("set timeline.fold_lanes").click();
    h.run_steps(8);
    assert!(is_set(&h), "gone forward to it");
}

#[test]
fn the_history_follows_a_change_and_reverts_one() {
    let mut h = app();
    h.run_steps(4);
    open_history(&mut h);
    assert!(h.query_by_label("set timeline.fold_lanes").is_none(), "nothing is changed yet");
    set(&mut h);
    h.run_steps(8);
    h.get_by_label("Revert: set timeline.fold_lanes").click();
    h.run_steps(8);
    assert!(!is_set(&h), "taken back");
    h.get_by_label("The step is taken back");
}
