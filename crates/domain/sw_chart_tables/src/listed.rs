//! The other tables of a project, for the menus that take a column of one: listed, and opened.

use crate::stored;
use eventfull_core::{PathContentOwned, RunId};
use eventfull_dataset::stored::{DatasetOwned, StoredColumnOwned, StoredKindOwned, StoredRoleOwned};
use eventfull_dataset::{Column, ColumnKind, Role, TableSource};
use eventfull_store::Store;
use std::sync::Arc;
use ww_si::Count;

/// The most entries of a project that are looked at.
pub const LISTED_MAX: u32 = 1_000;

/// A table of a project, as its entry describes it: it is not opened.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// Where it lies.
    pub path: String,
    /// Its columns. One that holds no numbers is a text here, whatever it is.
    pub columns: Vec<Column>,
}

/// The tables of `store` below `folder` by path, of its first [LISTED_MAX] entries, and whether there are more entries.
pub fn listed(store: &Store, folder: &str) -> (Vec<Listed>, bool) {
    let page = store.paths_below(folder, None, Count::new(LISTED_MAX));
    let table = |path: String| {
        let PathContentOwned::Typed(item) = store.path_value(&path)?.content else {
            return None;
        };
        let Ok(DatasetOwned::Table(table)) = DatasetOwned::from_item(&item) else {
            return None;
        };
        Some(Listed { path, columns: table.columns.iter().map(column).collect() })
    };
    (page.paths.into_iter().filter_map(table).collect(), page.more)
}

fn column(stored: &StoredColumnOwned) -> Column {
    let column = match stored.kind {
        StoredKindOwned::Number => Column::number(&stored.name, &stored.unit),
        _ => Column::new(&stored.name, ColumnKind::Text),
    };
    column.role(match &stored.role {
        StoredRoleOwned::Independent => Role::Independent,
        StoredRoleOwned::ErrorOf(of) => Role::ErrorOf(of.clone()),
        StoredRoleOwned::Label => Role::Label,
        StoredRoleOwned::Measured | StoredRoleOwned::Unknown(_) => Role::Measured,
    })
}

/// Another table of a project, opened.
#[derive(Clone)]
pub struct Other {
    /// Where it lies.
    pub path: String,
    /// The table, or why it can't be read.
    pub table: Result<Arc<dyn TableSource>, String>,
    /// The runs that hold it, none where no project is open; `None` where the project has nothing at the path.
    runs: Option<Vec<RunId>>,
}

impl Other {
    /// The table at `path` of `store`; without a store none can be read. It reads the disk.
    pub fn open(store: Option<&Store>, path: String) -> Self {
        let Some(store) = store else {
            let table = Err("no project is open to look for another table in".to_owned());
            return Self { path, table, runs: Some(Vec::new()) };
        };
        let runs = store.path_value(&path).map(|value| value.runs);
        let table = stored(store, &path).map_err(|why| why.to_string());
        Self { path, table, runs }
    }

    /// Whether the project has nothing at the path any more.
    pub fn is_gone(&self) -> bool {
        self.runs.is_none()
    }

    /// Whether `before` holds the same rows: whoever read it need not read again.
    pub fn is_as(&self, before: &Self) -> bool {
        let is_same = |(now, was): (&Arc<dyn TableSource>, &Arc<dyn TableSource>)| {
            now.row_count() == was.row_count() && now.state() == was.state() && now.columns() == was.columns()
        };
        let tables = self.table.as_ref().ok().zip(before.table.as_ref().ok());
        self.path == before.path && self.runs == before.runs && tables.is_some_and(is_same)
    }
}
