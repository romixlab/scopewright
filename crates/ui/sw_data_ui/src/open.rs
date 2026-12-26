//! What is open in a tile of the page: a table, a grid or a file, where it lies and where its content is read from.

use eventfull_dataset::{GridSource, TableSource};
use eventfull_dataset_view::Limits;
use std::fmt;
use std::sync::Arc;
use sw_api::sw_api_types::DataRefOwned;
use ww_si::Bytes;

/// The last part of the path of `at`: `efficiency` for `data/regulator/efficiency`. A name comes from whoever made the
/// entry, so it is shown through [sw_panels::shown].
pub(crate) fn name_of(at: &DataRefOwned) -> String {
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

/// Where the bytes of a file are read from, a part at a time.
pub trait FileSource: Send + Sync {
    /// At most `most` bytes from the byte `from` on, 0 the first; fewer at the end, none after it. It may wait for a
    /// disk. The error is a sentence for the person.
    ///
    /// A part far into a file may take as long as all parts before it: a project keeps a file in one piece that is
    /// read from its start. So a viewer asks for what it shows and no more.
    fn read(&self, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String>;

    /// The file of the same project that a text in this one names by the path `path`, such as the picture
    /// `setup/photo.jpg` of a note; `None` where the project has none. It never leads out of the project.
    fn beside(&self, _path: &str) -> Option<OpenFile> {
        None
    }
}

/// A file open in a tile; a clone is the same file.
#[derive(Clone)]
pub struct OpenFile {
    /// Where it lies.
    pub at: DataRefOwned,
    /// What its first bytes say it is, whatever its name ends in: `image/png`, `text/markdown`.
    pub media_type: String,
    /// How long it is.
    pub size: Bytes<u64>,
    /// Its bytes.
    pub source: Arc<dyn FileSource>,
}

impl OpenFile {
    /// Its name, as a tile's title shows it: `photo.jpg`.
    pub fn name(&self) -> String {
        name_of(&self.at)
    }
}

impl fmt::Debug for OpenFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("OpenFile");
        shown
            .field("at", &self.at)
            .field("media_type", &self.media_type)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// A column being dragged by its head: egui's drag payload, set by the head and taken by an axis of a plot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraggedColumn {
    /// The table it is of; an axis of another table's plot does not take it.
    pub table: DataRefOwned,
    /// Its name.
    pub column: String,
}
