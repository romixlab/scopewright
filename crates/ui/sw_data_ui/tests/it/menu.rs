//! The menu of a line of the list: all that can be done with the entry, done to what is picked.

use crate::bench::{PAGE, commands, settled};
use crate::made;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::{Harness, Node};
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_commands::SettledTasks;
use sw_data_ui::{DataPanel, DataWish, ModuleMenu};
use sw_module_menus::made as modules;
use ww_api::prelude::MaxLen;

/// The labels of the menu, from the top down.
const ITEMS: [&str; 12] = [
    "Open",
    "Rename or move",
    "Write a note",
    "Run a step",
    "Run a recipe on each",
    "Export…",
    "Take out",
    "Open outside",
    "Keep on this PC",
    "Put into the project",
    "Remove",
    "Show the details",
];

fn full() -> Harness<'static, DataPanel> {
    settled(PAGE, |api| DataPanel::reading(api, made::answers(made::entries(), 0), made::details()))
}

fn path(path: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(path.to_owned()).expect("short"))
}

/// Opens the menu of the line whose words hold `part`.
fn open_menu(h: &mut Harness<'_, DataPanel>, part: &str) {
    h.get_by_label_contains(part).click_secondary();
    h.run_steps(6);
}

/// The item `label` of the menu open over the list; the details at the right of the page have buttons of the same names.
fn item<'h>(h: &'h Harness<'_, DataPanel>, label: &'h str) -> Option<Node<'h>> {
    h.query_all_by_label(label).find(|node| node.rect().right() < PAGE.x / 2.0)
}

fn is_off(h: &Harness<'_, DataPanel>, label: &str) -> bool {
    item(h, label).expect("in the menu").accesskit_node().is_disabled()
}

fn choose(h: &mut Harness<'_, DataPanel>, label: &str) {
    item(h, label).expect("in the menu").click();
    h.run_steps(6);
}

#[test]
fn the_menu_of_a_line_picks_it_and_offers_every_action() {
    let mut h = full();
    open_menu(&mut h, "sweeps/efficiency, 401 rows");
    assert_eq!(h.state().picked(), Some("data/sweeps/efficiency"));
    for label in ITEMS {
        assert!(item(&h, label).is_some(), "{label}");
    }
    assert!(is_off(&h, "Take out"), "a table goes out with Export");
    choose(&mut h, "Export…");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Export(path("data/sweeps/efficiency"))));
    assert!(item(&h, "Export…").is_none(), "the menu is closed");
}

/// The columns of a table come with its details, so an entry for certain ones shows once they are read.
#[test]
fn a_table_of_the_list_has_the_entries_of_modules_and_a_file_has_none() {
    let modules = modules::with(vec![
        modules::entry("smooth", vec![modules::on_table(&[("efficiency", "%")])], modules::a_step()),
        modules::entry("volts", vec![modules::on_table(&[("efficiency", "V")])], modules::a_step()),
    ]);
    let commands = commands(Arc::new(SettledTasks::new()));
    commands.use_modules(modules);
    let menu = ModuleMenu::new(move || commands.module_entries());
    let mut h = settled(PAGE, |api| {
        DataPanel::reading(api, made::answers(made::entries(), 0), made::details()).with_entries(menu)
    });
    open_menu(&mut h, "limits.pdf, ");
    assert!(item(&h, modules::TITLE).is_none(), "a file is no table");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);

    h.get_by_label_contains("sweeps/efficiency, 401 rows").click();
    h.run_steps(30);
    open_menu(&mut h, "sweeps/efficiency, 401 rows");
    assert!(
        h.query_by_label_contains("they show once this table alone is picked and read").is_some(),
        "one column is not read"
    );
    h.get_by_label(modules::TITLE).click();
    h.run_steps(4);
    assert!(h.query_by_label("Do volts").is_none(), "another unit");
    h.get_by_label("Do smooth").click();
    h.run_steps(6);
    let Some(DataWish::StepOf(at, step)) = h.state_mut().take_wish() else {
        panic!("a step was chosen")
    };
    assert_eq!(
        (at, step.module.as_str(), step.step),
        (path("data/sweeps/efficiency"), modules::MODULE, modules::step())
    );
}

#[test]
fn the_menu_renames_the_entry_it_was_opened_on() {
    let mut h = full();
    open_menu(&mut h, "limits.pdf, ");
    choose(&mut h, "Rename or move");
    h.get_by_label("files/limits.pdf");
    assert!(h.query_all_by_label("New name").next().is_some(), "its form");
}

/// Several lines picked stay picked under the menu of one of them, and a line beside them is picked alone.
#[test]
fn the_menu_of_a_line_among_several_is_for_all_of_them() {
    let table = |(name, size)| made::entry(name, made::table(5), size);
    let entries = [("data/scan 1", 103), ("data/scan 2", 102), ("data/scan 3", 101)].map(table).to_vec();
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(entries, 0), made::details()));
    h.get_by_label("scan 1, 5 rows").click();
    h.run_steps(6);
    h.get_by_label("scan 2, 5 rows").click_modifiers(egui::Modifiers::COMMAND);
    h.run_steps(6);
    open_menu(&mut h, "scan 1, 5 rows");
    assert!(is_off(&h, "Remove"), "it is done to one at a time");
    choose(&mut h, "Run a step");
    let both = ["data/scan 1", "data/scan 2"].map(path).to_vec();
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Step(both)));

    open_menu(&mut h, "scan 3, 5 rows");
    choose(&mut h, "Run a step");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Step(vec![path("data/scan 3")])));
}
