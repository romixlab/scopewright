//! The tables of a project, for the menus that take a column of one.

use eventfull_core::PathContentOwned;
use eventfull_dataset::stored::{DatasetOwned, StoredColumnOwned, StoredKindOwned, StoredRoleOwned};
use eventfull_dataset::{Column, ColumnKind, Role};
use eventfull_store::Store;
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
