//! The tables that a document names, read a column at a time.

use eventfull_dataset::{ColumnIndex, OpenDataset, RowIndex, StoredRows, TableSource, scan};
use eventfull_store::Store;
use std::ops::ControlFlow;
use std::sync::Arc;
use ve_chart_doc::{FileError, SourceColumn, SourceTable, Sources};

/// The tables that a function finds by the names a document has for them, and the files of `files`.
#[derive(Debug, Clone, Copy)]
pub struct Tables<F, S> {
    /// Finds a table, or says why there is none.
    pub find: F,
    /// The files a document names.
    pub files: S,
}

impl<F, S> Sources for Tables<F, S>
where
    F: Fn(&str) -> Result<Arc<dyn TableSource>, FileError>,
    S: Sources,
{
    fn text(&self, name: &str) -> Result<String, FileError> {
        self.files.text(name)
    }

    fn table(&self, name: &str) -> Result<Box<dyn SourceTable>, FileError> {
        Ok(Box::new(Numbers::of((self.find)(name)?)))
    }
}

/// The table at `path` of `store`, such as `data/regulator/efficiency`. It reads the disk.
///
/// # Errors
///
/// Where nothing lies there, or no table.
pub fn stored(store: &Store, path: &str) -> Result<Arc<dyn TableSource>, FileError> {
    if store.path_value(path).is_none() {
        return Err(FileError("the project has no table at this path".to_owned()));
    }
    match eventfull_dataset::open(store, path).map_err(|error| FileError(error.to_string()))? {
        OpenDataset::Table(rows) => {
            let rows: Arc<StoredRows> = Arc::from(rows);
            Ok(rows)
        }
        OpenDataset::Grid(_) => Err(FileError("a grid lies at this path, not a table".to_owned())),
    }
}

/// The columns of numbers of a table, with the rows there were when it was opened.
struct Numbers {
    source: Arc<dyn TableSource>,
    columns: Vec<ColumnIndex>,
    rows: u64,
}

impl Numbers {
    fn of(source: Arc<dyn TableSource>) -> Self {
        let places = source.columns().places().into_iter().zip(source.columns().iter());
        let columns = places.filter(|(_, column)| column.is_number()).map(|(at, _)| at).collect();
        Self { rows: source.row_count().get(), columns, source }
    }
}

impl SourceTable for Numbers {
    fn columns(&self) -> Vec<SourceColumn> {
        let columns = self.source.columns().iter().filter(|column| column.is_number());
        let told = columns.map(|column| SourceColumn { name: column.name.clone(), unit: column.unit.symbol().to_owned() });
        told.collect()
    }

    fn row_count(&self) -> usize {
        usize::try_from(self.rows).unwrap_or(usize::MAX)
    }

    fn values(&self, column: usize) -> Result<Vec<f64>, FileError> {
        let at = self.columns.get(column).ok_or_else(|| FileError("the table has no such column".to_owned()))?;
        let mut values = Vec::new();
        let rows = RowIndex::new(0)..RowIndex::new(self.rows);
        let read = scan(&*self.source, &[*at], rows, |page| {
            values.extend_from_slice(page.numbers(*at).unwrap_or_default());
            ControlFlow::Continue(())
        });
        read.map_err(|error| FileError(error.to_string()))?;
        Ok(values)
    }
}
