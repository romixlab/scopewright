//! Blocks of class `Table`.

use exact_units::{Nanos, Secs};

use crate::cursor::{Cursor, agrees};
use crate::{Date, LabspecError};

/// The kind of a column of texts.
const TEXTS: u32 = 0;
/// The kind of another column of texts. How it differs from [TEXTS] is not known.
const TEXTS_MARKED: u32 = 0x4000;
/// The kind of a column of times.
const TIMES: u32 = 0x0203;

/// The cells of a column. A column may have fewer cells than its table has rows; the others are empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cells {
    /// Texts.
    Texts(Vec<String>),
    /// Times.
    Dates(Vec<Date>),
}

impl Cells {
    /// How many there are.
    pub fn len(&self) -> usize {
        match self {
            Self::Texts(texts) => texts.len(),
            Self::Dates(dates) => dates.len(),
        }
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A column of a [Table].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableColumn {
    /// Its name: `Value`.
    pub name: String,
    /// Its kind as the file has it. Of 0 and 0x4000, both texts, the difference is not known.
    pub kind: u32,
    /// Its cells from the first row on.
    pub cells: Cells,
}

/// A table as the file has it: `Param`, `Acq`, `Hist` or another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// What it holds: `Acq`.
    pub kind: String,
    /// Its name, in known files the same as its kind.
    pub name: String,
    /// The names of its rows: `Laser`. Those of `Hist` are empty.
    pub rows: Vec<String>,
    /// Its columns.
    pub columns: Vec<TableColumn>,
}

impl Table {
    /// The cells of the column of texts named `name`.
    pub(crate) fn texts(&self, name: &str) -> Option<&[String]> {
        self.columns.iter().find_map(|c| match &c.cells {
            Cells::Texts(texts) if c.name == name => Some(texts.as_slice()),
            _ => None,
        })
    }

    /// The cells of the column of times named `name`.
    pub(crate) fn dates(&self, name: &str) -> Option<&[Date]> {
        self.columns.iter().find_map(|c| match &c.cells {
            Cells::Dates(dates) if c.name == name => Some(dates.as_slice()),
            _ => None,
        })
    }

    /// Reads the body of a table.
    pub(crate) fn read(from: &mut Cursor<'_>, kind: String, name: String) -> Result<Self, LabspecError> {
        let rows = from.texts("the names of a table's rows")?;
        let names = from.texts("the names of a table's columns")?;
        let at = from.at();
        let what = "the number of a table's column kinds";
        let len = from.list(4, what)?;
        agrees(at, what, len, names.len())?;
        let mut kinds = Vec::with_capacity(len);
        for _ in 0..len {
            kinds.push((from.at(), from.u32("the kind of a table's column")?));
        }
        let mut columns = Vec::with_capacity(len);
        for (name, (kind_at, kind)) in names.into_iter().zip(kinds) {
            let at = from.at();
            let cells = match kind {
                TEXTS | TEXTS_MARKED => Cells::Texts(from.texts("a table's cells")?),
                TIMES => Cells::Dates(dates(from)?),
                _ => {
                    let (what, met) = ("the kind of a table's column", format!("{kind:#x}"));
                    return Err(LabspecError::Unseen { at: kind_at, what, met, known: "0x0, 0x4000 and 0x203" });
                }
            };
            if cells.len() > rows.len() {
                agrees(at, "the number of a column's cells", cells.len(), rows.len())?;
            }
            columns.push(TableColumn { name, kind, cells });
        }
        Ok(Self { kind, name, rows, columns })
    }
}

/// Times, their length counted in bytes and not in cells.
fn dates(from: &mut Cursor<'_>) -> Result<Vec<Date>, LabspecError> {
    let at = from.at();
    let what = "the bytes of a column of times";
    let len = from.list(1, what)?;
    agrees(at, what, len, len / 4 * 4)?;
    let (seconds, _) = from.take(len, what)?.as_chunks::<4>();
    Ok(seconds.iter().map(|s| date(Secs::new(u32::from_le_bytes(*s)))).collect())
}

/// The time `seconds` after the start of 1970 in UTC.
fn date(seconds: Secs<u32>) -> Date {
    Date::new(Nanos::new(i64::from(seconds.get()) * 1_000_000_000))
}
