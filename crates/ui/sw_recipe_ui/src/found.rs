//! What a step of a recipe found when it ran: its notes, those a person must see first, and its numbers.

use crate::list::listed;
use crate::words::{measured, said};
use core::fmt::Write as _;
use egui::{Label, Ui};
use eventfull_table_api::Measure;
use sw_api::sw_items::recipe::{
    RecipeAboutOwned, RecipeBandOwned, RecipeFigureOwned, RecipeLevel, RecipeLimitOwned, RecipeMarkOwned, RecipeMeasure, RecipeNoteOwned,
    RecipeStepDoneOwned,
};
use ve_theme::props::notice;
use ve_theme::{Tip, Tone, UiExt as _};

/// `number` as the texts of numbers take it.
const fn measure(number: RecipeMeasure) -> Measure {
    Measure { value: number.value, error: number.error }
}

/// The name of `band`, which is at `at` in the list: its own, else its number.
fn band_name(band: &RecipeBandOwned, at: usize) -> String {
    if band.says_name.trim().is_empty() {
        format!("band {}", at + 1)
    } else {
        sw_panels::shown_name(&band.says_name)
    }
}

/// What `about` is, `None` for all the step made.
fn about_text(about: &RecipeAboutOwned, done: &RecipeStepDoneOwned) -> Option<String> {
    match about {
        RecipeAboutOwned::Column { says_name } => Some(sw_panels::shown_name(says_name)),
        RecipeAboutOwned::Band(at) => {
            let at = usize::from(at.get());
            Some(done.bands.get(at).map_or_else(|| format!("band {}", at + 1), |band| band_name(band, at)))
        }
        RecipeAboutOwned::All | RecipeAboutOwned::Unknown(_) => None,
    }
}

/// Whether the step found nothing at all to tell of.
fn is_nothing(done: &RecipeStepDoneOwned) -> bool {
    done.bands.is_empty() && done.marks.is_empty() && done.figures.is_empty() && done.limits.is_empty()
}

/// The notes of `done`: failures, then doubts, then what is to know.
pub(crate) fn notes(ui: &mut Ui, done: &RecipeStepDoneOwned) {
    let (told, mut grave): (Vec<&RecipeNoteOwned>, Vec<_>) = done.notes.iter().partition(|note| note.level == RecipeLevel::Told);
    grave.sort_by_key(|note| note.level != RecipeLevel::Failed);
    listed(ui, "notes to look at", &grave, |ui, note| {
        let (tone, level) = match note.level {
            RecipeLevel::Failed => (Tone::Crit, "Failed"),
            RecipeLevel::Doubtful | RecipeLevel::Told | RecipeLevel::Unknown(_) => (Tone::Warn, "Doubtful"),
        };
        notice(ui, tone, format!("{level}: {}", note_text(note, done)));
    });
    listed(ui, "notes", &told, |ui, note| {
        ui.add(Label::new(note_text(note, done)).wrap());
    });
}

fn note_text(note: &RecipeNoteOwned, done: &RecipeStepDoneOwned) -> String {
    let text = said(&note.says_text);
    about_text(&note.about, done).map_or_else(|| text.clone(), |about| format!("{about}: {text}"))
}

/// The numbers of `done` under a fold; nothing where it found none.
pub(crate) fn findings(ui: &mut Ui, done: &RecipeStepDoneOwned) {
    let left_out = done.left_out.get();
    if is_nothing(done) && left_out == 0 {
        return;
    }
    let count = done.bands.len() + done.marks.len() + done.figures.len() + done.limits.len();
    let (header, _) = ve_basics::fold_rest(ui, "recipe-findings", format!("What it found ({count})"), |ui| {
        listed(ui, "figures", &done.figures, |ui, figure| line(ui, figure_text(figure, done), FIGURE));
        listed(ui, "limits", &done.limits, |ui, limit| line(ui, limit_text(limit, done), LIMIT));
        let bands: Vec<_> = done.bands.iter().enumerate().collect();
        listed(ui, "bands", &bands, |ui, (at, band)| line(ui, band_text(band, *at), BAND));
        listed(ui, "marks", &done.marks, |ui, mark| line(ui, mark_text(mark), MARK));
        if left_out > 0 {
            ui.muted_label(format!("The record keeps no more: {left_out} are left out. Run the step alone to see them all."));
        }
    });
    Tip::new("What it found").text("Opens or closes the numbers of this step.").show(header);
}

const FIGURE: (&str, &str) = ("Figure", "After ± stands one standard deviation, where the step gives one.");
const LIMIT: (&str, &str) = (
    "Not found",
    "The step looked for it and it did not show. If it is there, it is at most this, with the chance beside it.",
);
const BAND: (&str, &str) = (
    "Band",
    "Its place, its full width at half its height, its height and its area. After ± stands one standard deviation.",
);
const MARK: (&str, &str) = ("Mark", "A place or a region that the step marked.");

fn line(ui: &mut Ui, text: String, (name, about): (&str, &str)) {
    let line = ui.add(Label::new(text).wrap());
    Tip::new(name).text(about).show(line);
}

/// ` (what it is about)`, or nothing.
fn beside(about: &RecipeAboutOwned, done: &RecipeStepDoneOwned) -> String {
    about_text(about, done).map(|about| format!(" ({about})")).unwrap_or_default()
}

fn figure_text(figure: &RecipeFigureOwned, done: &RecipeStepDoneOwned) -> String {
    let name = sw_panels::shown_name(&figure.says_name);
    format!("{name}{}: {}", beside(&figure.about, done), measured(measure(figure.number), &figure.says_unit))
}

fn limit_text(limit: &RecipeLimitOwned, done: &RecipeStepDoneOwned) -> String {
    let name = sw_panels::shown_name(&limit.says_name);
    let most = measured(Measure { value: limit.at_most, error: None }, &limit.says_unit);
    let chance = f64::from(limit.confidence.get()) / 10_000.0;
    format!("{name}{}: at most {most} ({chance} %)", beside(&limit.about, done))
}

fn band_text(band: &RecipeBandOwned, at: usize) -> String {
    let number = |number| measured(measure(number), "");
    format!(
        "{} of {} over {}: at {}, width {}, height {}, area {}",
        band_name(band, at),
        sw_panels::shown_name(&band.says_of),
        sw_panels::shown_name(&band.says_across),
        number(band.place),
        number(band.width),
        number(band.height),
        number(band.area)
    )
}

fn mark_text(mark: &RecipeMarkOwned) -> String {
    let at = |value| measured(Measure { value, error: None }, "");
    let mut text = format!("{} over {}", sw_panels::shown_name(&mark.says_name), sw_panels::shown_name(&mark.says_across));
    let written = match mark.to {
        None => write!(text, ": at {}", at(mark.from)),
        Some(to) => write!(text, ": {} to {}", at(mark.from), at(to)),
    };
    debug_assert!(written.is_ok(), "a text takes what is written to it");
    text
}
