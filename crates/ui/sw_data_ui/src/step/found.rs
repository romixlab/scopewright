//! What a step found, beside the plot: notes with their level, figures and bands with their errors, marks.

use super::run::Done;
use super::words::{measured, said};
use core::fmt::Write as _;
use egui::{Label, Ui};
use eventfull_dataset::{Columns, TableSource};
use eventfull_step_api::{FigureOwned, FindingsOwned, LimitOwned};
use eventfull_table_api::{BandOwned, ColumnAt, MarkAt, MarkOwned, Measure, NoteLevel, NoteOwned, Place};
use ve_theme::props::notice;
use ve_theme::{Tip, Tone, UiExt as _};

/// How many of a list are shown before the rest goes under a fold.
const FIRST: usize = 8;

/// Shows each of `items`: the first few, and the rest under a fold that says it holds more `what`.
pub(super) fn listed<T>(ui: &mut Ui, what: &str, items: &[T], mut each: impl FnMut(&mut Ui, &T)) {
    let (first, rest) = items.split_at(items.len().min(FIRST));
    first.iter().for_each(|item| each(ui, item));
    if rest.is_empty() {
        return;
    }
    let (header, _) = ve_basics::fold_rest(ui, ("step-list", what), format!("{} more {what}", rest.len()), |ui| {
        rest.iter().for_each(|item| each(ui, item));
    });
    Tip::new("The rest of the list").text("Opens or closes it.").show(header);
}

/// The units the bands of a result are in, by the columns that went in.
pub(super) struct Units<'a> {
    pub(super) columns: &'a Columns,
    pub(super) given: &'a [super::columns::Given],
}

impl Units<'_> {
    fn of(&self, at: ColumnAt) -> &str {
        let column = super::columns::column_at(self.given, at).and_then(|at| self.columns.get(at).ok());
        column.map_or("", |column| column.unit.symbol())
    }
}

/// Whether `found` has a band, a mark, a figure or a limit. A limit counts: that something is not there is a result.
pub(super) fn has_findings(found: &FindingsOwned) -> bool {
    !(found.bands.is_empty() && found.marks.is_empty() && found.figures.is_empty() && found.limits.is_empty())
}

/// Whether a result has nothing at all: no row and no finding.
fn is_nothing(done: &Done) -> bool {
    let has_rows = done.made.tables.iter().any(|made| made.table.row_count().get() > 0);
    !has_rows && !has_findings(&done.made.findings)
}

/// What `place` is in the result, `None` for all of it.
fn place_of(place: Place, done: &Done) -> Option<String> {
    let tables = &done.made.tables;
    let table = |at: u16| tables.get(usize::from(at));
    match place {
        // the one table there is needs no name
        Place::Table(at) => table(at).filter(|_| tables.len() > 1).map(|made| sw_panels::shown_name(&made.name)),
        Place::Column(ColumnAt { table: of, column }) => {
            let column = table(of)?.table.columns().iter().nth(usize::from(column))?;
            Some(sw_panels::shown_name(&column.name))
        }
        Place::Band(at) => done.made.findings.bands.get(usize::from(at)).map(|band| band_name(band, usize::from(at))),
        Place::All | Place::Unknown(_) => None,
    }
}

/// The name of `band`, which is at `at` in the list: its own, else its number.
fn band_name(band: &BandOwned, at: usize) -> String {
    if band.name.trim().is_empty() {
        format!("band {}", at + 1)
    } else {
        sw_panels::shown_name(&band.name)
    }
}

/// The notes of `done`, those a person must see first.
pub(super) fn notes(ui: &mut Ui, done: &Done) {
    if is_nothing(done) {
        notice(ui, Tone::Warn, "The step found nothing.");
    }
    let all = done.forewarned.iter().chain(&done.made.findings.notes);
    let all = all.map(|note| (note, place_of(note.place, done)));
    let (told, mut grave): (Vec<_>, Vec<_>) = all.partition(|(note, _)| note.level == NoteLevel::Told);
    grave.sort_by_key(|(note, _)| note.level != NoteLevel::Failed);
    listed(ui, "notes to look at", &grave, |ui, (note, place)| {
        let (tone, level) = match note.level {
            NoteLevel::Failed => (Tone::Crit, "Failed"),
            NoteLevel::Doubtful | NoteLevel::Told | NoteLevel::Unknown(_) => (Tone::Warn, "Doubtful"),
        };
        notice(ui, tone, format!("{level}: {}", note_text(note, place.as_deref())));
    });
    listed(ui, "notes", &told, |ui, (note, place)| {
        ui.add(Label::new(note_text(note, place.as_deref())).wrap());
    });
}

fn note_text(note: &NoteOwned, place: Option<&str>) -> String {
    let text = said(&note.text);
    place.map_or_else(|| text.clone(), |place| format!("{place}: {text}"))
}

/// The figures, the limits, the bands and the marks of `done`.
pub(super) fn findings(ui: &mut Ui, done: &Done, units: &Units<'_>) {
    let found = &done.made.findings;
    if !found.figures.is_empty() {
        ui.strong("Figures");
        listed(ui, "figures", &found.figures, |ui, figure| self::figure(ui, figure, done));
    }
    if !found.limits.is_empty() {
        ui.strong("Not found");
        listed(ui, "limits", &found.limits, |ui, limit| {
            let line = ui.add(Label::new(limit_text(limit, done)).wrap());
            Tip::new("Not found")
                .text("The step looked for it and it did not show. If it is there, it is at most this, with the chance beside it.")
                .show(line);
        });
    }
    if !found.bands.is_empty() {
        ui.strong("Bands");
        let bands: Vec<_> = found.bands.iter().enumerate().collect();
        listed(ui, "bands", &bands, |ui, (at, band)| {
            let line = ui.add(Label::new(band_text(band, *at, units)).wrap());
            Tip::new("Band")
                .text("Its place, its full width at half its height, its height and its area. After ± stands one standard deviation.")
                .show(line);
        });
    }
    if !found.marks.is_empty() {
        ui.strong("Marks");
        listed(ui, "marks", &found.marks, |ui, mark| {
            ui.add(Label::new(mark_text(mark, units)).wrap());
        });
    }
    if !done.layers.apart.is_empty() {
        ui.strong("Other tables");
        listed(ui, "tables", &done.layers.apart, |ui, name| {
            let line = ui.muted_label(name.as_str());
            Tip::new("Not in the plot")
                .text("It has no column that goes along the axis of the input.")
                .show(line);
        });
    }
}

fn figure(ui: &mut Ui, figure: &FigureOwned, done: &Done) {
    let name = sw_panels::shown_name(&figure.name);
    let place = place_of(figure.place, done).map(|place| format!(" ({place})")).unwrap_or_default();
    let text = format!("{name}{place}: {}", measured(figure.number, &figure.unit));
    let line = ui.add(Label::new(text).wrap());
    let help = if figure.number.error.is_some() {
        "After ± stands one standard deviation."
    } else {
        "The step gives no error for it."
    };
    Tip::new(name).text(help).show(line);
}

fn limit_text(limit: &LimitOwned, done: &Done) -> String {
    let name = sw_panels::shown_name(&limit.name);
    let place = place_of(limit.place, done).map(|place| format!(" ({place})")).unwrap_or_default();
    let most = measured(Measure { value: limit.at_most, error: None }, &limit.unit);
    let percent = f64::from(limit.confidence.get()) / 10_000.0;
    format!("{name}{place}: at most {most} ({percent} %)")
}

fn band_text(band: &BandOwned, at: usize, units: &Units<'_>) -> String {
    let (across, up) = (units.of(band.across), units.of(band.of));
    let area = [up, across].into_iter().filter(|unit| !unit.is_empty()).collect::<Vec<_>>().join("·");
    let name = band_name(band, at);
    let place = measured(band.place, across);
    let width = measured(band.width, across);
    format!(
        "{name}: at {place}, width {width}, height {}, area {}",
        measured(band.height, up),
        measured(band.area, &area)
    )
}

fn mark_text(mark: &MarkOwned, units: &Units<'_>) -> String {
    let unit = units.of(mark.across);
    let at = |value| measured(Measure { value, error: None }, unit);
    let mut text = sw_panels::shown_name(&mark.name);
    let written = match mark.at {
        MarkAt::Point(place) => write!(text, ": at {}", at(place)),
        MarkAt::Region(region) => write!(text, ": {} to {}", at(region.from), at(region.to)),
        MarkAt::Unknown(_) => write!(text, ": of a kind that a newer version of the app shows"),
    };
    debug_assert!(written.is_ok(), "a text takes what is written to it");
    text
}
