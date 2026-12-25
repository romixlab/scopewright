//! The first rows under the choices made so far.

use exact_units::Bytes;

use crate::guess::Sampled;
use crate::read::{Read, is_row, read_cell};
use crate::{Choices, CsvError, LineNumber, Sample};

/// The most rows a preview has.
pub const PREVIEW_ROWS_MAX: usize = 50;

/// The first rows of a file as the choices read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// The rows, at most [PREVIEW_ROWS_MAX].
    pub rows: Vec<PreviewRow>,
    /// The bytes of the sample that are no text in the encoding chosen. U+FFFD stands in their place.
    pub not_text: Bytes<u64>,
}

/// A row of a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    /// The line it begins at.
    pub line: LineNumber,
    /// A cell per column of the file, kept or not, from the left.
    pub cells: Vec<PreviewCell>,
}

/// A cell of a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewCell {
    /// Its text as it is written; empty past the end of a short line.
    pub text: String,
    /// Whether it does not fit its column, and would be missing in the table.
    pub refused: bool,
}

/// The first rows of `sample` read as `choices` say: a window shows it again after each correction.
///
/// An error where the choices contradict each other ([Choices::check]), and where the sample can't be read. A row the
/// sample cuts off is not shown.
pub fn preview(sample: Sample<'_>, choices: &Choices) -> Result<Preview, CsvError> {
    choices.check()?;
    let Sampled { records, not_text, .. } = sample.split(choices.dialect)?;
    let rows = records
        .into_iter()
        .filter(|record| is_row(choices, record.line))
        .take(PREVIEW_ROWS_MAX)
        .map(|record| {
            let texts = record.cells.into_iter().chain(std::iter::repeat_with(String::new));
            let cells = choices.columns.iter().zip(texts).map(|(column, text)| {
                let refused = matches!(read_cell(&text, column.kind, &choices.dialect, choices.utc_offset), Read::Refused);
                PreviewCell { text, refused }
            });
            PreviewRow { line: record.line, cells: cells.collect() }
        });
    Ok(Preview { rows: rows.collect(), not_text })
}
