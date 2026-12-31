//! The details of the entry picked, in the Inspector or in a place at the page: its headings and what can be done with it.

use crate::acts::Act;
use crate::edit::Editor;
use crate::finder::Place;
use crate::inspect::Inspector;
use crate::list::{self, Kind};
use crate::settings::Said;
use egui::{ScrollArea, TextWrapMode, Ui};
use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned};
use ve_basics::trim::bytes_text;
use ve_theme::props::Facts;
use ve_theme::{ActionButton, Tip, UiExt as _};

/// What the details say while no entry is picked.
pub(crate) const PICK: &str = "Pick an entry to see where it came from";

/// The entry picked.
#[derive(Clone, Copy)]
pub(crate) struct Of<'a> {
    pub(crate) entry: &'a EntryInfoOwned,
    /// All that are picked with it, itself among them, as the list has them.
    pub(crate) all: &'a [&'a EntryInfoOwned],
    /// The place that keeps it.
    pub(crate) place: &'a Place,
    /// What the settings say.
    pub(crate) said: &'a Said,
}

/// Draws the details of `picked`, of which `inspector` tells the rest, under the form of `editor`; what was clicked. Each entry
/// keeps the place it was scrolled to.
pub(crate) fn ui(ui: &mut Ui, editor: &mut Editor, inspector: &mut Inspector, picked: Option<Of<'_>>) -> Option<Act> {
    ScrollArea::vertical()
        .id_salt(("data.inspector", picked.map(|of| of.entry.path.0.as_str())))
        .auto_shrink(false)
        .show(ui, |ui| {
            editor.ui(ui);
            match picked {
                Some(of) => {
                    if of.all.len() > 1 {
                        several(ui, of);
                    }
                    about(ui, of.entry, of.said);
                }
                None => drop(ui.muted_label(PICK)),
            }
            // before the headings, whose length changes with the entry: the buttons stay in sight and in one place
            ui.section_header("Actions", "What can be done with the entry picked");
            let clicked = actions(ui, picked);
            inspector.ui(ui, picked.map(|of| of.entry));
            clicked
        })
        .inner
}

/// The entries picked together, each with why neither a step nor a recipe takes it.
fn several(ui: &mut Ui, of: Of<'_>) {
    ui.section_header(
        format!("{} entries are picked", of.all.len()),
        "Run a step takes them together, Run a recipe on each one by one",
    );
    sw_recipe_ui::listed(ui, "entries", of.all, |ui, entry| {
        ui.label(list::name(entry));
        if let Some(why) = Act::Step.off_for(Some(entry), of.place) {
            ui.muted_label(why);
        }
    });
}

/// What the list knows of `entry`; `said` is what the settings say.
fn about(ui: &mut Ui, entry: &EntryInfoOwned, said: &Said) {
    let name = list::name(entry);
    let wrap = ui.style_mut().wrap_mode.replace(TextWrapMode::Truncate);
    ui.section_header(name.as_str(), format!("{name}\nThe entry picked in the list"));
    ui.style_mut().wrap_mode = wrap;
    Facts::new("data.entry").show(ui, |facts| {
        facts.fact("Group", Kind::of(entry).title(), "The group it stands in by kind");
        let holds = said.fact(entry).unwrap_or_else(|| list::fact(entry));
        facts.fact("Holds", holds, "Its rows, its use, its value or its size");
        if !matches!(entry.kind, EntryKindOwned::Script { .. }) {
            facts.fact("Size", bytes_text(entry.size.get()), "What it takes where it is kept");
        }
        facts.fact("Made by", list::maker(entry), "The person or the agent who changed it last");
    });
    ui.horizontal_wrapped(|ui| {
        for mark in list::marks(entry).into_iter().chain(said.mark(entry)) {
            ui.badge(mark.word, mark.tone, mark.about);
        }
    });
}

/// The buttons, all of them always; each off one says why.
fn actions(ui: &mut Ui, picked: Option<Of<'_>>) -> Option<Act> {
    let mut clicked = None;
    let place = picked.map_or(&Place::Project, |of| of.place);
    let all = picked.map_or(&[][..], |of| of.all);
    ui.horizontal_wrapped(|ui| {
        for act in Act::ENTRY {
            let button = ActionButton::new(act.label(), act.help()).disabled_because(act.off_for_all(all, place));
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
