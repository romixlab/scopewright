//! The rows and the cells of a table or a grid in a store, of this project or of another place.

use eventfull_dataset::OpenDataset;
use std::sync::Arc;
use sw_capture::eventfull_store::Store;
use sw_data_api::{BoxQueryOwned, CellBoxOwned, DataError, RowPageOwned, RowQueryOwned, TableError};

/// The rows of the table at `at` of `store` that `query` asks for.
pub(crate) fn rows_at(
    store: &Arc<Store>,
    at: &str,
    query: &RowQueryOwned,
    time: sw_data::rows::TimeOf<'_>,
) -> Result<RowPageOwned, DataError> {
    match sw_data::tables::open(store, at)? {
        OpenDataset::Table(table) => sw_data::rows::page(&*table, query, time),
        OpenDataset::Grid(_) => Err(DataError::Table { why: TableError::OtherKind }),
    }
}

/// The cells of the grid at `at` of `store` that `query` asks for.
pub(crate) fn cells_at(store: &Arc<Store>, at: &str, query: &BoxQueryOwned) -> Result<CellBoxOwned, DataError> {
    match sw_data::tables::open(store, at)? {
        // a grid that callers make has one quantity; of another the first is answered
        OpenDataset::Grid(quantities) => sw_data::boxes::answer(quantities.first().ok_or(DataError::Damaged)?, query),
        OpenDataset::Table(_) => Err(DataError::Table { why: TableError::OtherKind }),
    }
}
