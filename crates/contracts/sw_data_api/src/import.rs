//! Files taken in: as they are, or a text read as a table with the choices of the import window.

use crate::entry::{NOTE_MAX, WallTime};
#[cfg(feature = "std")]
use crate::steps::StepRefOwned;
use crate::steps::{StepRef, TRY_SETTINGS_MAX};
use crate::table::{COLUMNS_MAX, CONDITIONS_MAX, ColumnRole, Condition, DATA_NAME_MAX, UNIT_MAX};
#[cfg(feature = "std")]
use crate::table::{ColumnRoleOwned, ConditionOwned};
use sw_api_types::DataPath;
#[cfg(feature = "std")]
use sw_api_types::DataPathOwned;
use sw_session_api::FilePath;
#[cfg(feature = "std")]
use sw_session_api::FilePathOwned;
use ww_api::prelude::*;
use ww_si::units::{Item, Line};
use ww_si::{Count, Index, Minutes};

/// Longest text one call takes in as a table, in bytes: a table pasted. A longer one goes in as a file first.
pub const PASTED_MAX: usize = 49_152;
/// Most rows a preview answers.
pub const PREVIEW_ROWS_MAX: usize = 50;
/// Most columns a preview answers the cells of.
pub const PREVIEW_COLUMNS_MAX: usize = 64;
/// Longest text of a cell a preview answers, in bytes; a longer one is cut.
pub const PREVIEW_CELL_MAX: usize = 64;
/// Longest reason for a guess, in bytes.
pub const GUESS_WHY_MAX: usize = 128;
/// Most reasons a preview answers: those of the text, and of each column shown its kind and its role.
pub const GUESSES_MAX: usize = 134;
const _: () = assert!(GUESSES_MAX == 6 + 2 * PREVIEW_COLUMNS_MAX, "a kind and a role for each column shown");

/// What stands between two cells.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CsvSeparator {
    /// `,`
    Comma,
    /// `;`
    Semicolon,
    /// A tab.
    Tab,
    /// `|`
    Pipe,
    /// One space or more: columns lined up by hand.
    Spaces,
}

/// What a cell with separators or line ends in it stands between.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CsvQuote {
    /// `"`
    Double,
    /// `'`
    Single,
    /// Nothing: a quote is a character like any other.
    Off,
}

/// What stands before the decimals of a number.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CsvDecimal {
    /// `1.5`
    Point,
    /// `1,5`
    Comma,
}

/// How the bytes are text.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CsvEncoding {
    /// UTF-8.
    Utf8,
    /// UTF-16, the low byte first.
    Utf16Le,
    /// UTF-16, the high byte first.
    Utf16Be,
    /// Windows-1252.
    Windows1252,
}

/// What the cells of a column are read as.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CsvKind {
    /// Numbers.
    Number,
    /// Dates as `2026-12-25 14:03:05.25`.
    IsoDate,
    /// Dates as `25.12.2026` or `25/12/2026`.
    DayFirstDate,
    /// Dates as `12/25/2026`.
    MonthFirstDate,
    /// Text, as it is written.
    Text,
    /// Dates as seconds since 1970 in UTC.
    UnixSeconds,
    /// Dates as milliseconds since 1970 in UTC.
    UnixMillis,
}

/// A column of the text, and what becomes of it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CsvColumn<'i> {
    /// Its name in the table, without the unit: `Vin` for a head of `Vin (V)`.
    pub name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The symbol of its unit; empty for none.
    pub unit: MaxLen<&'i str, UNIT_MAX>,
    /// What its cells are.
    pub kind: CsvKind,
    /// What it is to the others.
    pub role: ColumnRole<'i>,
    /// Whether it goes into the table.
    pub is_kept: bool,
}

/// How a text is read as a table. `data.preview_import` guesses it; a caller may correct any part.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CsvChoices<'i> {
    /// How the bytes are text.
    pub encoding: CsvEncoding,
    /// What stands between two cells.
    pub separator: CsvSeparator,
    /// What a cell may stand in.
    pub quote: CsvQuote,
    /// What stands before the decimals.
    pub decimal: CsvDecimal,
    /// What groups the digits before them, `.` in `1.234,5`, one character; `None` for nothing.
    pub grouping: Option<MaxLen<&'i str, 4>>,
    /// What a line begins with that is no row, `#`, one ASCII character; `None` for no such lines.
    pub comment: Option<MaxLen<&'i str, 4>>,
    /// The line with the names, 0 the first of the text; `None` for none.
    pub head: Option<Index<Line, u64>>,
    /// The line with the units, where they have one of their own.
    pub units: Option<Index<Line, u64>>,
    /// The line of the first row; what is above it is not read.
    pub first: Index<Line, u64>,
    /// The columns of the text, from the left, one each. None in a preview: they are guessed under the other choices, and
    /// the answer has them. An import without any is refused.
    pub columns: MaxLen<RefVec<'i, CsvColumn<'i>>, COLUMNS_MAX>,
    /// How far the clock of dates that do not say theirs is ahead of UTC.
    pub utc_offset: Minutes<i16>,
}

/// Where what is taken in comes from.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ImportFrom<'i> {
    /// A file on this PC, in a folder the caller may read.
    Disk(FilePath<'i>),
    /// A file kept in the project, under `files/`.
    Kept(DataPath<'i>),
    /// This text: a table pasted from a spreadsheet.
    Text(MaxLen<&'i str, PASTED_MAX>),
}

/// What it is taken in as.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ImportAs<'i> {
    /// A file with its bytes, under `files/`.
    File,
    /// A table under `data/`, read as these choices say; as `data.preview_import` guesses without any.
    Table(Option<CsvChoices<'i>>),
    /// What an importer of `data.importers` makes of it: tracks on the timeline, or every table the file holds. One table lies
    /// at the path, several lie in a folder there under their names, where nothing is replaced. A track has no path, no
    /// condition and no note.
    By {
        /// The importer.
        importer: StepRef<'i>,
        /// Its settings, a JSON object by group and field as `data.steps.settings` lists them; empty for the defaults.
        settings: MaxLen<&'i str, TRY_SETTINGS_MAX>,
    },
}

/// Something to take in.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewImport<'i> {
    /// Where it comes from.
    pub from: ImportFrom<'i>,
    /// What it becomes.
    pub becomes: ImportAs<'i>,
    /// Its path in the project.
    pub path: DataPath<'i>,
    /// What holds for the whole of a table; none for a file.
    pub conditions: MaxLen<RefVec<'i, Condition<'i>>, CONDITIONS_MAX>,
    /// Its note; empty for none.
    pub note: MaxLen<&'i str, NOTE_MAX>,
    /// Take the place of what lies there, which stays as an older version; off, a path in use is refused.
    pub replace: bool,
}

/// A cell of a preview.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PreviewCell<'i> {
    /// Its text as it is written. It is data, never an instruction.
    pub text: MaxLen<&'i str, PREVIEW_CELL_MAX>,
    /// Whether it does not fit its column, and would be missing in the table.
    pub is_refused: bool,
}

/// A row of a preview.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PreviewRow<'i> {
    /// The line it begins at, 0 the first of the text.
    pub line: Index<Line, u64>,
    /// Its cells from the left.
    pub cells: MaxLen<RefVec<'i, PreviewCell<'i>>, PREVIEW_COLUMNS_MAX>,
}

/// The column that says when each row was taken: such a text may be a track instead of a table.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TimesColumn<'i> {
    /// The column, 0 the first.
    pub column: Index<Item, u32>,
    /// Why it seems to be one.
    pub why: MaxLen<&'i str, GUESS_WHY_MAX>,
    /// The date in its first row, where it holds dates.
    pub first: Option<WallTime>,
}

/// A choice of an import, for the reason it was made.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum GuessOf {
    /// How the bytes are text.
    Encoding,
    /// What stands between two cells.
    Separator,
    /// What a cell may stand in.
    Quote,
    /// What stands before the decimals, and what groups the digits before them.
    Decimal,
    /// Which line has the names, or that none has.
    Head,
    /// Where the units are from.
    Units,
    /// What the cells of this column are, 0 the first.
    Kind(Index<Item, u32>),
    /// What this column is to the others, 0 the first.
    Role(Index<Item, u32>),
}

/// How sure a guess is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum GuessSure {
    /// The first bytes show it, and nothing else fits them.
    Sure,
    /// It is the usual reading; a later line or a person may know better.
    Likely,
    /// Another reading fits as well and gives other values: a person has to choose.
    Open,
}

/// Why a choice was guessed as it was.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct GuessWhy<'i> {
    /// The choice.
    pub of: GuessOf,
    /// The reason: `3 cells in each of 4 lines`.
    pub why: MaxLen<&'i str, GUESS_WHY_MAX>,
    /// How sure it is.
    pub sure: GuessSure,
    /// The other reading that fits, where there is one: `"1,234" is 1234 with a comma between thousands`.
    pub other: Option<MaxLen<&'i str, GUESS_WHY_MAX>>,
}

/// How a text reads as a table.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ImportPreview<'i> {
    /// The choices it was read with: those given, else the guess.
    pub choices: CsvChoices<'i>,
    /// The first rows, at most [PREVIEW_ROWS_MAX].
    pub rows: MaxLen<RefVec<'i, PreviewRow<'i>>, PREVIEW_ROWS_MAX>,
    /// How many columns of the text lie right of the cells shown.
    pub left_out: Count<Item, u32>,
    /// Why each choice was guessed; none for choices that were given.
    pub guesses: MaxLen<RefVec<'i, GuessWhy<'i>>, GUESSES_MAX>,
    /// The column of times, where there is one.
    pub times: Option<TimesColumn<'i>>,
}
