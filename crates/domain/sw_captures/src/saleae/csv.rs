//! The CSV export of Logic 2: `digital.csv` with a row for each change, and `analog.csv` with a row for each sample.
//!
//! The first line names the columns: `Time [s]` and a column for each channel, in `analog.csv` of 2025 with `Trigger [s]`
//! before them. A digital level is 0, 1 or X for one that is not known. An analog value is in volts, and a cell without
//! one is empty.

use super::times::nanos;
use core::fmt;
use ww_si::units::{Channel, Line};
use ww_si::{Bytes, Count, Nanos};

/// Most channels of a file.
pub const COLUMNS_MAX: Count<Channel, u32> = Count::new(256);
/// Longest line.
pub const LINE_MAX: Bytes<u32> = Bytes::new(64 << 10);

/// The name of the column with the times.
const TIME: &str = "Time [s]";
/// The name of the column with the time of the trigger.
const TRIGGER: &str = "Trigger [s]";

/// Why a file is none that is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvError {
    /// Its first line does not name the columns of such a file.
    Columns,
    /// It has a column of times for each channel, as an older export has.
    ManyTimes,
    /// Its times are dates.
    Dates,
    /// It has no line with numbers.
    Empty,
    /// It has too many channels.
    TooMany,
}

impl fmt::Display for CsvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Columns => write!(f, "its first line does not name the columns {TIME} and a channel, as an export of Logic 2 does"),
            Self::ManyTimes => write!(
                f,
                "it has more than one column {TIME}. Export the digital and the analog channels again with Logic 2, or as Binary"
            ),
            Self::Dates => f.write_str("its times are dates. Export it again in Logic 2 without the option for ISO 8601 times"),
            Self::Empty => f.write_str("it has no line with a time and a value for each channel"),
            Self::TooMany => write!(f, "it has more than {} channels", COLUMNS_MAX.get()),
        }
    }
}

impl core::error::Error for CsvError {}

/// What the columns of a file are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Columns {
    /// The names of the channels, in the order of their columns.
    pub names: Vec<String>,
    /// Whether the channels are digital.
    pub is_digital: bool,
    /// Whether a column with the time of the trigger stands first.
    pub has_trigger: bool,
}

impl Columns {
    /// The columns of a file with these first two lines; of a digital one the second line has nothing but levels.
    ///
    /// # Errors
    ///
    /// [CsvError] when it is none that is read.
    pub fn read(first: &str, second: &str) -> Result<Self, CsvError> {
        let mut names = fields(first.trim_start_matches('\u{feff}'));
        let has_trigger = names.first().is_some_and(|name| name == TRIGGER);
        if has_trigger {
            names.remove(0);
        }
        if names.len() < 2 || names.first().is_none_or(|name| name != TIME) {
            return Err(CsvError::Columns);
        }
        names.remove(0);
        if names.iter().any(|name| name == TIME) {
            return Err(CsvError::ManyTimes);
        }
        if names.len() > COLUMNS_MAX.get() as usize {
            return Err(CsvError::TooMany);
        }
        let mut cells = second.split(',').map(str::trim).skip(usize::from(has_trigger));
        let time = cells.next().filter(|time| !time.is_empty()).ok_or(CsvError::Empty)?;
        if time.parse::<f64>().is_err() {
            return Err(if time.contains('T') { CsvError::Dates } else { CsvError::Empty });
        }
        let is_digital = !has_trigger && cells.all(|cell| level(cell).is_some());
        Ok(Self { names, is_digital, has_trigger })
    }

    /// The time of a line and the cells behind it; `None` for a line that is damaged.
    fn split<'l>(&self, line: &'l str) -> Option<(Nanos<i64>, impl Iterator<Item = &'l str> + use<'l>)> {
        let mut cells = line.split(',').map(str::trim).skip(usize::from(self.has_trigger));
        let at = cells.next()?.parse().ok().and_then(nanos)?;
        Some((at, cells))
    }

    /// The time of a line and the level of each channel, added to `levels`; `None` for a line that is damaged.
    pub fn levels(&self, line: &str, levels: &mut Vec<Level>) -> Option<Nanos<i64>> {
        levels.clear();
        let (at, cells) = self.split(line)?;
        for cell in cells {
            levels.push(level(cell)?);
        }
        (levels.len() == self.names.len()).then_some(at)
    }

    /// The time of a line and the volts of each channel, added to `volts`; `None` for a line that is damaged. An empty cell
    /// is no number.
    pub fn volts(&self, line: &str, volts: &mut Vec<f32>) -> Option<Nanos<i64>> {
        volts.clear();
        let (at, cells) = self.split(line)?;
        for cell in cells {
            volts.push(if cell.is_empty() { f32::NAN } else { cell.parse().ok()? });
        }
        (volts.len() == self.names.len()).then_some(at)
    }
}

/// A level in a file; `None` for one that is not known.
pub type Level = Option<bool>;

/// The level that `cell` says; `None` when it says none.
#[expect(clippy::option_option, reason = "a cell that is no level, and a level that is not known")]
fn level(cell: &str) -> Option<Level> {
    match cell {
        "0" => Some(Some(false)),
        "1" => Some(Some(true)),
        "X" | "x" => Some(None),
        _ => None,
    }
}

/// The fields of a line with names, which may stand in quotes.
fn fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut is_quoted = false;
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.peek() == Some(&'"') => {
                letters.next();
                push(&mut fields, '"');
            }
            '"' => is_quoted = !is_quoted,
            ',' if !is_quoted => fields.push(String::new()),
            letter => push(&mut fields, letter),
        }
    }
    fields.iter().map(|field| field.trim().to_owned()).collect()
}

fn push(fields: &mut [String], letter: char) {
    if let Some(last) = fields.last_mut() {
        last.push(letter);
    }
}

/// Cuts bytes that come in pieces into lines.
#[derive(Debug, Clone, Default)]
pub struct Lines {
    held: Vec<u8>,
    /// Whether the line that is held is too long, and is thrown away up to its end.
    is_long: bool,
    long: u64,
}

impl Lines {
    /// The lines that were too long, which nobody was given.
    pub fn long(&self) -> Count<Line, u64> {
        Count::new(self.long)
    }

    /// Gives `each` the lines that end in `bytes`, and the last one of the file when it `is_last`, without empty ones.
    pub fn feed(&mut self, bytes: &[u8], is_last: bool, mut each: impl FnMut(&str)) {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            if !self.is_long {
                self.held.extend_from_slice(part);
                self.is_long = self.held.len() > LINE_MAX.get() as usize;
            }
            if part.ends_with(b"\n") {
                self.end(&mut each);
            }
        }
        if is_last {
            self.end(&mut each);
        }
    }

    fn end(&mut self, each: &mut impl FnMut(&str)) {
        if self.is_long {
            self.long += 1;
        } else {
            let line = String::from_utf8_lossy(&self.held);
            let line = line.trim();
            if !line.is_empty() {
                each(line);
            }
        }
        self.held.clear();
        self.is_long = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_told_by_the_first_two_lines() {
        let digital = Columns::read("Time [s],SDA,\"SCL, slow\"", "0.000000000,1,X").expect("digital");
        assert_eq!((digital.names, digital.is_digital), (vec!["SDA".to_owned(), "SCL, slow".to_owned()], true));
        let analog = Columns::read("Trigger [s],Time [s],VCC", "0,0.1,3.3").expect("analog");
        assert_eq!((analog.names, analog.is_digital), (vec!["VCC".to_owned()], false));
        for (first, second, error) in [
            ("name,type,start_time", "I2C,start,0", CsvError::Columns),
            ("Time [s]", "0", CsvError::Columns),
            ("Time [s],A,Time [s],B", "0,1,0,1", CsvError::ManyTimes),
            ("Time [s],A", "2026-01-01T00:00:00.000000000+00:00,1", CsvError::Dates),
            ("Time [s],A", "", CsvError::Empty),
        ] {
            assert_eq!(Columns::read(first, second), Err(error), "{first}");
        }
    }

    #[test]
    fn a_damaged_line_has_no_values() {
        let columns = Columns::read("Time [s],A,B", "0,0,1").expect("digital");
        let mut levels = Vec::new();
        let at = columns.levels("-0.5, 1, X", &mut levels).expect("a line");
        assert_eq!((at.get(), levels.as_slice()), (-500_000_000, [Some(true), None].as_slice()));
        for line in ["1,0", "1,0,1,1", "x,0,1", "1,0,2"] {
            assert_eq!(columns.levels(line, &mut levels), None, "{line}");
        }
    }

    #[test]
    fn lines_may_lie_in_pieces_of_any_size() {
        let long = "y".repeat(LINE_MAX.get() as usize + 1);
        let text = format!("one\r\n\n{long}\ntwo\nthree");
        for size in [1, 7, 4_096, text.len()] {
            let (mut lines, mut given) = (Lines::default(), Vec::new());
            let pieces: Vec<&[u8]> = text.as_bytes().chunks(size).collect();
            for (at, piece) in pieces.iter().enumerate() {
                lines.feed(piece, at + 1 == pieces.len(), |line| given.push(line.to_owned()));
            }
            assert_eq!((given, lines.long().get()), (vec!["one".to_owned(), "two".to_owned(), "three".to_owned()], 1));
        }
    }
}
