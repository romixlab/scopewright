//! What the reader says beside what it found: its notes at their place, and what it leaves out.

use super::words::{clause, counted, length, sentence};
use core::hash::Hash;
use egui::Ui;
use eventfull_reader_api::LeftOutOwned;
use eventfull_table_api::{NoteLevel, NoteOwned, Place};
use ve_basics::fold_rest;
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tone, UiExt as _};

/// How many notes are in view at one place; the rest is under a fold.
const NOTES_IN_VIEW: usize = 5;

/// The word for `level`, and its tone.
pub(super) const fn level(level: NoteLevel) -> (&'static str, Tone) {
    match level {
        NoteLevel::Told => ("Note", Tone::Neutral),
        NoteLevel::Doubtful => ("Doubtful", Tone::Warn),
        NoteLevel::Failed => ("Failed", Tone::Crit),
        NoteLevel::Unknown(_) => ("Note of an unknown level", Tone::Warn),
    }
}

/// Draws those of `notes` whose place `is_here`, each after what `begins` says of its place.
pub(super) fn show(
    ui: &mut Ui,
    id: impl Hash + core::fmt::Debug,
    notes: &[NoteOwned],
    is_here: impl Fn(Place) -> bool,
    begins: impl Fn(Place) -> Option<String>,
) {
    let here: Vec<&NoteOwned> = notes.iter().filter(|note| is_here(note.place)).collect();
    let (seen, rest) = here.split_at(here.len().min(NOTES_IN_VIEW));
    let draw = |ui: &mut Ui, notes: &[&NoteOwned]| {
        for note in notes {
            let (level, tone) = level(note.level);
            let place = begins(note.place).map(|place| format!("{place}: ")).unwrap_or_default();
            notice(ui, tone, format!("{level}: {place}{}", sentence(&note.text)));
        }
    };
    draw(ui, seen);
    if !rest.is_empty() {
        let failed = rest.iter().filter(|note| note.level == NoteLevel::Failed).count();
        let with = if failed == 0 {
            String::new()
        } else {
            format!(", {failed} of them failed")
        };
        let header = format!("{}{with}", counted(length(rest), "further note"));
        let (header, _) = fold_rest(ui, ("sw_import_ui.notes", id), header, |ui| draw(ui, rest));
        Tip::new("Further notes").text("Shows the rest of what the reader says here").show(header);
    }
}

/// Draws what of the file is not taken in, whatever is picked.
pub(super) fn left_out_ui(ui: &mut Ui, left_out: &[LeftOutOwned]) {
    if left_out.is_empty() {
        hint(ui, "The reader leaves nothing out.");
        return;
    }
    let what = if left_out.len() == 1 {
        "1 thing".to_owned()
    } else {
        format!("{} things", left_out.len())
    };
    let heading = ui.strong(format!("Left out of the file: {what}"));
    Tip::new("Left out")
        .text("The project does not get it, whatever is taken above. \"Keep as it is\" keeps the whole file")
        .show(heading);
    let (seen, rest) = left_out.split_at(left_out.len().min(NOTES_IN_VIEW));
    let draw = |ui: &mut Ui, left_out: &[LeftOutOwned]| {
        for one in left_out {
            notice(ui, Tone::Warn, left_out_text(one));
        }
    };
    draw(ui, seen);
    if !rest.is_empty() {
        let header = format!("{} left out", counted(length(rest), "further thing"));
        let (header, _) = fold_rest(ui, "sw_import_ui.left_out", header, |ui| draw(ui, rest));
        Tip::new("Further things").text("Shows the rest of what is left out").show(header);
    }
}

fn left_out_text(one: &LeftOutOwned) -> String {
    let text = clause(&one.text);
    match one.at {
        Some(at) => format!("{text}: {} from byte {}.", counted(at.len, "byte"), at.at),
        None => format!("{text}. The reader does not say where it is."),
    }
}
