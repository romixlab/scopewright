//! A board and a section inside a part of a grid: arranged by hand too, one level at a time.

use crate::arranging::{arranging, press, text, undo};
use crate::bench::{allow, is_off, without_line};
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{shows, until};

/// A grid with a section that holds a grid, one that holds a part in order, and a control beside them.
const NESTED: &str = r#"panel supply title="Bench supply" words=1 {
    uses {
        device psu api="sw_fake_device"
    }
    grid main columns=12 {
        reading shown of="psu.output.measured_voltage" label="Voltage" column=1 row=1 column-span=6
        switch on to="psu.output.enabled" label="Output on" column=7 row=1 column-span=6
        section limits title="Limits" column=1 row=2 column-span=6 row-span=5 {
            grid inner columns=4 {
                reading most of="psu.output.current_limit" label="Most" column=1 row=1 column-span=2 // of the supply
            }
        }
        section more title="More" column=7 row=2 column-span=6 row-span=5 {
            reading i of="psu.output.measured_current" label="Current"
        }
    }
}
"#;

#[test]
fn a_grid_in_a_part_of_another_is_arranged_by_hand() {
    let (bench, mut h) = arranging(NESTED);
    allow(&mut h);
    assert!(!shows(&h, "Most, column"), "it is moved with its part first");
    press(&mut h, "Limits", Modifiers::NONE, Key::Enter);
    until(&mut h, "the parts of the inner grid", |h| shows(h, "Most, column 1, row 1"));
    assert!(!shows(&h, "Output on, column"), "the outer grid rests");
    assert!(is_off(&h, "Output on"), "and its parts do not act");
    press(&mut h, "Most", Modifiers::NONE, Key::ArrowRight);
    let moved = NESTED.replace("column=1 row=1 column-span=2 //", "column=2 row=1 column-span=2 //");
    until(&mut h, "the place in the file", |_| text(&bench) == moved);
    undo(&bench);
    assert_eq!(text(&bench), NESTED);
    h.get_by_label("Back to the whole panel").click_accesskit();
    until(&mut h, "the outer grid again", |h| shows(h, "Output on, column 7, row 1"));
    assert!(!shows(&h, "Most, column"));
}

#[test]
fn a_part_of_a_section_in_a_grid_is_removed_and_one_added() {
    let (bench, mut h) = arranging(NESTED);
    press(&mut h, "More", Modifiers::NONE, Key::Enter);
    until(&mut h, "the part in the section", |h| shows(h, "Current, a part in the order of the text"));
    press(&mut h, "Current", Modifiers::NONE, Key::Delete);
    let without = without_line(NESTED, "reading i ");
    until(&mut h, "the file without it", |_| text(&bench) == without);
    h.get_by_label("Add a text").click_accesskit();
    until(&mut h, "a text in the section", |_| text(&bench).contains("text text says=\"Text\"\n"));
    let added = text(&bench);
    let (section, part) = (added.find("section more"), added.find("text text"));
    assert!(section.is_some() && section < part, "{added}");
    assert_eq!(without_line(&added, "text text "), without);
}
