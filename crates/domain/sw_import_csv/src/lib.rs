//! CSV and other separated text into columns of numbers, dates and text (FILE-1, DATA-6).
//!
//! It opens no file and starts no thread: bytes come in, in pieces of any size, and blocks of columns go out. So the
//! import runs in a process of its own, on Linux without files, and a window previews what it already holds.
//!
//! ```
//! # fn main() -> Result<(), sw_import_csv::CsvError> {
//! use sw_import_csv::{Cells, Kind, Reader, Role, Sample, guess, preview};
//!
//! let file = b"# bench 3\nIout (A),Vout (V),note\n0.5,5.01,\n1.0,n/a,warm\n1.5,4.98,\n";
//! let sample = Sample { bytes: file, whole: true };
//! let mut guessed = guess(sample)?;
//! let columns = &guessed.choices.columns;
//! assert_eq!((columns[0].name.as_str(), columns[0].unit.as_str(), columns[0].role.clone()), ("Iout", "A", Role::Independent));
//! assert_eq!(guessed.why.separator.text, "3 cells in each of 4 lines");
//!
//! // a person corrects a choice, sees the rows again, and the whole file is read
//! guessed.choices.columns[2].kind = Kind::Text;
//! assert_eq!(preview(sample, &guessed.choices)?.rows[1].cells[1].text, "n/a");
//! let mut reader = Reader::new(guessed.choices)?;
//! let mut amperes = Vec::new();
//! for piece in file.chunks(20) {
//!     reader.read(piece, |block| {
//!         if let Some(Cells::Numbers(numbers)) = block.columns.first() {
//!             amperes.extend(numbers);
//!         }
//!     })?;
//! }
//! let (_, report) = reader.finish()?; // the last row, where no line end follows it
//! assert_eq!((amperes, report.rows.get(), report.missing.get()), (vec![0.5, 1.0, 1.5], 3, 3));
//! # Ok(())
//! # }
//! ```

mod choices;
mod clean;
mod date;
mod encoding;
mod error;
mod guess;
mod number;
mod preview;
mod read;
mod split;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_capture as _;
use sw_items as _;

pub use choices::{
    COLUMNS_MAX, ChoicePart, Choices, ColumnChoice, Contradiction, DateForm, Decimal, Dialect, Encoding, Kind, Layout, LineNumber,
    NAME_BYTES_MAX, Quote, Role, Separator, UNIT_BYTES_MAX, UtcOffset,
};
pub use clean::clean_names;
pub use error::CsvError;
pub use guess::{
    ColumnWhy, Given, Guessed, Part, Reason, SAMPLE_BYTES_MAX, SAMPLE_LINES_MAX, Sample, Sureness, TimeColumn, Why, guess, guess_columns,
    guess_with,
};
pub use preview::{PREVIEW_ROWS_MAX, Preview, PreviewCell, PreviewRow, preview};
pub use read::{
    BLOCK_CELLS_MAX, Block, CellCount, Cells, ColumnIndex, FileCell, FileColumn, REFUSED_KEPT_MAX, Reader, RefusedCell, Report, RowCount,
    RowIndex,
};
pub use split::LINE_BYTES_MAX;
