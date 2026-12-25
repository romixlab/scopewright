//! The picked rows as text with tabs, which a spreadsheet pastes as cells.

use super::form::{full_title, whole, whole_shown};
use super::pick;
use crate::open::OpenTable;
use crate::picked::Picked;
use crate::reading::{Reader, Reading};
use egui::Context;
use eventfull_dataset::{Cell, CellCount, ColumnIndex, RowCount, RowSet, TableSource};
use std::sync::Arc;

/// The most cells one copy takes.
const COPY_CELLS_MAX: CellCount = CellCount::new(1 << 20);
/// The most bytes of text one copy makes.
const COPY_BYTES_MAX: usize = 64 << 20;
/// What a spreadsheet may take for the start of a formula, and the mark itself, so that a mark of the text is kept.
const FORMULA_STARTS: [char; 5] = ['=', '+', '-', '@', FORMULA_MARK];
/// The mark that makes a spreadsheet take what follows as text.
const FORMULA_MARK: char = '\'';

/// Copies rows to the clipboard, off the frame.
pub(super) struct Copying {
    reading: Reading<(String, RowCount)>,
    /// What came of the last one, in words.
    said: Option<Result<String, String>>,
}

impl Copying {
    pub(super) fn new(reader: Reader) -> Self {
        Self { reading: Reading::new(reader), said: None }
    }

    /// Copies the rows `picked` of `table`: a line of names and units, then a line per row with the cells of `columns`.
    ///
    /// Numbers have all their digits, a missing cell is empty, and a text that begins with `=`, `+`, `-` or `@` gets a
    /// `'` before it, so that a spreadsheet does not run it. More than [COPY_CELLS_MAX] cells are refused, never cut.
    pub(super) fn ask(&mut self, table: &OpenTable, columns: Vec<ColumnIndex>, picked: &Picked) {
        let rows = pick::count(picked);
        let cells = rows.get().saturating_mul(columns.len() as u64);
        if cells > COPY_CELLS_MAX.get() {
            let rows_max = COPY_CELLS_MAX.get() / (columns.len() as u64).max(1);
            self.said = Some(Err(format!("Not copied: {rows_max} rows of these columns can be copied at once.")));
            return;
        }
        let mut set = RowSet::new();
        picked.rows().iter().for_each(|stretch| set.insert(stretch.clone()));
        let source = Arc::clone(&table.source);
        self.said = None;
        self.reading.ask(move || text(&*source, &columns, &set).map(|text| (text, rows)));
    }

    /// Puts what was read into the clipboard. Never waits.
    pub(super) fn poll(&mut self, ctx: &Context) {
        let Some(answer) = self.reading.poll() else {
            return;
        };
        self.said = Some(match answer {
            Ok((text, rows)) => {
                ctx.copy_text(text);
                Ok(format!("Copied {}.", super::foot::rows_words(rows)))
            }
            Err(why) => Err(format!("Not copied: {}", whole_shown(Cell::Text(&why)))),
        });
    }

    /// What came of the last copy; an error for one that failed.
    pub(super) fn said(&self) -> Option<&Result<String, String>> {
        self.said.as_ref()
    }
}

/// The rows `rows` of `columns` as lines with tabs, the heads first.
fn text(source: &dyn TableSource, columns: &[ColumnIndex], rows: &RowSet) -> Result<String, String> {
    let page = source.picked(columns, rows).map_err(|error| error.to_string())?;
    let mut text = String::new();
    let heads = columns.iter().filter_map(|&column| source.columns().get(column).ok());
    line(&mut text, heads.map(|column| as_text(&full_title(column))));
    for at in 0..page.len() {
        line(&mut text, columns.iter().map(|&column| cell(page.cell(column, at).unwrap_or(Cell::Missing))));
        if text.len() > COPY_BYTES_MAX {
            return Err(format!("the text is longer than {} MiB; pick fewer rows.", COPY_BYTES_MAX >> 20));
        }
    }
    Ok(text)
}

/// Adds a line of `cells` to `text`.
fn line(text: &mut String, cells: impl Iterator<Item = String>) {
    for (at, cell) in cells.enumerate() {
        if at > 0 {
            text.push('\t');
        }
        text.push_str(&cell);
    }
    text.push('\n');
}

/// What a copy has of `cell`. A number stays one, a negative one too: no stranger chose its characters.
fn cell(cell: Cell<'_>) -> String {
    match cell {
        Cell::Missing => String::new(),
        Cell::Text(text) => as_text(text),
        other => whole(other),
    }
}

/// `text` on one line and in one cell, never the start of a formula.
fn as_text(text: &str) -> String {
    let mut safe: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    // Some spreadsheets pass over spaces before they look for a formula.
    if safe.trim_start().starts_with(FORMULA_STARTS) {
        safe.insert(0, FORMULA_MARK);
    }
    // A quote at the start would take the cells after it into this one.
    if safe.starts_with('"') {
        return format!("\"{}\"", safe.replace('"', "\"\""));
    }
    safe
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::{Column, Columns, MemoryTable, RowIndex};

    #[test]
    fn a_formula_stays_a_text() {
        for text in ["=1+1", "+1", "-1", "@SUM(A1)", " =1", "\t=1", "'=1"] {
            assert!(as_text(text).starts_with('\''), "{text}");
        }
        assert_eq!(as_text("B3"), "B3");
        assert_eq!(as_text("a\tb\nc"), "a b c", "one cell and one line");
        assert_eq!(as_text("\"open"), "\"\"\"open\"", "it ends in its own cell");
    }

    #[test]
    fn the_heads_come_first_and_a_number_keeps_its_sign() {
        let columns = Columns::new(vec![Column::label("board"), Column::number("gain", "dB")]).expect("two columns");
        let mut table = MemoryTable::growing(columns).expect("a table");
        table.push(&[Cell::Text("=B1"), Cell::Number(-3.25)]).expect("a row");
        table.push(&[Cell::Text("B2"), Cell::Number(1.0)]).expect("a row");
        table.push(&[Cell::Missing, Cell::Missing]).expect("a row");
        let mut rows = RowSet::new();
        rows.insert(RowIndex::new(0)..RowIndex::new(1));
        rows.insert(RowIndex::new(2)..RowIndex::new(3));
        let text = text(&table, &table.columns().places(), &rows).expect("it reads");
        assert_eq!(text, "board\tgain (dB)\n'=B1\t-3.25\n\t\n");
    }
}
