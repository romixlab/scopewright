//! Bytes into rows of cells, whatever the pieces they come in.

use exact_units::{Bytes, Index, IndexFrom1};

use crate::encoding::{Decoder, Piece, UNFIT, Unfit};
use crate::{COLUMNS_MAX, CsvError, Dialect, LineNumber, Quote, Separator};

/// The most bytes a line has as UTF-8, with the lines a quoted cell spans: 1 MiB. It bounds what a broken file can hold.
pub const LINE_BYTES_MAX: usize = 1 << 20;

/// One row as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    /// The line it begins at.
    pub(crate) line: LineNumber,
    pub(crate) cells: Vec<String>,
}

/// How the quotes that open cells went on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Quoting {
    /// Cells that ended with their quote
    pub(crate) closed: u64,
    /// Cells with a text behind it, and one still open
    pub(crate) broken: u64,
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

/// Splits bytes into rows, a character at a time, so a piece may end anywhere.
#[derive(Debug, Clone)]
pub(crate) struct Splitter {
    decoder: Decoder,
    unfit: Unfit,
    quoting: Quoting,
    separator: char,
    /// Whether several separators are one
    joined: bool,
    comment: Option<char>,
    /// The quote, if cells may stand in one
    quote: Option<char>,
    state: State,
    cell: String,
    cells: Vec<String>,
    /// Bytes of this row as UTF-8
    bytes: usize,
    /// Lines ended so far, and those before this row
    ended: u64,
    began: u64,
    /// The last character was a carriage return, so a line feed belongs to it
    returned: bool,
}

/// The line after `before` others.
pub(crate) fn line_after(before: u64) -> LineNumber {
    // u64::MAX lines can't be read, so there is always a number
    IndexFrom1::from_index(Index::new(before.min(u64::MAX - 1))).expect("a line below the last number")
}

impl Splitter {
    pub(crate) fn new(dialect: Dialect) -> Self {
        let quote = match dialect.quote {
            Quote::Double => Some('"'),
            Quote::Single => Some('\''),
            Quote::Off => None,
        };
        Self {
            decoder: Decoder::new(dialect.encoding),
            unfit: Unfit::default(),
            quoting: Quoting::default(),
            separator: dialect.separator.char(),
            joined: dialect.separator == Separator::Spaces,
            comment: dialect.comment,
            quote,
            state: State::Start,
            cell: String::new(),
            cells: Vec::new(),
            bytes: 0,
            ended: 0,
            began: 0,
            returned: false,
        }
    }

    /// Gives each row that `bytes` complete to `each`, also those before an error.
    pub(crate) fn push(&mut self, bytes: &[u8], mut each: impl FnMut(Record)) -> Result<(), CsvError> {
        for byte in bytes {
            for piece in self.decoder.push(*byte).into_iter().flatten() {
                if let Some(record) = self.piece(piece)? {
                    each(record);
                }
            }
        }
        Ok(())
    }

    /// The last row, where the file does not end with a line end. Nothing comes after it.
    pub(crate) fn finish(&mut self) -> Result<Option<Record>, CsvError> {
        if let Some(piece) = self.decoder.finish() {
            self.piece(piece)?;
        }
        if self.state == State::Quoted {
            return Err(CsvError::OpenQuote { line: line_after(self.began) });
        }
        self.end_row()
    }

    /// The bytes so far that were no text.
    pub(crate) fn unfit(&self) -> Unfit {
        self.unfit
    }

    /// How the quotes went on so far.
    pub(crate) fn quoting(&self) -> Quoting {
        let open = u64::from(self.state == State::Quoted);
        Quoting { broken: self.quoting.broken + open, ..self.quoting }
    }

    fn piece(&mut self, piece: Piece) -> Result<Option<Record>, CsvError> {
        match piece {
            Piece::Char(c) => self.char(c),
            Piece::Unfit(len) => {
                // at most the 4 bytes a decoder holds
                self.unfit.bytes += Bytes::new(len as u64);
                self.unfit.first.get_or_insert(line_after(self.ended));
                self.char(UNFIT)
            }
        }
    }

    fn char(&mut self, c: char) -> Result<Option<Record>, CsvError> {
        let follows_return = std::mem::replace(&mut self.returned, c == '\r');
        let ends = matches!(c, '\n' | '\r');
        if c == '\n' && follows_return {
            // the second half of one line end; between quotes it is kept as written
            if self.state == State::Quoted {
                self.cell.push(c);
            }
            return Ok(None);
        }
        self.ended += u64::from(ends);
        self.bytes += c.len_utf8();
        if self.bytes > LINE_BYTES_MAX {
            return Err(CsvError::LineTooLong { line: line_after(self.began) });
        }
        if ends && !matches!(self.state, State::Quoted) {
            return self.end_row();
        }
        self.take(c)?;
        Ok(None)
    }

    /// Takes in a character that ends no row.
    fn take(&mut self, c: char) -> Result<(), CsvError> {
        let quote = Some(c) == self.quote;
        match self.state {
            State::Comment => {}
            State::Quoted if quote => self.state = State::QuoteSeen,
            State::Quoted => self.cell.push(c),
            State::QuoteSeen if quote => {
                self.cell.push(c);
                self.state = State::Quoted;
            }
            State::Start if self.comment == Some(c) && self.cells.is_empty() => self.state = State::Comment,
            State::Start if quote => self.state = State::Quoted,
            State::Start | State::Plain | State::QuoteSeen => return self.take_plain(c),
        }
        Ok(())
    }

    /// Takes in a character that is a separator or itself.
    fn take_plain(&mut self, c: char) -> Result<(), CsvError> {
        let closed = self.state == State::QuoteSeen;
        if c != self.separator {
            self.quoting.broken += u64::from(closed && !c.is_whitespace());
            self.cell.push(c);
            self.state = State::Plain;
            return Ok(());
        }
        self.quoting.closed += u64::from(closed);
        // several spaces are one separator
        if self.joined && self.state == State::Start {
            Ok(())
        } else {
            self.end_cell()
        }
    }

    fn end_cell(&mut self) -> Result<(), CsvError> {
        if self.cells.len() >= COLUMNS_MAX {
            return Err(CsvError::TooManyColumns { line: line_after(self.began) });
        }
        self.cells.push(std::mem::take(&mut self.cell));
        self.state = State::Start;
        Ok(())
    }

    /// The row up to here; None for a comment and a line without a character.
    fn end_row(&mut self) -> Result<Option<Record>, CsvError> {
        let line = line_after(self.began);
        let state = std::mem::replace(&mut self.state, State::Start);
        let blank = state == State::Start && self.cells.is_empty();
        self.quoting.closed += u64::from(state == State::QuoteSeen);
        // spaces at the end of a line are no cell
        let trailing = state == State::Start && self.joined;
        if state != State::Comment && !blank && !trailing {
            self.end_cell()?;
        }
        self.began = self.ended;
        self.bytes = 0;
        let cells = std::mem::take(&mut self.cells);
        Ok(if cells.is_empty() { None } else { Some(Record { line, cells }) })
    }
}
