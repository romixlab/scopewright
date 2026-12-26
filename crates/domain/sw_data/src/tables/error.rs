//! What a refusal of the store is to the caller of a command.

use eventfull_core::{BLOB_LANES_MAX, Refusal};
use eventfull_dataset::{Columns, DatasetError, WriteError};
use eventfull_store::{Refused, StoreError};
use sw_api_types::LimitError;
use sw_data_api::{DataError, DiskError, PathError, TableError};
use ww_si::Index;
use ww_si::units::Item;

/// `why` as a command answers it.
pub(crate) fn refused(why: TableError) -> DataError {
    DataError::Table { why }
}

/// Why a table or a grid is not read or written, as a command answers it. A refusal of one cell or column is told by
/// whoever knows its place in the call.
#[must_use]
pub fn data_error(error: &DatasetError) -> DataError {
    let path = |why| DataError::Path { why };
    match error {
        DatasetError::NoColumn(_) | DatasetError::NoColumnAt(_) => refused(TableError::UnknownColumn),
        DatasetError::Kind { .. } => refused(TableError::OtherKind),
        DatasetError::Axis { .. } => refused(TableError::Axis),
        // fewer cells or shorter texts at once are read
        DatasetError::TooMany { max, .. } => at_most(max.get()),
        DatasetError::TooLong { max } => at_most(max.get()),
        DatasetError::Store(failure) => store_error(&failure.0),
        DatasetError::Write(WriteError::Taken { .. } | WriteError::Writing { .. }) => path(PathError::Taken),
        DatasetError::Write(WriteError::Gone { .. }) => path(PathError::NothingThere),
        DatasetError::Write(WriteError::Path { .. }) => path(PathError::Malformed),
        _ => DataError::Damaged,
    }
}

fn at_most(max: u64) -> DataError {
    DataError::Limit {
        limit: LimitError::TooMany { max: u32::try_from(max).unwrap_or(u32::MAX) },
    }
}

/// Why a project file is not read or written, as a command answers it.
#[must_use]
pub fn store_error(error: &StoreError) -> DataError {
    let path = |why| DataError::Path { why };
    match error {
        StoreError::Refused(Refused::StateFull { .. } | Refused::EntryTooLong { .. }) => path(PathError::TooMany),
        StoreError::Refused(Refused::BlobLanesHeld { .. }) => {
            DataError::Limit { limit: LimitError::TooMany { max: u32::from(BLOB_LANES_MAX) } }
        }
        StoreError::Refused(Refused::ReadOnly) => path(PathError::ReadOnly),
        StoreError::Project(Refusal::User(_)) => path(PathError::Malformed),
        StoreError::Damaged(_) | StoreError::Block(_) | StoreError::Describe(_) => DataError::Damaged,
        _ => DataError::Disk { why: DiskError::Io },
    }
}

/// Which column or which cell of the call a table refused; `first` is the row the call begins at. `None` for another error.
pub(super) fn cell_error(error: &DatasetError, columns: &Columns, first: u64) -> Option<DataError> {
    if let DatasetError::Write(WriteError::Clock { column, .. }) = error {
        return Some(refused(TableError::Column { column: place_in(columns, column)? }));
    }
    let (column, row) = match error {
        DatasetError::Write(WriteError::Cell { column, row, .. }) => (column, row.get().saturating_sub(first)),
        DatasetError::Kind { column, .. } => (column, 0),
        _ => return None,
    };
    let row = Index::new(u32::try_from(row).unwrap_or(u32::MAX));
    Some(refused(TableError::Cell { row, cell: place_in(columns, column)? }))
}

fn place_in(columns: &Columns, name: &str) -> Option<Index<Item, u32>> {
    let place = columns.find(name).ok()?.get();
    u32::try_from(place).ok().map(Index::new)
}
