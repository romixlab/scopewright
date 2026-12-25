//! The whole file, read in pieces.

use exact_units::origins::UnixNanos;
use exact_units::units::Row;
use exact_units::{Count, Index};

use crate::number::{date, is_missing, number};
use crate::split::{Record, Splitter};
use crate::{Choices, CsvError, Dialect, Kind, LineNumber, UtcOffset};

exact_units::unit! {
    /// A count of columns of a file.
    pub struct FileColumn = "column", base;
    /// A count of cells of a file.
    pub struct FileCell = "cell", base;
}

/// A row of the table by its place, 0 the first: no line of the file, as heads and comments are none.
pub type RowIndex = Index<Row, u64>;
/// A number of rows.
pub type RowCount = Count<Row, u64>;
/// A column of the file by its place, 0 the first: its place in [Choices::columns], also after one that is not kept.
pub type ColumnIndex = Index<FileColumn, u32>;
/// A number of cells.
pub type CellCount = Count<FileCell, u64>;

/// The most refused cells a [Report] names; it counts all.
pub const REFUSED_KEPT_MAX: usize = 100;

/// The cells of one column in a [Block].
#[derive(Debug, Clone, PartialEq)]
pub enum Cells {
    /// Numbers, NaN for a missing one.
    Numbers(Vec<f64>),
    /// Dates, None for a missing one.
    Dates(Vec<Option<UnixNanos<i64>>>),
    /// Texts, None for an empty one.
    Texts(Vec<Option<String>>),
}

impl Cells {
    fn of(kind: Kind) -> Self {
        match kind {
            Kind::Number => Self::Numbers(Vec::new()),
            Kind::Date(_) => Self::Dates(Vec::new()),
            Kind::Text => Self::Texts(Vec::new()),
        }
    }
}

impl Cells {
    /// Adds a cell read as this column's kind; one of another kind is missing.
    fn push(&mut self, read: Read, text: &str) {
        match self {
            Self::Numbers(numbers) => numbers.push(if let Read::Number(v) = read { v } else { f64::NAN }),
            Self::Dates(dates) => dates.push(if let Read::Date(v) = read { Some(v) } else { None }),
            Self::Texts(texts) => texts.push(matches!(read, Read::Text).then(|| text.to_owned())),
        }
    }
}

/// Rows in columns.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The row of the table its first one is.
    pub first: RowIndex,
    /// The cells of each column kept, in the order of [Choices::columns], all of one length.
    pub columns: Vec<Cells>,
    len: usize,
}

impl Block {
    /// How many rows it has; none where the bytes read completed no row.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether it has no row.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// A cell that is not what its column holds: `see note` among numbers. In the table it is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedCell {
    /// The line of the file its row begins at.
    pub line: LineNumber,
    /// Its column.
    pub column: ColumnIndex,
    /// The first 40 characters of its text.
    pub text: String,
}

/// What was read, and what of the file is not in the table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The rows of the table.
    pub rows: RowCount,
    /// The missing cells of kept columns: empty, `n/a`, past the end of a short line. Refused ones are not among them.
    pub missing: CellCount,
    /// The cells refused, all of them.
    pub refused: CellCount,
    /// The first [REFUSED_KEPT_MAX] cells refused.
    pub first_refused: Vec<RefusedCell>,
    /// The rows with fewer cells than the file has columns.
    pub short: RowCount,
    /// The rows with more; what is past the last column is not in the table.
    pub long: RowCount,
}

impl Report {
    /// Counts a cell that is missing or refused.
    fn count(&mut self, read: &Read, line: LineNumber, column: ColumnIndex, text: &str) {
        match read {
            Read::Missing => self.missing += CellCount::new(1),
            Read::Refused => {
                self.refused += CellCount::new(1);
                if self.first_refused.len() < REFUSED_KEPT_MAX {
                    self.first_refused.push(RefusedCell { line, column, text: text.chars().take(40).collect() });
                }
            }
            Read::Number(_) | Read::Date(_) | Read::Text => {}
        }
    }
}

/// Reads a file piece by piece. What it holds between two reads is bounded: a row, and the report.
#[derive(Debug, Clone)]
pub struct Reader {
    choices: Choices,
    splitter: Splitter,
    report: Report,
}

/// What a cell's text is in its column.
pub(crate) enum Read {
    Number(f64),
    Date(UnixNanos<i64>),
    Text,
    Missing,
    Refused,
}

/// Reads `text` as a cell of `kind`.
pub(crate) fn read_cell(text: &str, kind: Kind, dialect: &Dialect, offset: UtcOffset) -> Read {
    match kind {
        Kind::Text if text.is_empty() => Read::Missing,
        Kind::Text => Read::Text,
        _ if is_missing(text) => Read::Missing,
        Kind::Number => number(text, dialect).map_or(Read::Refused, Read::Number),
        Kind::Date(form) => date(text, form, offset).map_or(Read::Refused, Read::Date),
    }
}

impl Reader {
    /// A reader at the start of a file. An error where [Choices::check] has one, and for an encoding that is not read.
    pub fn new(choices: Choices) -> Result<Self, CsvError> {
        choices.check()?;
        let splitter = Splitter::new(choices.dialect)?;
        Ok(Self { choices, splitter, report: Report::default() })
    }

    /// The rows that `bytes`, the next of the file, complete. A piece may end anywhere, also inside a character.
    ///
    /// The memory it takes grows with `bytes`, so a caller gives pieces of a megabyte or so. After an error the rest
    /// can't be read, and what was read before is not the whole table.
    pub fn read(&mut self, bytes: &[u8]) -> Result<Block, CsvError> {
        let mut block = self.block();
        let Self { choices, splitter, report } = self;
        splitter.push(bytes, |record| add(choices, report, &mut block, &record))?;
        Ok(block)
    }

    /// The last row, where no line end follows it, and the report of the whole file. An error where a quote is open.
    pub fn finish(mut self) -> Result<(Block, Report), CsvError> {
        let mut block = self.block();
        if let Some(record) = self.splitter.finish()? {
            add(&self.choices, &mut self.report, &mut block, &record);
        }
        Ok((block, self.report))
    }

    /// What was read so far.
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// How the file is read.
    pub fn choices(&self) -> &Choices {
        &self.choices
    }

    fn block(&self) -> Block {
        let columns = self.choices.columns.iter().filter(|c| c.kept).map(|c| Cells::of(c.kind)).collect();
        Block { first: RowIndex::new(self.report.rows.get()), columns, len: 0 }
    }
}

/// Whether `line` is a row of the table.
pub(crate) fn is_row(choices: &Choices, line: LineNumber) -> bool {
    line.get() >= choices.layout.first.get()
}

/// Adds a row of the file to `block`.
fn add(choices: &Choices, report: &mut Report, block: &mut Block, record: &Record) {
    if !is_row(choices, record.line) {
        return;
    }
    let one = RowCount::new(1);
    report.rows += one;
    block.len += 1;
    match record.cells.len().cmp(&choices.columns.len()) {
        std::cmp::Ordering::Less => report.short += one,
        std::cmp::Ordering::Equal => {}
        std::cmp::Ordering::Greater => report.long += one,
    }
    let kept = (0..).zip(&choices.columns).zip(record.cells.iter().map(Some).chain(std::iter::repeat(None)));
    for (((at, column), text), cells) in kept.filter(|((_, c), _)| c.kept).zip(&mut block.columns) {
        let text = text.map_or("", String::as_str);
        let read = read_cell(text, column.kind, &choices.dialect, choices.utc_offset);
        report.count(&read, record.line, ColumnIndex::new(at), text);
        cells.push(read, text);
    }
}
