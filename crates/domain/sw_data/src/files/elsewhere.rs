//! An entry of another place than the project, for the app itself to show (DATA-8).

use super::FileSource;
use eventfull_store::Store;
use std::sync::Arc;

/// An entry of this PC, or of a place attached, open to read.
#[derive(Clone)]
pub enum Elsewhere {
    /// At a path of a project file.
    Stored {
        /// The project, open to read as long as this is held.
        store: Arc<Store>,
        /// Its path in there, which may be another than that in the place.
        path: String,
    },
    /// A file, or a text that is told as one.
    File(Arc<dyn FileSource + Send + Sync>),
}

impl core::fmt::Debug for Elsewhere {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stored { path, .. } => f.debug_struct("Stored").field("path", path).finish_non_exhaustive(),
            Self::File(file) => f.debug_tuple("File").field(&file.key()).finish(),
        }
    }
}
