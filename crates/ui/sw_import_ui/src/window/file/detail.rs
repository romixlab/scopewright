//! One part of the file: its columns, its conditions and its first rows, or the axes of a grid.

use super::super::controls::{cell, row_height};
use super::holds::{GRID_OFF, Holds};
use super::notes;
use super::parts_ui::place_name;
use super::words::{counted, in_unit, length, number, sentence};
use core::ops::Range;
use egui::{Label, RichText, ScrollArea, Ui};
use eventfull_dataset::{Cell, HeldTable, TableSource as _};
use eventfull_reader_api::{AxisOwned, AxisPlacesOwned, PartOwned, PartShapeOwned, QuantityOwned};
use eventfull_table_api::{ColumnOwned, ConditionOwned, ConditionValueOwned, KindOwned, Place, Role, Stored};
use sw_api_types::SessionTime;
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};
use ww_si::Nanos;

/// How many rows of a list are in view at once.
const LIST_IN_VIEW: usize = 6;
/// How many of the first rows are in view at once.
const ROWS_IN_VIEW: usize = 8;
/// The most columns the first rows show. The list above them has all.
const COLUMNS_SHOWN_MAX: usize = 64;
/// Widths of the cells of a list, in points; a longer text is cut, and its tooltip has it whole.
const NAME_WIDTH: f32 = 230.0;
const UNIT_WIDTH: f32 = 80.0;
const KIND_WIDTH: f32 = 150.0;
const VALUE_WIDTH: f32 = 420.0;
/// Width of a cell of the first rows, in points.
const CELL_WIDTH: f32 = 110.0;

/// Draws the part that is shown.
pub(super) fn show(ui: &mut Ui, holds: &Holds) {
    let at = holds.shown;
    let Some(part) = holds.parts().get(at) else {
        return;
    };
    let space = Tokens::of_ui(ui).space;
    let place = place_name(part, at);
    let name = sw_panels::shown_name(&part.name);
    let named = if name.is_empty() {
        "without a name".to_owned()
    } else {
        format!("\"{name}\"")
    };
    let heading = ui.strong(format!("In {place}, {named}"));
    Tip::new(place).value(name).text("What the reader found, before anything is taken in").show(heading);
    let found = &holds.looked.found;
    notes::show(ui, ("part", at), &found.notes, |place| table_of(place) == Some(at), |place| of_column(part, place));
    match &part.shape {
        PartShapeOwned::Table { columns, .. } => {
            columns_ui(ui, holds, at, columns);
            ui.add_space(space.s);
            conditions_ui(ui, &part.conditions);
            ui.add_space(space.s);
            match holds.looked.first.get(at) {
                Some(Some(table)) => rows_ui(ui, table),
                _ => {
                    hint(ui, "The reader gave no first rows of it.");
                }
            }
        }
        PartShapeOwned::Grid { axes, cells } => {
            notice(ui, Tone::Warn, format!("{GRID_OFF}."));
            grid_ui(ui, axes, cells);
            conditions_ui(ui, &part.conditions);
        }
        PartShapeOwned::Unknown(_) => {
            notice(ui, Tone::Warn, "This version does not know this kind of part. A newer one may.");
            conditions_ui(ui, &part.conditions);
        }
    }
}

/// The part a note is about.
pub(super) fn table_of(place: Place) -> Option<usize> {
    match place {
        Place::Table(table) => Some(usize::from(table)),
        Place::Column(at) => Some(usize::from(at.table)),
        Place::All | Place::Band(_) | Place::Unknown(_) => None,
    }
}

/// What a note about a column of `part` begins with.
fn of_column(part: &PartOwned, place: Place) -> Option<String> {
    let Place::Column(at) = place else {
        return None;
    };
    let PartShapeOwned::Table { columns, .. } = &part.shape else {
        return None;
    };
    let name = columns.get(usize::from(at.column)).map(|column| sw_panels::shown_name(&column.name));
    let number = u32::from(at.column).saturating_add(1);
    Some(name.map_or_else(|| format!("Column {number}"), |name| format!("Column {number}, \"{name}\"")))
}

/// A cell with `text`, cut to its width.
fn text_cell(ui: &mut Ui, width: f32, text: &str, about: &str) {
    cell(ui, width, |ui| {
        let label = ui.add(Label::new(text).truncate());
        Tip::new(text).text(about).show(label);
    });
}

/// A list of `count` lines, each drawn when it is in view.
fn list(ui: &mut Ui, id: &'static str, count: usize, mut line: impl FnMut(&mut Ui, usize)) {
    let height = row_height(ui);
    let gap = Tokens::of_ui(ui).space.xs;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        let area = ScrollArea::vertical().id_salt(id).max_height((height + gap) * LIST_IN_VIEW as f32);
        area.show_rows(ui, height, count, |ui, seen: Range<usize>| {
            for at in seen {
                ui.horizontal(|ui| line(ui, at));
            }
        });
    });
}

fn columns_ui(ui: &mut Ui, holds: &Holds, table: usize, columns: &[ColumnOwned]) {
    let caption = hint(ui, format!("{}: name, unit, kind and role", counted(length(columns), "column")));
    Tip::new("Columns")
        .text("As the reader found them. They can be changed once the table is in the project")
        .show(caption);
    list(ui, "sw_import_ui.file_columns", columns.len(), |ui, at| {
        let Some(column) = columns.get(at) else {
            return;
        };
        text_cell(ui, NAME_WIDTH, &named(&column.name, at), "The name of the column");
        let unit = sw_panels::shown_name(&column.unit);
        let unit = if unit.is_empty() { "no unit" } else { unit.as_str() };
        text_cell(ui, UNIT_WIDTH, unit, "The unit of its numbers");
        text_cell(ui, KIND_WIDTH, &kind(&column.kind), "What its cells are, and how the file stores them");
        let (role, about) = role(column.role, columns);
        text_cell(ui, KIND_WIDTH, &role, about);
        let is_here = |place: Place| matches!(place, Place::Column(of) if usize::from(of.table) == table && usize::from(of.column) == at);
        if let Some(note) = holds.looked.found.notes.iter().find(|note| is_here(note.place)) {
            let (level, tone) = notes::level(note.level);
            ui.badge(level, tone, sentence(&note.text));
        }
    });
}

/// `name` as it is shown, or the place of what has none.
fn named(name: &str, at: usize) -> String {
    let shown = sentence(name);
    if shown.is_empty() {
        format!("column {}", at.saturating_add(1))
    } else {
        shown
    }
}

fn kind(kind: &KindOwned) -> String {
    match kind {
        KindOwned::Number { stored: how } => format!("number, {}", stored(*how)),
        KindOwned::Date => "date".to_owned(),
        KindOwned::Text => "text".to_owned(),
        KindOwned::Choice { choices } => format!("one of {}", counted(length(choices), "text")),
        KindOwned::Unknown(_) => "of an unknown kind".to_owned(),
    }
}

const fn stored(stored: Stored) -> &'static str {
    match stored {
        Stored::I8 => "8 bits, signed",
        Stored::U8 => "8 bits",
        Stored::I16 => "16 bits, signed",
        Stored::U16 => "16 bits",
        Stored::I32 => "32 bits, signed",
        Stored::U32 => "32 bits",
        Stored::I64 => "64 bits, signed",
        Stored::U64 => "64 bits",
        Stored::F32 => "32-bit float",
        Stored::F64 => "64-bit float",
        Stored::Unknown(_) => "stored in an unknown way",
    }
}

/// What a column is for: in short, and what that means.
fn role(role: Role, columns: &[ColumnOwned]) -> (String, &'static str) {
    match role {
        Role::Independent => ("Was set".to_owned(), "It was set or runs by itself: the x of a plot"),
        Role::Measured => ("Measured".to_owned(), "It was measured: the y of a plot"),
        Role::ErrorOf(of) => {
            let at = usize::from(of);
            let of = columns
                .get(at)
                .map_or_else(|| format!("column {}", at.saturating_add(1)), |column| named(&column.name, at));
            (format!("Error of {of}"), "How far the values of the other column may be off")
        }
        Role::Label => ("Names the row".to_owned(), "A text that tells the rows apart"),
        Role::Unknown(_) => ("Unknown".to_owned(), "This version does not know this role"),
    }
}

fn conditions_ui(ui: &mut Ui, conditions: &[ConditionOwned]) {
    if conditions.is_empty() {
        hint(ui, "The file names no conditions for it.");
        return;
    }
    let caption = hint(ui, format!("{} from the file", counted(length(conditions), "condition")));
    Tip::new("Conditions")
        .text("What held for the whole of it. They are kept with the table")
        .show(caption);
    list(ui, "sw_import_ui.file_conditions", conditions.len(), |ui, at| {
        let Some(condition) = conditions.get(at) else {
            return;
        };
        text_cell(ui, NAME_WIDTH, &sentence(&condition.name), "The name of the condition");
        let value = match &condition.value {
            ConditionValueOwned::Number { value, unit } => in_unit(&number(*value), unit),
            ConditionValueOwned::Text(text) => sentence(text),
            ConditionValueOwned::Unknown(_) => "a value this version does not know".to_owned(),
        };
        text_cell(ui, VALUE_WIDTH, &value, "Its value, as the file has it");
    });
}

fn rows_ui(ui: &mut Ui, table: &HeldTable) {
    let rows = usize::try_from(table.row_count().get()).unwrap_or(usize::MAX);
    match rows {
        0 => {
            hint(ui, "It has no rows.");
            return;
        }
        1 => hint(ui, "The first row"),
        _ => hint(ui, format!("The first {rows} rows")),
    };
    let columns = table.columns();
    if columns.len() > COLUMNS_SHOWN_MAX {
        let all = columns.len();
        hint(
            ui,
            format!("The rows show the first {COLUMNS_SHOWN_MAX} columns only. The list above has all {all}."),
        );
    }
    let places: Vec<_> = columns.places().into_iter().take(COLUMNS_SHOWN_MAX).collect();
    let height = row_height(ui);
    let gap = Tokens::of_ui(ui).space.xs;
    ScrollArea::horizontal().id_salt("sw_import_ui.file_across").show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = gap;
        ui.horizontal(|ui| {
            for column in columns.iter().take(COLUMNS_SHOWN_MAX) {
                let title = in_unit(&sentence(&column.name), column.unit.symbol());
                cell(ui, CELL_WIDTH, |ui| {
                    let label = ui.add(Label::new(RichText::new(title.as_str()).strong()).truncate());
                    Tip::new(title).text("The column, with its unit").show(label);
                });
            }
        });
        let area = ScrollArea::vertical()
            .id_salt("sw_import_ui.file_rows")
            .max_height((height + gap) * ROWS_IN_VIEW as f32);
        area.show_rows(ui, height, rows, |ui, seen| {
            for row in seen {
                ui.horizontal(|ui| {
                    for place in &places {
                        let value = table.cells(*place).ok().and_then(|cells| cells.get(row));
                        value_cell(ui, value.unwrap_or(Cell::Missing));
                    }
                });
            }
        });
    });
}

fn value_cell(ui: &mut Ui, value: Cell<'_>) {
    let (text, about) = match value {
        Cell::Missing => ("missing".to_owned(), "Nothing was measured or written here"),
        Cell::Number(value) => (number(value), "A number in the unit of its column"),
        Cell::Date(date) => (sw_panels::clock::date_text(SessionTime::new(Nanos::new(0)), date.get()), "A date and time in UTC"),
        Cell::Time(_) => ("a time".to_owned(), "A moment of a clock, which is known once the table is in the project"),
        Cell::Text(text) => (sentence(text), "A text, as the file has it"),
    };
    let written = RichText::new(text.as_str()).monospace();
    let written = if value == Cell::Missing { written.weak() } else { written };
    cell(ui, CELL_WIDTH, |ui| {
        let label = ui.add(Label::new(written).truncate());
        Tip::new(text).text(about).show(label);
    });
}

fn grid_ui(ui: &mut Ui, axes: &[AxisOwned], cells: &QuantityOwned) {
    hint(
        ui,
        if axes.len() == 1 {
            "1 axis".to_owned()
        } else {
            format!("{} axes", axes.len())
        },
    );
    list(ui, "sw_import_ui.file_axes", axes.len(), |ui, at| {
        let Some(axis) = axes.get(at) else {
            return;
        };
        let name = sw_panels::shown_name(&axis.name);
        let name = if name.is_empty() {
            format!("axis {}", at.saturating_add(1))
        } else {
            name
        };
        text_cell(ui, NAME_WIDTH, &name, "The name of the axis");
        text_cell(ui, VALUE_WIDTH, &places(axis), "The places it has");
    });
    let name = sw_panels::shown_name(&cells.name);
    let complex = if cells.complex { ", each a complex number" } else { "" };
    hint(ui, format!("Its cells: {}, {}{complex}", in_unit(&name, &cells.unit), stored(cells.stored)));
}

fn places(axis: &AxisOwned) -> String {
    match &axis.places {
        AxisPlacesOwned::Regular { first, step, count } => {
            let (first, step) = (in_unit(&number(*first), &axis.unit), in_unit(&number(*step), &axis.unit));
            format!("{} from {first} in steps of {step}", counted(u64::from(*count), "place"))
        }
        AxisPlacesOwned::Listed(listed) => match (listed.first(), listed.last()) {
            (Some(first), Some(last)) => {
                let (first, last) = (in_unit(&number(*first), &axis.unit), in_unit(&number(*last), &axis.unit));
                format!("{} from {first} to {last}", counted(length(listed), "place"))
            }
            _ => "no places".to_owned(),
        },
        AxisPlacesOwned::Unknown(_) => "places this version does not know".to_owned(),
    }
}
