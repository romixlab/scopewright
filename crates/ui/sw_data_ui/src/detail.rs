//! The Inspector's place at the right of the page: the entry picked, its headings and what can be done with it.

use crate::acts::Act;
use crate::list::{self, Kind};
use egui::{ScrollArea, Ui};
use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned};
use ve_basics::trim::bytes_text;
use ve_theme::props::Facts;
use ve_theme::{ActionButton, Tip, UiExt as _};

/// What the place says while no entry is picked.
pub(crate) const PICK: &str = "Pick an entry to see where it came from";

/// The headings, with what each will hold.
const HEADINGS: [(&str, &str); 5] = [
    ("Conditions", "What held while it was measured: a supply, a temperature, a board"),
    ("Columns", "Each column with its unit and its range"),
    ("Where it came from", "The file, the script or the span of a recording it was made from"),
    ("Versions", "Each change with its time and who made it, to go back to"),
    ("Notes", "What a person or an agent wrote about it"),
];

/// Draws the place for `picked`; what was clicked.
pub(crate) fn ui(ui: &mut Ui, picked: Option<&EntryInfoOwned>) -> Option<Act> {
    ScrollArea::vertical()
        .id_salt("data.inspector")
        .auto_shrink(false)
        .show(ui, |ui| {
            match picked {
                Some(entry) => about(ui, entry),
                None => drop(ui.muted_label(PICK)),
            }
            for (title, about) in HEADINGS {
                ui.section_header(title, about);
                let says = if picked.is_some() { "Not read yet in this version" } else { about };
                ui.muted_label(says);
            }
            ui.section_header("Actions", "What can be done with the entry picked");
            actions(ui, picked)
        })
        .inner
}

/// What the list knows of `entry`.
fn about(ui: &mut Ui, entry: &EntryInfoOwned) {
    ui.section_header(list::name(entry), "The entry picked in the list");
    Facts::new("data.entry").show(ui, |facts| {
        facts.fact("Group", Kind::of(entry).title(), "The group it stands in by kind");
        facts.fact("Holds", list::fact(entry), "Its rows, its use or its size");
        if !matches!(entry.kind, EntryKindOwned::Script { .. }) {
            facts.fact("Size", bytes_text(entry.size.get()), "What it takes in the project");
        }
        facts.fact("Made by", list::maker(entry), "The person or the agent who changed it last");
    });
    ui.horizontal_wrapped(|ui| {
        for mark in list::marks(entry) {
            ui.badge(mark.word, mark.tone, mark.about);
        }
    });
}

/// The buttons, all of them always; each off one says why.
fn actions(ui: &mut Ui, picked: Option<&EntryInfoOwned>) -> Option<Act> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for act in Act::ENTRY {
            let button = ActionButton::new(act.label(), act.help()).disabled_because(act.off_for(picked));
            if ui.add(button).clicked() {
                clicked = Some(act);
            }
        }
    });
    clicked
}

/// The middle while entries are there and none is open beside the list.
pub(crate) fn nothing_open(ui: &mut Ui, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() / 2.0);
        let said = ui.muted_label(text);
        Tip::new("Tiles")
            .text("What is opened stands here, split and tabbed as on the Timeline page")
            .show(said);
    });
}
