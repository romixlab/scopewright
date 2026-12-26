//! The rows as the contract has them.

use eventfull_reader_module::tables::{BLOCK_BYTES_MAX, CellsOwned, JobErrorOwned, ROWS_MAX, ValuesOwned, blocks};
use eventfull_reader_module::{Desk, Result, too_large};
use sw_import_csv::{Block, Cells};

/// The rows given so far.
#[derive(Default)]
pub(super) struct Rows {
    given: u64,
}

impl Rows {
    /// Gives the rows of `block`.
    ///
    /// # Errors
    ///
    /// A row with more text than a block may have, or more rows than a table.
    pub(super) async fn give(&mut self, desk: &mut Desk, block: Block) -> Result<()> {
        let columns = block.columns.into_iter().map(cells).collect::<Option<Vec<_>>>();
        let columns = columns.ok_or_else(|| self.row_too_large())?;
        for block in blocks(0, columns) {
            if usize::try_from(block.size()).ok().is_none_or(|size| size > BLOCK_BYTES_MAX) {
                return Err(self.row_too_large());
            }
            self.given += block.columns.first().map_or(0, |cells| cells.values.len() as u64);
            if self.given > ROWS_MAX {
                return Err(too_large(format!("The file has more than {ROWS_MAX} rows, the most a table has.")));
            }
            desk.give(0, block.columns).await;
        }
        Ok(())
    }

    /// Why the next row cannot be given.
    fn row_too_large(&self) -> JobErrorOwned {
        let (row, mebibytes) = (self.given + 1, BLOCK_BYTES_MAX >> 20);
        too_large(format!(
            "Row {row} of the table has more than {mebibytes} MiB of text. Leave out the column with the long texts."
        ))
    }
}

/// The cells of a column; None for texts too long to count.
fn cells(cells: Cells) -> Option<CellsOwned> {
    match cells {
        Cells::Numbers(numbers) => Some(CellsOwned::numbers(numbers)),
        Cells::Texts(texts) => CellsOwned::texts(texts.iter().map(Option::as_deref)),
        Cells::Dates(dates) => {
            let mut missing: Vec<bool> = dates.iter().map(Option::is_none).collect();
            if !missing.contains(&true) {
                missing.clear();
            }
            let dates = dates.into_iter().map(|date| date.map_or(0, |date| date.raw())).collect();
            Some(CellsOwned { missing, values: ValuesOwned::Dates(dates) })
        }
    }
}
