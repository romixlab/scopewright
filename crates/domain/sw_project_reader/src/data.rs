//! What lies on the Data page of a project: its tables, grids, pictures and files by path.

use crate::{Lost, Named, ProjectError};
use eventfull_core::{BlobRef, PathContentOwned, PathValueOwned};
use eventfull_dataset::stored::DatasetOwned;
use eventfull_store::Store;
use std::sync::Arc;
use sw_api_types::DataRoot;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most entries one read lists.
pub const ENTRIES_MAX: usize = 1 << 20;
/// Most bytes of a file one read gives.
pub const FILE_BYTES_MAX: u64 = 1 << 32;
/// How many paths are taken from the store at once.
const PATHS_AT_ONCE: Count<Item, u32> = Count::new(1024);
/// What the media type of a picture starts with.
const PICTURE: &str = "image/";

/// What an [Entry] is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// Rows and columns.
    Table,
    /// Cells along axes.
    Grid,
    /// A file whose first bytes say it is a picture.
    Picture,
    /// Any other file.
    File,
    /// Its description does not read, and why.
    Unreadable(String),
}

/// One thing on the Data page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its path: `data/sweeps/gain`, `files/bench.jpg`.
    pub path: String,
    /// What it is.
    pub kind: EntryKind,
}

/// A file kept in a project.
#[derive(Clone)]
pub struct File {
    store: Arc<Store>,
    blob: BlobRef,
    media_type: Option<String>,
}

impl core::fmt::Debug for File {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("File")
            .field("size", &self.size())
            .field("media_type", &self.media_type)
            .finish_non_exhaustive()
    }
}

/// Every entry of `store`, by path.
pub(crate) fn entries(store: &Store) -> Result<Vec<Entry>, ProjectError> {
    let mut all = Vec::new();
    for root in [DataRoot::Data, DataRoot::Files] {
        let mut after: Option<String> = None;
        loop {
            let page = store.paths_below(root.prefix(), after.as_deref(), PATHS_AT_ONCE);
            if all.len().saturating_add(page.paths.len()) > ENTRIES_MAX {
                return Err(ProjectError::TooMuch { what: "entries", max: ENTRIES_MAX as u64 });
            }
            after = page.paths.last().cloned();
            let entry = |path: String| store.path_value(&path).map(|value| Entry { kind: kind_of(root, &value), path });
            all.extend(page.paths.into_iter().filter_map(entry));
            if !page.more || after.is_none() {
                break;
            }
        }
    }
    Ok(all)
}

/// The entry of `store` at `path`.
///
/// # Errors
///
/// As [value_at].
pub(crate) fn entry(store: &Store, path: &str) -> Result<Entry, ProjectError> {
    let value = value_at(store, path)?;
    let kind = match DataRoot::split(path) {
        Some((root, _)) => kind_of(root, &value),
        None => EntryKind::Unreadable("its path is none of the Data page".to_owned()),
    };
    Ok(Entry { path: path.to_owned(), kind })
}

fn kind_of(root: DataRoot, value: &PathValueOwned) -> EntryKind {
    match (root, &value.content) {
        (DataRoot::Files, PathContentOwned::Blob(file)) if file.media_type.as_deref().is_some_and(|of| of.starts_with(PICTURE)) => {
            EntryKind::Picture
        }
        (DataRoot::Files, PathContentOwned::Blob(_)) => EntryKind::File,
        (DataRoot::Data, PathContentOwned::Typed(item)) => match DatasetOwned::from_item(item) {
            Ok(DatasetOwned::Table(_)) => EntryKind::Table,
            Ok(DatasetOwned::Grid(_)) => EntryKind::Grid,
            Ok(DatasetOwned::Unknown(_)) => EntryKind::Unreadable("a newer version wrote it".to_owned()),
            Err(error) => EntryKind::Unreadable(error.to_string()),
        },
        _ => EntryKind::Unreadable("what lies at its path is of another kind".to_owned()),
    }
}

/// What lies at `path` of `store`.
///
/// # Errors
///
/// [ProjectError::Name] when nothing does.
pub(crate) fn value_at(store: &Store, path: &str) -> Result<PathValueOwned, ProjectError> {
    let nothing = || Named {
        what: "entry",
        name: path.to_owned(),
        count: 0,
        others: vec!["those project.data lists".to_owned()],
        lost: Lost::default(),
    };
    Ok(store.path_value(path).ok_or_else(nothing)?)
}

impl File {
    pub(crate) fn open(store: &Arc<Store>, path: &str) -> Result<Self, ProjectError> {
        match value_at(store, path)?.content {
            PathContentOwned::Blob(file) => Ok(Self {
                store: Arc::clone(store),
                blob: file.blob,
                media_type: file.media_type,
            }),
            _ => Err(ProjectError::Refused(format!("{path:?} is no file"))),
        }
    }

    /// How many bytes it has.
    pub fn size(&self) -> Bytes<u64> {
        Bytes::new(self.blob.len)
    }

    /// What its first bytes say it is: `image/jpeg`; none where that was not kept.
    pub fn media_type(&self) -> Option<&str> {
        self.media_type.as_deref()
    }

    /// The room its bytes take.
    ///
    /// # Errors
    ///
    /// [ProjectError::TooMuch] for more than [FILE_BYTES_MAX].
    pub fn room(&self) -> Result<usize, ProjectError> {
        let room = usize::try_from(self.blob.len).ok().filter(|_| self.blob.len <= FILE_BYTES_MAX);
        room.ok_or(ProjectError::TooMuch { what: "bytes of a file", max: FILE_BYTES_MAX })
    }

    /// Reads all of it into `bytes`, checked against its hash.
    ///
    /// # Errors
    ///
    /// [ProjectError::Store] when a part does not read or is not what was kept, [ProjectError::Refused] unless `bytes` has
    /// [Self::room].
    pub fn read_into(&self, bytes: &mut [u8]) -> Result<(), ProjectError> {
        if bytes.len() != self.room()? {
            return Err(ProjectError::Refused(format!("the file has {} bytes", self.blob.len)));
        }
        let mut reader = self.store.blob_reader(&self.blob)?;
        let mut rest = bytes;
        while let Some(part) = reader.next_part()? {
            let more = || ProjectError::Damaged("the file holds more bytes than it says".to_owned());
            let (now, later) = rest.split_at_mut_checked(part.len()).ok_or_else(more)?;
            now.copy_from_slice(part);
            rest = later;
        }
        if rest.is_empty() {
            Ok(())
        } else {
            Err(ProjectError::Damaged("the file holds fewer bytes than it says".to_owned()))
        }
    }
}
