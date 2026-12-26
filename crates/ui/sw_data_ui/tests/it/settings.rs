//! The group Settings over the real commands: the values the project sets, what is ignored, and what an older version kept.

use crate::bench::{PAGE, api_in};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::sw_data_api::Data as _;
use sw_commands::{Commands, SettledTasks};
use sw_data_ui::{DataPanel, DataWish};
use ww_api::prelude::MaxLen;

const FOLD: &str = "timeline.fold_lanes";

/// The page of a project that sets `values`, with the group Settings open.
fn page(folder: &std::path::Path, values: &[(&str, &str)]) -> (Harness<'static, DataPanel>, Commands) {
    let tasks = Arc::new(SettledTasks::new());
    let (api, manual, commands) = api_in(folder, tasks.clone());
    for (key, value) in values {
        set(&commands, key, value);
    }
    let mut h = sw_ui_testkit::settled_with(PAGE, (manual, tasks), DataPanel::ui, DataPanel::new(api));
    ve_theme::setup(&h.ctx);
    h.run_steps(6);
    click(&mut h, &format!("Settings, {}", values.len()));
    (h, commands)
}

fn set(commands: &Commands, key: &str, value: &str) {
    let person = commands.caller();
    let key = MaxLen::new(key.to_owned()).expect("short");
    let value = MaxLen::new(value.to_owned()).expect("short");
    block_on(async { person.data().set_setting(&person.cx(), key, Some(value)).await }).expect("set");
}

fn click(h: &mut Harness<'_, DataPanel>, label: &str) {
    h.get_by_label(label).click();
    // a command, the change it makes and the read after it
    h.run_steps(16);
}

fn is_off(h: &Harness<'_, DataPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn a_setting_is_listed_with_its_value_and_can_be_taken_out() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands) = page(folder.path(), &[(FOLD, "false")]);
    assert!(h.query_by_label(FOLD).is_none(), "a key that is set is no faint line");
    h.get_by_label("timeline.folded_height");
    click(&mut h, "timeline.fold_lanes, false");
    assert!(is_off(&h, "Rename or move"), "its name is the setting");
    assert!(is_off(&h, "Write a note"));
    click(&mut h, "Open");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Settings));

    set(&commands, FOLD, "true");
    h.run_steps(16);
    h.get_by_label("timeline.fold_lanes, true");
    click(&mut h, "Remove");
    h.get_by_label("Settings, 0");
    h.get_by_label(FOLD);
}

#[test]
fn the_plus_of_the_settings_asks_for_their_window() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands) = page(folder.path(), &[]);
    click(&mut h, "Add a setting");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Settings));
}
