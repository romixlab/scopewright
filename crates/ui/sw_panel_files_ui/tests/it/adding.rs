//! Parts added from the list and removed by key, menu and button: each is one step of the file, and the rest of the text stays.

use crate::arranging::{FREE, GRID, arranging, block, press, text, undo};
use crate::bench::{Window, is_off, without_line};
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_panel_testkit::{Bench, shows, until};

/// The header of the supply's output in the list.
const OUTPUT: &str = "output: 6 items";

/// [arranging] with the items of the output unfolded.
fn listing(panel: &str) -> (Bench, Window) {
    let (bench, mut h) = arranging(panel);
    until(&mut h, "the items of the supply", |h| shows(h, OUTPUT));
    h.get_by_label(OUTPUT).click_accesskit();
    until(&mut h, "the output unfolded", |h| shows(h, "Add output.enabled"));
    (bench, h)
}

/// Clicks the button `label` once it is there: the list is made anew after the file changed.
fn click(h: &mut Window, label: &str) {
    until(h, label, |h| shows(h, label));
    h.get_by_label(label).click_accesskit();
    h.run_steps(2);
}

#[test]
fn an_item_is_added_as_the_part_that_fits_it_and_an_undo_takes_it_back() {
    let (bench, mut h) = listing(GRID);
    click(&mut h, "Add output.enabled");
    until(&mut h, "the switch in the file", |_| text(&bench).contains("switch enabled "));
    let added = text(&bench);
    assert!(
        added.contains("switch enabled to=\"psu.output.enabled\" label=\"Enabled\" column=7 row=3"),
        "{added}"
    );
    assert_eq!(without_line(&added, "switch enabled "), GRID, "every other word stays");
    until(&mut h, "the part in the panel", |h| shows(h, "Enabled, column 7, row 3"));
    undo(&bench);
    assert_eq!(text(&bench), GRID, "one undo takes the whole part back");
    until(&mut h, "the part to go", |h| !shows(h, "Enabled, column 7"));
}

#[test]
fn an_item_offers_each_part_that_fits_it() {
    let (bench, mut h) = listing(GRID);
    click(&mut h, "Add a slider of output.voltage");
    until(&mut h, "the slider", |_| text(&bench).contains("slider voltage to=\"psu.output.voltage\""));
    click(&mut h, "Add output.voltage");
    until(&mut h, "the field", |_| text(&bench).contains("field voltage-2 to=\"psu.output.voltage\""));
    click(&mut h, "Add a chart of output.measured_voltage");
    until(&mut h, "the chart", |_| {
        text(&bench).contains("chart measured_voltage of=\"psu.output.measured_voltage\"")
    });
    click(&mut h, "Add output.clear_log");
    until(&mut h, "the button", |_| text(&bench).contains("button clear_log does=\"psu.output.clear_log\""));
    for _step in 0..4_u8 {
        undo(&bench);
    }
    assert_eq!(text(&bench), GRID, "a step for each part");
}

#[test]
fn the_list_neither_moves_the_parts_nor_changes_its_buttons() {
    let (bench, mut h) = arranging(GRID);
    let before = block(&h, "Output on");
    until(&mut h, "the items of the supply", |h| shows(h, OUTPUT));
    assert_eq!(block(&h, "Output on"), before, "the items came");
    click(&mut h, OUTPUT);
    until(&mut h, "the output unfolded", |h| shows(h, "Add output.enabled"));
    h.get_by_label_contains("Current, ").focus();
    until(&mut h, "the part picked", |h| shows(h, "Picked: Current"));
    assert_eq!(block(&h, "Output on"), before, "a group is unfolded and a part is picked");
    let button = |h: &Window| h.get_by_label("Add output.enabled").accesskit_node().id();
    let id = button(&h);
    click(&mut h, "Add a slider of output.voltage");
    until(&mut h, "the slider in the file", |_| text(&bench).contains("slider voltage "));
    until(&mut h, "its line in what the panel may set", |h| shows(h, "Voltage, column 7, row 3"));
    assert_eq!(button(&h), id, "a click under way still finds its button");
}

#[test]
fn plain_parts_are_added_and_those_of_modules_are_off() {
    let (bench, mut h) = arranging(FREE);
    assert!(is_off(&h, "Add a canvas") && is_off(&h, "Add settings"));
    assert!(!is_off(&h, "Add pages") && !is_off(&h, "Add a free area"));
    click(&mut h, "Add a text");
    until(&mut h, "the text in the file", |_| text(&bench).contains("text text says=\"Text\""));
    let line = text(&bench);
    let line = line.lines().find(|line| line.contains("text text ")).unwrap_or_default();
    assert!(line.contains(" x=") && line.contains(" width="), "it has a place in points: {line}");
}

#[test]
fn a_part_is_removed_by_key_with_its_words_alone() {
    let (bench, mut h) = arranging(GRID);
    press(&mut h, "Current", Modifiers::NONE, Key::Delete);
    until(&mut h, "the file without the part", |_| text(&bench) == without_line(GRID, "reading i "));
    until(&mut h, "the panel without it", |h| !shows(h, "Current, column"));
    undo(&bench);
    assert_eq!(text(&bench), GRID);
    until(&mut h, "the part again", |h| shows(h, "Current, column 7, row 1"));
}

#[test]
fn a_part_is_removed_by_its_menu_and_by_the_button_over_the_panel() {
    let (bench, mut h) = arranging(GRID);
    assert!(is_off(&h, "Remove the picked part"), "nothing is picked");
    let pos = block(&h, "Current").center();
    for pressed in [true, false] {
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(2);
    }
    until(&mut h, "the menu", |h| h.query_by_label("Remove").is_some());
    assert!(is_off(&h, "Arrange inside"), "nothing stands in a reading");
    click(&mut h, "Remove");
    let once = without_line(GRID, "reading i ");
    until(&mut h, "the file without the part", |_| text(&bench) == once);
    h.get_by_label_contains("Output on, ").focus();
    until(&mut h, "the part picked", |h| shows(h, "Picked: Output on"));
    click(&mut h, "Remove the picked part");
    until(&mut h, "the file without both", |_| text(&bench) == without_line(&once, "switch on "));
    undo(&bench);
    undo(&bench);
    assert_eq!(text(&bench), GRID, "a step for each part");
}
