//! What is open in a tile of the page: a table or a grid, where it lies and where its content is read from.

use eventfull_dataset::{GridSource, TableSource};
use eventfull_dataset_view::Limits;
use std::fmt;
use std::sync::Arc;
use sw_api::sw_api_types::DataRefOwned;

/// The last part of the path of `at`: `efficiency` for `data/regulator/efficiency`. A name comes from whoever made the
/// entry, so it is shown through [sw_panels::shown].
pub fn name_of(at: &DataRefOwned) -> String {
    let path: &str = &at.path.0;
    sw_panels::shown(path.rsplit('/').next().unwrap_or(path))
}

/// A table open in a tile.
///
/// A clone is the same table, not a copy of its rows. Its rows and its plot name it by `at`, so what is picked in one
/// ([Picked](crate::Picked)) shows in the other.
#[derive(Clone)]
pub struct OpenTable {
    /// Where it lies.
    pub at: DataRefOwned,
    /// Its rows. A read may wait for a disk, so it goes through a [Reading](crate::reading::Reading), never through the
    /// frame; [columns](TableSource::columns), [conditions](TableSource::conditions), [row_count](TableSource::row_count)
    /// and [state](TableSource::state) never wait.
    pub source: Arc<dyn TableSource>,
    /// The limits and masks it carries; none for most tables.
    pub limits: Arc<Limits>,
}

impl OpenTable {
    /// The table at `at`, read from `source`, without limits.
    pub fn new(at: DataRefOwned, source: Arc<dyn TableSource>) -> Self {
        Self { at, source, limits: Arc::new(Limits::default()) }
    }

    /// The same table with `limits`.
    #[must_use]
    pub fn with_limits(self, limits: Limits) -> Self {
        Self { limits: Arc::new(limits), ..self }
    }

    /// Its name, as a tile's title shows it: `efficiency`.
    pub fn name(&self) -> String {
        name_of(&self.at)
    }
}

impl fmt::Debug for OpenTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenTable")
            .field("at", &self.at)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// A grid open in a tile; a clone is the same grid.
#[derive(Clone)]
pub struct OpenGrid {
    /// Where it lies.
    pub at: DataRefOwned,
    /// Its cells, read as [OpenTable::source] is.
    pub source: Arc<dyn GridSource>,
}

impl OpenGrid {
    /// The grid at `at`, read from `source`.
    pub fn new(at: DataRefOwned, source: Arc<dyn GridSource>) -> Self {
        Self { at, source }
    }

    /// Its name, as a tile's title shows it.
    pub fn name(&self) -> String {
        name_of(&self.at)
    }
}

impl fmt::Debug for OpenGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenGrid").field("at", &self.at).finish_non_exhaustive()
    }
}
