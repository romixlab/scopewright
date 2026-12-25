//! Bytes into rows of cells, whatever the pieces they come in.

use exact_units::{Index, IndexFrom1};

use crate::{COLUMNS_MAX, CsvError, Dialect, Encoding, LineNumber, Quote, Separator};

/// The most bytes a line has, with the lines a quoted cell spans: 1 MiB. It bounds what a broken file can hold.
pub const LINE_BYTES_MAX: usize = 1 << 20;

/// The mark a UTF-8 file may begin with.
const MARK: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// One row as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    /// The line it begins at.
    pub(crate) line: LineNumber,
    pub(crate) cells: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// At the start of a row or a cell.
    Start,
    /// In a cell without quotes, or behind its closing one.
    Plain,
    /// Between quotes.
    Quoted,
    /// At a quote between quotes: the end, or the first of two.
    QuoteSeen,
    /// In a line that is no row.
    Comment,
}

/// Splits bytes into rows, a byte at a time, so a piece may end anywhere.
#[derive(Debug, Clone)]
pub(crate) struct Splitter {
    dialect: Dialect,
    /// The quote, if cells may stand in one
    quote: Option<u8>,
    state: State,
    cell: Vec<u8>,
    cells: Vec<String>,
    /// Bytes of this row
    bytes: usize,
    /// Lines ended so far, and those before this row
    ended: u64,
    began: u64,
    /// The last byte was a carriage return, so a line feed belongs to it
    returned: bool,
    /// How many bytes of the mark were seen; None once the text began
    mark: Option<usize>,
}

/// The line after `before` others.
pub(crate) fn line_after(before: u64) -> LineNumber {
    // u64::MAX lines can't be read, so there is always a number
    IndexFrom1::from_index(Index::new(before.min(u64::MAX - 1))).expect("a line below the last number")
}

impl Splitter {
    /// An error for an encoding that is not read.
    pub(crate) fn new(dialect: Dialect) -> Result<Self, CsvError> {
        if dialect.encoding != Encoding::Utf8 {
            return Err(CsvError::Encoding(dialect.encoding));
        }
        let quote = match dialect.quote {
            Quote::Double => Some(b'"'),
            Quote::Single => Some(b'\''),
            Quote::Off => None,
        };
        Ok(Self {
            dialect,
            quote,
            state: State::Start,
            cell: Vec::new(),
            cells: Vec::new(),
            bytes: 0,
            ended: 0,
            began: 0,
            returned: false,
            mark: Some(0),
        })
    }

    /// Gives each row that `bytes` complete to `each`.
    pub(crate) fn push(&mut self, bytes: &[u8], mut each: impl FnMut(Record)) -> Result<(), CsvError> {
        for byte in bytes {
            if let Some(seen) = self.mark {
                if MARK.get(seen) == Some(byte) {
                    self.mark = Some(seen + 1).filter(|seen| *seen < MARK.len());
                    continue;
                }
                self.mark = None;
                // a part of the mark was text after all, and no UTF-8: the row's check says so
                self.cell.extend(MARK.iter().take(seen));
            }
            if let Some(record) = self.byte(*byte)? {
                each(record);
            }
        }
        Ok(())
    }

    /// The last row, where the file does not end with a line end.
    pub(crate) fn finish(mut self) -> Result<Option<Record>, CsvError> {
        if self.state == State::Quoted {
            return Err(CsvError::OpenQuote { line: line_after(self.began) });
        }
        self.end_row()
    }

    fn byte(&mut self, byte: u8) -> Result<Option<Record>, CsvError> {
        let follows_return = std::mem::replace(&mut self.returned, byte == b'\r');
        let ends = matches!(byte, b'\n' | b'\r');
        if byte == b'\n' && follows_return {
            // the second half of one line end; between quotes it is kept as written
            if self.state == State::Quoted {
                self.cell.push(byte);
            }
            return Ok(None);
        }
        self.ended += u64::from(ends);
        self.bytes += 1;
        if self.bytes > LINE_BYTES_MAX {
            return Err(CsvError::LineTooLong { line: line_after(self.began) });
        }
        if ends && !matches!(self.state, State::Quoted) {
            return self.end_row();
        }
        self.take(byte)?;
        Ok(None)
    }

    /// Takes in a byte that ends no row.
    fn take(&mut self, byte: u8) -> Result<(), CsvError> {
        match self.state {
            State::Quoted => self.take_quoted(byte),
            State::QuoteSeen if Some(byte) == self.quote => {
                self.cell.push(byte);
                self.state = State::Quoted;
            }
            State::Comment => {}
            State::Start if self.begins_comment(byte) => self.state = State::Comment,
            State::Start if Some(byte) == self.quote => self.state = State::Quoted,
            _ if byte == self.dialect.separator.byte() => {
                // several spaces are one separator
                if self.dialect.separator != Separator::Spaces || self.state != State::Start {
                    self.end_cell()?;
                }
            }
            _ => {
                self.cell.push(byte);
                self.state = State::Plain;
            }
        }
        Ok(())
    }

    /// Takes in a byte between quotes.
    fn take_quoted(&mut self, byte: u8) {
        if Some(byte) == self.quote {
            self.state = State::QuoteSeen
        } else {
            self.cell.push(byte)
        }
    }

    fn begins_comment(&self, byte: u8) -> bool {
        self.cells.is_empty() && self.cell.is_empty() && self.dialect.comment == Some(char::from(byte))
    }

    fn end_cell(&mut self) -> Result<(), CsvError> {
        if self.cells.len() >= COLUMNS_MAX {
            return Err(CsvError::TooManyColumns { line: line_after(self.began) });
        }
        let cell = String::from_utf8(std::mem::take(&mut self.cell));
        let encoding = self.dialect.encoding;
        self.cells
            .push(cell.map_err(|_not_utf8| CsvError::NotText { line: line_after(self.began), encoding })?);
        self.state = State::Start;
        Ok(())
    }

    /// The row up to here; None for a comment and a line without a character.
    fn end_row(&mut self) -> Result<Option<Record>, CsvError> {
        let line = line_after(self.began);
        let state = std::mem::replace(&mut self.state, State::Start);
        let blank = state == State::Start && self.cells.is_empty() && self.cell.is_empty();
        // spaces at the end of a line are no cell
        let trailing = state == State::Start && self.dialect.separator == Separator::Spaces;
        if state != State::Comment && !blank && !trailing {
            self.end_cell()?;
        }
        self.began = self.ended;
        self.bytes = 0;
        let cells = std::mem::take(&mut self.cells);
        Ok(if cells.is_empty() { None } else { Some(Record { line, cells }) })
    }
}
