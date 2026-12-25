//! The first rows of each table of a file, for a look at it (DATA-15).

use super::opened::FIRST_ROWS_MAX;
use eventfull_dataset::{Columns, Conditions, DatasetError, HeldTable, Values};
use eventfull_dataset_blocks::{columns, conditions, values};
use eventfull_reader_api::{FoundOwned, PartOwned, PartShapeOwned};
use eventfull_table_api::BlockOwned;

/// The blocks taken of a part that has its first rows already. A part that goes on is left then, and the file is read anew
/// from the next part: a short one is cheaper to read to its end.
const PAST_MAX: usize = 16;

/// Whether a look goes on in the same job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goes {
    On,
    /// All have their rows, or this part has far more than it needs.
    Enough,
}

/// A table as it begins.
#[derive(Debug)]
struct First {
    columns: Columns,
    conditions: Conditions,
    cells: Vec<Values>,
    /// Whether its first rows are there, or all it has.
    is_done: bool,
}

/// The first rows of the parts of a file.
#[derive(Debug)]
pub(crate) struct Firsts {
    /// Each part; `None` for a grid.
    parts: Vec<Option<First>>,
    /// The blocks of a part that came after its first rows.
    past: usize,
}

impl First {
    fn of(part: &PartOwned) -> Result<Option<Self>, DatasetError> {
        let PartShapeOwned::Table { columns: sent, .. } = &part.shape else {
            return Ok(None);
        };
        let columns = columns(sent)?;
        let cells = columns.iter().map(|column| Values::of(&column.kind)).collect();
        Ok(Some(Self {
            columns,
            conditions: conditions(&part.conditions)?,
            cells,
            is_done: false,
        }))
    }

    /// Takes the first rows of `block`, as many as are missing.
    fn take(&mut self, block: &BlockOwned) -> Result<(), DatasetError> {
        let max = usize::try_from(FIRST_ROWS_MAX.get()).unwrap_or(usize::MAX);
        let left = max.saturating_sub(self.len());
        for ((column, cells), sent) in self.columns.iter().zip(&mut self.cells).zip(&block.columns) {
            let more = values(sent, column)?;
            if !cells.extend_from(&more, 0..more.len().min(left)) {
                return Err(DatasetError::Damaged("a block has cells of another kind than its column".to_owned()));
            }
        }
        self.is_done = self.len() >= max;
        Ok(())
    }

    fn len(&self) -> usize {
        self.cells.first().map_or(0, Values::len)
    }
}

impl Firsts {
    /// Those of what was `found`, without rows yet.
    ///
    /// # Errors
    ///
    /// A part that is no table: its columns or conditions contradict each other.
    pub(crate) fn of(found: &FoundOwned) -> Result<Self, DatasetError> {
        Ok(Self {
            parts: found.parts.iter().map(First::of).collect::<Result<_, _>>()?,
            past: 0,
        })
    }

    /// The parts whose first rows are missing, rising.
    pub(crate) fn missing(&self) -> Vec<u16> {
        let is_missing = |first: &Option<First>| first.as_ref().is_some_and(|first| !first.is_done);
        let parts = (0..).zip(&self.parts).filter(|(_, first)| is_missing(first));
        parts.map(|(at, _)| at).collect()
    }

    /// Takes the next block of a job. The parts come one after the other, so those before it are over.
    ///
    /// # Errors
    ///
    /// The cells are not those of the part.
    pub(crate) fn take(&mut self, block: &BlockOwned) -> Result<Goes, DatasetError> {
        let at = usize::from(block.table);
        self.parts.iter_mut().take(at).flatten().for_each(|before| before.is_done = true);
        let first = self.parts.get_mut(at).and_then(Option::as_mut);
        let first = first.ok_or_else(|| DatasetError::Damaged("a block of no table".to_owned()))?;
        if first.is_done {
            self.past += 1;
        } else {
            self.past = 0;
            first.take(block)?;
        }
        if self.past >= PAST_MAX || self.missing().is_empty() {
            self.past = 0;
            return Ok(Goes::Enough);
        }
        Ok(Goes::On)
    }

    /// The job is at its end: no part has more rows.
    pub(crate) fn end(&mut self) {
        self.parts.iter_mut().flatten().for_each(|first| first.is_done = true);
    }

    /// The tables; `None` for a grid.
    ///
    /// # Errors
    ///
    /// What came is no table.
    pub(crate) fn tables(self) -> Result<Vec<Option<HeldTable>>, DatasetError> {
        let table = |first: First| HeldTable::new(first.columns, first.conditions, first.cells);
        self.parts.into_iter().map(|first| first.map(table).transpose()).collect()
    }
}
