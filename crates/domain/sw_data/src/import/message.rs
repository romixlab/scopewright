//! What the app and the process of an import say to each other, one [frame](sw_link::frame) each.
//!
//! The process reads a whole request before it answers, and the app takes every answer before it asks again:
//! [Request::Preview] gives [Answer::Previewed]; [Request::Start] gives [Answer::Ready]; [Request::Piece] gives any
//! number of [Answer::Block], then [Answer::Took]; [Request::End] gives one block at most, then [Answer::Whole].
//! [Answer::Failed] and [Answer::Refused] may stand in the place of any answer, and end it all.

use sw_data_api::{CsvChoices, CsvChoicesOwned, CsvEncoding, ImportPreview, ImportPreviewOwned, WallTime};
use sw_import_csv::{BLOCK_CELLS_MAX, REFUSED_KEPT_MAX, RowCount, SAMPLE_BYTES_MAX};
use sw_link::REASON_MAX;
use ww_api::prelude::*;
use ww_si::units::{Item, Line, Row};
use ww_si::{Bytes, Count, Index};

/// The version of these messages. Both sides come from one build; another number is a worker of another version.
pub const VERSION: u32 = 1;
/// Most bytes of the text in one message.
pub const PIECE_MAX: usize = 1 << 18;
/// Longest text of one cell, in bytes. A line has 1 MiB at most, and UTF-8 takes up to three bytes for one.
pub(crate) const CELL_TEXT_MAX: usize = 4 << 20;
/// Longest text of a refused cell, in bytes: 40 characters.
pub(crate) const REFUSED_TEXT_MAX: usize = 160;
/// Longest text of choices that contradict each other, in bytes: it may quote two names.
pub(crate) const CHOICES_WHY_MAX: usize = 4_096;

/// What the app says to the process of an import.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Request<'i> {
    /// How does this text read as a table?
    Preview {
        /// [VERSION] of the app.
        contract: u32,
        /// The first bytes of the text.
        bytes: MaxLen<RefVec<'i, u8>, SAMPLE_BYTES_MAX>,
        /// Whether they are all of it.
        is_whole: bool,
        /// How to read it; a guess without. Without columns, these are guessed under the rest.
        choices: Option<CsvChoices<'i>>,
    },
    /// Read a text so; its bytes follow.
    Start {
        /// [VERSION] of the app.
        contract: u32,
        /// How.
        choices: CsvChoices<'i>,
    },
    /// The next bytes of the text; they may end anywhere.
    Piece {
        /// Them.
        bytes: MaxLen<RefVec<'i, u8>, PIECE_MAX>,
    },
    /// The text is over.
    End,
}

/// What the process of an import says to the app.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Answer<'i> {
    /// It waits for the first piece.
    Ready,
    /// It does not do what was asked.
    Refused {
        /// Why.
        reason: MaxLen<&'i str, REASON_MAX>,
    },
    /// How the text reads.
    Previewed {
        /// It.
        preview: ImportPreview<'i>,
    },
    /// The next rows of the table.
    Block {
        /// Their cells.
        cells: Cells<'i>,
    },
    /// All rows that the pieces so far complete were given.
    Took {
        /// The bytes of all pieces so far.
        total: Bytes<u64>,
    },
    /// All rows were given; the last answer.
    Whole {
        /// What was read, and what of it is not in the table.
        report: Outcome<'i>,
    },
    /// The text cannot be read; the last answer.
    Failed {
        /// Why.
        why: Failure<'i>,
    },
}

/// Rows of the table. The cells of a kind stand column after column, each with a cell per row; which column is of
/// which kind both sides know from the choices.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Cells<'i> {
    /// The first row, 0 the first of the table.
    pub first: Index<Row, u64>,
    /// How many rows.
    pub rows: Count<Row, u32>,
    /// The columns of numbers; NaN is a missing one.
    pub numbers: MaxLen<RefVec<'i, f64>, BLOCK_CELLS_MAX>,
    /// The columns of dates; `None` is a missing one.
    pub dates: MaxLen<RefVec<'i, Option<WallTime>>, BLOCK_CELLS_MAX>,
    /// The columns of text; an empty one is missing.
    pub texts: MaxLen<RefVec<'i, MaxLen<&'i str, CELL_TEXT_MAX>>, BLOCK_CELLS_MAX>,
}

/// [Report](sw_import_csv::Report) on its way. Its lines count from 0, as all lines between app and process.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Outcome<'i> {
    /// The rows of the table.
    pub rows: Count<Row, u64>,
    /// The cells without a value.
    pub missing: Count<Item, u64>,
    /// The cells that did not fit their column.
    pub refused: Count<Item, u64>,
    /// The first of these.
    pub first_refused: MaxLen<RefVec<'i, RefusedAt<'i>>, REFUSED_KEPT_MAX>,
    /// The rows with too few cells.
    pub short: Count<Row, u64>,
    /// The rows with too many.
    pub long: Count<Row, u64>,
    /// The dates that name no zone.
    pub without_zone: Count<Item, u64>,
    /// The bytes that are no text.
    pub not_text: Bytes<u64>,
    /// The line of the first of them.
    pub first_not_text: Option<Index<Line, u64>>,
}

/// A cell that did not fit its column.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct RefusedAt<'i> {
    /// The line its row begins at, 0 the first.
    pub line: Index<Line, u64>,
    /// Its column in the choices, 0 the first.
    pub column: Index<Item, u32>,
    /// How its text begins.
    pub text: MaxLen<&'i str, REFUSED_TEXT_MAX>,
}

/// [CsvError](sw_import_csv::CsvError) on its way: the app makes the words, not the process.
// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Failure<'i> {
    /// There is no line with a value.
    Empty,
    /// The first row is longer than the bytes looked at.
    SampleShort,
    /// It is no text.
    NotText {
        /// The first line that is none, 0 the first.
        line: Index<Line, u64>,
        /// The encoding that fits best.
        encoding: CsvEncoding,
    },
    /// A line is too long.
    LineTooLong {
        /// Which, 0 the first.
        line: Index<Line, u64>,
    },
    /// A line has too many cells.
    TooManyColumns {
        /// Which, 0 the first.
        line: Index<Line, u64>,
    },
    /// The text ends inside a quote.
    OpenQuote {
        /// The line of its row, 0 the first.
        line: Index<Line, u64>,
    },
    /// The choices contradict each other.
    Choices {
        /// How.
        why: MaxLen<&'i str, CHOICES_WHY_MAX>,
    },
}

/// The start of `text` that a message of `MAX` bytes holds.
pub(crate) fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let kept = text.get(..text.floor_char_boundary(MAX)).unwrap_or_default();
    MaxLen::new_unchecked(kept.to_owned())
}

/// The size of so many bytes in memory.
pub(crate) fn size(bytes: usize) -> Bytes<u64> {
    Bytes::new(u64::try_from(bytes).unwrap_or(u64::MAX))
}

/// So many rows in memory.
pub(crate) fn rows(len: usize) -> RowCount {
    RowCount::new(u64::try_from(len).unwrap_or(u64::MAX))
}
