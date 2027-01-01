//! Arranging by hand: a part that is dragged, resized or stepped by key moves in the text of the file, and the rest of the
//! text stays.

use crate::bench::{PATH, SUPPLY, Window, allow, is_off, open, open_high, put, with_supply, without_line};
use egui::accesskit::Toggled;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{Data as _, PartContentOwned, PartWanted};
use sw_api::sw_session_api::{History as _, Session as _};
use sw_panel_testkit::{Bench, shows, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// A panel with a grid, and words of its author at every place where a tool would lose them.
pub(crate) const GRID: &str = r#"// The supply of bench 3.
panel supply title="Bench supply" words=1 {
    uses {
        device psu api="sw_fake_device"
    }
    /* Six columns are one half
       of the panel. */
    grid main columns=12 {
        reading v of="psu.output.measured_voltage" label="Voltage" column=1 row=1 column-span=6 row-span=2 // at the clamps
        reading i of="psu.output.measured_current" label="Current"   column=7 row=1 column-span=6 row-span=2

        // the only control
        switch on to="psu.output.enabled" column=1 row=3 column-span=6 label="Output on"
        /- text note says="not yet" column=1 row=9
    }
}
"#;

pub(crate) const FREE: &str = r#"panel supply title="Bench supply" words=1 {
    uses {
        device psu api="sw_fake_device"
    }
    free main area-width=400 area-height=240 {
        reading v of="psu.output.measured_voltage" label="Voltage" x=8 y=16 width=160 height=48 // at the clamps
    }
}
"#;

/// The text of the panel's file now.
pub(crate) fn text(bench: &Bench) -> String {
    let path = DataPathOwned(MaxLen::new(PATH.to_owned()).expect("a short path"));
    let at = DataRefOwned { place: DataPlaceOwned::Project, path };
    let served = bench.commands.clone().served();
    let wanted = PartWanted::BytesFrom(Bytes::new(0));
    let part = block_on(served.data().read_file(&CallContext::local(), at, wanted)).expect("the file is there");
    assert!(part.next.is_none(), "a short file is one part");
    match part.content {
        PartContentOwned::Bytes(bytes) => String::from_utf8(bytes.into_inner()).expect("text"),
        PartContentOwned::Text(text) => text.into_inner(),
        PartContentOwned::Unknown(_) => String::new(),
    }
}

/// Takes the last change of the project back, as Ctrl+Z in the app does.
pub(crate) fn undo(bench: &Bench) {
    let served = bench.commands.clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("there is a step");
}

/// The tile of `panel`, its parts unlocked, high enough for the list over them.
pub(crate) fn arranging(panel: &str) -> (Bench, Window) {
    let (bench, _supply) = with_supply("psu", panel);
    let mut h = open_high(&bench);
    until(&mut h, "the values", |h| shows(h, "Voltage: 0.000 V"));
    assert!(h.query_by_label_contains("Voltage, ").is_none(), "a panel opens locked");
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "the blocks", |h| h.query_by_label_contains("Voltage, ").is_some());
    (bench, h)
}

/// Where the block of the part `name` is.
pub(crate) fn block(h: &Window, name: &str) -> Rect {
    h.get_by_label_contains(&format!("{name}, ")).rect()
}

pub(crate) fn button(h: &mut Window, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
}

/// Takes hold at `from` and goes to `to` without letting go.
pub(crate) fn hold(h: &mut Window, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.run_steps(2);
    button(h, from, true);
    for step in 1..=6_u8 {
        h.event(Event::PointerMoved(from.lerp(to, f32::from(step) / 6.0)));
        h.run_steps(1);
    }
}

pub(crate) fn drag(h: &mut Window, from: Pos2, to: Pos2) {
    hold(h, from, to);
    button(h, to, false);
}

/// Presses a key with the keyboard on the block of `name`.
pub(crate) fn press(h: &mut Window, name: &str, modifiers: Modifiers, key: Key) {
    h.get_by_label_contains(&format!("{name}, ")).focus();
    h.run_steps(2);
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

#[test]
fn a_part_dropped_on_one_of_its_size_trades_places_and_an_undo_takes_it_back() {
    let (bench, mut h) = arranging(GRID);
    let (from, to) = (block(&h, "Voltage").center(), block(&h, "Current").center());
    drag(&mut h, from, to);
    let moved = GRID
        .replace("label=\"Voltage\" column=1", "label=\"Voltage\" column=7")
        .replace("label=\"Current\"   column=7", "label=\"Current\"   column=1");
    until(&mut h, "the file to have both places and every other word", |_| text(&bench) == moved);
    until(&mut h, "the panel to show them", |h| shows(h, "Voltage, column 7, row 1"));
    undo(&bench);
    assert_eq!(text(&bench), GRID, "one undo takes the whole step back");
    until(&mut h, "the parts to go back", |h| shows(h, "Voltage, column 1, row 1"));
    assert!(shows(&h, "Current, column 7, row 1"));
}

#[test]
fn a_part_is_resized_at_its_edge() {
    let (bench, mut h) = arranging(GRID);
    let column = (block(&h, "Current").left() - block(&h, "Voltage").left()) / 6.0;
    let edge = block(&h, "Output on").right_center() - vec2(2.0, 0.0);
    drag(&mut h, edge, edge + vec2(column * 3.0, 0.0));
    let wider = GRID.replace("row=3 column-span=6", "row=3 column-span=9");
    until(&mut h, "the file to have the size", |_| text(&bench) == wider);
    undo(&bench);
    until(&mut h, "the size before", |h| shows(h, "Output on, column 1, row 3, 6 × 1 cells"));
    assert_eq!(text(&bench), GRID);
}

#[test]
fn the_keys_move_and_resize_each_step_a_write_of_its_own() {
    let (bench, mut h) = arranging(GRID);
    press(&mut h, "Output on", Modifiers::NONE, Key::ArrowRight);
    press(&mut h, "Output on", Modifiers::SHIFT, Key::ArrowLeft);
    let moved = GRID.replace("column=1 row=3 column-span=6", "column=2 row=3 column-span=6");
    let both = GRID.replace("column=1 row=3 column-span=6", "column=2 row=3 column-span=5");
    until(&mut h, "both steps in the file", |_| text(&bench) == both);
    undo(&bench);
    assert_eq!(text(&bench), moved, "an undo takes one step back");
    undo(&bench);
    assert_eq!(text(&bench), GRID);
    until(&mut h, "the panel to follow", |h| shows(h, "Output on, column 1, row 3, 6 × 1 cells"));
}

#[test]
fn escape_takes_a_move_back_before_the_drop() {
    let (bench, mut h) = arranging(GRID);
    let (from, to) = (block(&h, "Voltage").center(), block(&h, "Current").center());
    hold(&mut h, from, to);
    h.key_press(Key::Escape);
    h.run_steps(2);
    button(&mut h, to, false);
    h.run_steps(20);
    assert!(shows(&h, "Voltage, column 1, row 1"));
    assert_eq!(text(&bench), GRID);
}

#[test]
fn a_free_part_moves_in_points() {
    let (bench, mut h) = arranging(FREE);
    press(&mut h, "Voltage", Modifiers::NONE, Key::ArrowRight);
    let moved = FREE.replace("x=8 y=16", "x=16 y=16");
    until(&mut h, "the file to have the place", |_| text(&bench) == moved);
    undo(&bench);
    until(&mut h, "the place before", |h| shows(h, "Voltage, 8 pt from the left"));
}

#[test]
fn a_move_keeps_what_was_typed_into_the_file_meanwhile() {
    let (bench, mut h) = arranging(GRID);
    let edited = GRID.replace("bench 3", "bench 4");
    put(&bench, PATH, &edited);
    press(&mut h, "Output on", Modifiers::NONE, Key::ArrowRight);
    let both = edited.replace("column=1 row=3", "column=2 row=3");
    until(&mut h, "both changes", |_| text(&bench) == both);
}

#[test]
fn widgets_do_not_act_while_the_parts_are_arranged() {
    let (bench, supply) = with_supply("psu", GRID);
    let mut h = open_high(&bench);
    until(&mut h, "the values", |h| shows(h, "Voltage: 0.000 V"));
    allow(&mut h);
    until(&mut h, "the control", |h| !is_off(h, "Output on"));
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "the blocks", |h| h.query_by_label_contains("Voltage, ").is_some());
    assert!(is_off(&h, "Output on"));
    let at = block(&h, "Output on").center();
    drag(&mut h, at, at);
    h.run_steps(5);
    assert!(!supply.is_enabled());
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "the control again", |h| !is_off(h, "Output on"));
    assert!(h.query_by_label_contains("Voltage, ").is_none(), "locked again");
}

#[test]
fn an_error_in_the_file_ends_arranging_and_says_why() {
    let (bench, mut h) = arranging(GRID);
    put(&bench, PATH, &GRID.replace("columns=12", "column=12"));
    until(&mut h, "the lock to be off", |h| is_off(h, "Arrange"));
    let lock = h.get_by_label("Arrange").accesskit_node().description().unwrap_or_default();
    assert!(lock.contains("line 8, "), "{lock}");
    assert!(h.query_by_label_contains("Voltage, ").is_none(), "nothing can be moved");
    put(&bench, PATH, GRID);
    until(&mut h, "the lock to work", |h| !is_off(h, "Arrange"));
    let lock = h.get_by_label("Arrange").accesskit_node().toggled();
    assert_eq!(lock, Some(Toggled::False), "only the person unlocks the parts");
}

#[test]
fn a_panel_without_places_is_unlocked_and_gives_a_part_away() {
    let (bench, _supply) = with_supply("psu", SUPPLY);
    let mut h = open_high(&bench);
    until(&mut h, "the panel", |h| shows(h, "Set voltage: 5.000"));
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "its parts to pick", |h| shows(h, "Voltage, a part in the order of the text"));
    press(&mut h, "Current", Modifiers::NONE, Key::Delete);
    let without = without_line(SUPPLY, "reading i ");
    until(&mut h, "the file without the part", |_| text(&bench) == without);
    undo(&bench);
    assert_eq!(text(&bench), SUPPLY);
    until(&mut h, "the part again", |h| shows(h, "Current, a part in the order of the text"));
}
