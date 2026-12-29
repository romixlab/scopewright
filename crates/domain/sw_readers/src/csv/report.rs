//! What only the rows could show: the cells that do not fit, rows of another length, bytes that are no text.

use super::found::{TABLE, place};
use super::plan::Plan;
use eventfull_reader_module::api::{LeftOutOwned, RestOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place};
use sw_import_csv::{DateForm, Kind, RefusedCell, Report};

/// What is told at the end of the text.
pub(super) fn rest(report: &Report, plan: &Plan) -> RestOwned {
    let mut notes = notes_of_cells(report, plan);
    notes.extend(notes_of_text(report, plan));
    let long = report.long.get();
    let left_out = (long > 0).then(|| LeftOutOwned {
        text: format!("What is past the last column of {}.", count(long, "row", "rows")),
        at: None,
    });
    RestOwned {
        notes,
        left_out: left_out.into_iter().collect(),
        ..RestOwned::default()
    }
}

fn notes_of_cells(report: &Report, plan: &Plan) -> Vec<NoteOwned> {
    let (missing, refused, short) = (report.missing.get(), report.refused.get(), report.short.get());
    let mut notes = Vec::new();
    if missing > 0 {
        let cells = count(missing, "cell has", "cells have");
        notes.push(told(format!("{cells} no value: empty, marked as none, or past the end of a short row.")));
    }
    if short > 0 {
        let rows = count(short, "row has", "rows have");
        let columns = count(plan.choices.columns.len() as u64, "column", "columns");
        notes.push(told(format!("{rows} fewer cells than the file has columns, {columns}.")));
    }
    if refused > 0 {
        let cells = count(refused, "cell does", "cells do");
        let named = report.first_refused.len() as u64;
        let first = if named < refused {
            format!(" The first {named} of them follow.")
        } else {
            String::new()
        };
        notes.push(doubtful(TABLE, format!("{cells} not fit what the column holds, and no value stands there.{first}")));
        notes.extend(report.first_refused.iter().map(|cell| not_fitting(cell, plan)));
    }
    notes
}

fn notes_of_text(report: &Report, plan: &Plan) -> Vec<NoteOwned> {
    let mut notes = Vec::new();
    let without_zone = report.without_zone.get();
    if without_zone > 0 {
        let dates = count(without_zone, "date names", "dates name");
        notes.push(match plan.choices.utc_offset {
            Some(ahead) => told(format!("{dates} no zone. The clock is taken to be {} min ahead of UTC.", ahead.value)),
            None => doubtful(
                TABLE,
                format!("{dates} no zone, so the time is taken for UTC. Set how far the clock is ahead of UTC where it is not."),
            ),
        });
    }
    let not_text = report.not_text.get();
    if not_text > 0 {
        let bytes = count(not_text, "byte is", "bytes are");
        let first = report.first_not_text.map_or_else(String::new, |line| format!(", the first in line {}", line.get()));
        let encoding = plan.choices.dialect.encoding;
        notes.push(doubtful(
            TABLE,
            format!("{bytes} no {encoding} text{first}. In a text \u{fffd} stands in their place."),
        ));
    }
    notes
}

/// `Line 7: "see note" is no number.`
fn not_fitting(cell: &RefusedCell, plan: &Plan) -> NoteOwned {
    let column = usize::try_from(cell.column.get()).ok().and_then(|at| plan.choices.columns.get(at));
    let what = match column.map(|column| column.kind) {
        Some(Kind::Date(DateForm::Iso)) => "date with the year first",
        Some(Kind::Date(DateForm::DayFirst)) => "date with the day first",
        Some(Kind::Date(DateForm::MonthFirst)) => "date with the month first",
        Some(Kind::Date(DateForm::UnixSeconds)) => "number of seconds since 1970",
        Some(Kind::Date(DateForm::UnixMillis)) => "number of milliseconds since 1970",
        Some(Kind::Number | Kind::Text) | None => "number",
    };
    let text = format!("Line {}: {:?} is no {what}.", cell.line.get(), cell.text);
    doubtful(place(plan, cell.column).unwrap_or(TABLE), text)
}

fn told(text: String) -> NoteOwned {
    NoteOwned { level: NoteLevel::Told, place: TABLE, text }
}

fn doubtful(place: Place, text: String) -> NoteOwned {
    NoteOwned { level: NoteLevel::Doubtful, place, text }
}

/// `1 row has`, `3 rows have`.
fn count(number: u64, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}
