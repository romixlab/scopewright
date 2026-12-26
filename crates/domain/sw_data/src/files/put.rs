//! Files taken in.

use super::check_new;
use super::media::{LOOKED_AT_MAX, media_type};
use crate::tables::{check_kept, store_error};
use eventfull_core::{
    Actor, CallOwned, EditPathsOwned, EntryRef, PathBlobOwned, PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned,
};
use eventfull_store::{BlobWriter, CallMadeError, Store};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::{DataRoot, LimitError};
use sw_data_api::{DataError, DiskError, NewPartOwned, PartContentOwned, PathError};
use ww_si::Bytes;

/// Most files of one project that callers give at once.
pub const PUTS_MAX: usize = 8;

/// A file on its way into a project, a part at a time. Nothing is at its path until [finish](Self::finish); dropped before,
/// it leaves nothing that is listed.
#[derive(Debug)]
pub struct FileWriter {
    store: Arc<Store>,
    writer: BlobWriter,
    path: String,
    replace: bool,
    /// The bytes that say what it is.
    first: Vec<u8>,
}

impl FileWriter {
    /// Begins a file that will lie at `path` of `store`, in the place of what is there with `replace`.
    ///
    /// # Errors
    ///
    /// [PathError::Malformed] for a path with a name no file may have, [PathError::WrongRoot] for one not under `files/`,
    /// [PathError::Taken] for one in use without `replace`, [PathError::Dropping] in a session that drops its oldest.
    pub fn begin(store: &Arc<Store>, path: &str, replace: bool) -> Result<Self, DataError> {
        if check_new(path)? != DataRoot::Files {
            return Err(DataError::Path { why: PathError::WrongRoot });
        }
        check_kept(store)?;
        if !replace && store.path_value(path).is_some() {
            return Err(taken());
        }
        Ok(Self {
            store: Arc::clone(store),
            writer: store.blob_writer(),
            path: path.to_owned(),
            replace,
            first: Vec::new(),
        })
    }

    /// Adds `part`, of any length.
    ///
    /// # Errors
    ///
    /// The project takes no more bytes, or no more files at once; the file is then given up.
    pub fn write(&mut self, part: &[u8]) -> Result<(), DataError> {
        let looks_at = LOOKED_AT_MAX.saturating_sub(self.first.len()).min(part.len());
        self.first.extend_from_slice(part.get(..looks_at).unwrap_or_default());
        self.writer.write(part).map_err(|error| store_error(&error))
    }

    /// The bytes written until now.
    #[must_use]
    pub fn written(&self) -> Bytes<u64> {
        self.writer.written()
    }

    /// Puts the file at its path, by one entry of `by`, which one undo takes back.
    ///
    /// # Errors
    ///
    /// [PathError::Taken] where something came to the path since the file was begun, without `replace`.
    pub fn finish(self, by: Actor) -> Result<EntryRef, DataError> {
        let media_type = media_type(&self.path, &self.first).to_owned();
        let blob = self.writer.finish().map_err(|error| store_error(&error))?;
        let (path, replace) = (self.path, self.replace);
        let made = self.store.call_made_as(by, |model, _| {
            if !replace && model.state.paths.contains_key(&path) {
                return Err(taken());
            }
            let content = PathContentOwned::Blob(PathBlobOwned { blob, media_type: Some(media_type) });
            let value = PathValueOwned { content, runs: Vec::new(), blobs: Vec::new() };
            let put = PutPathOwned { path, value, moved_from: None };
            Ok(CallOwned::EditPaths(EditPathsOwned { edits: vec![PathEditOwned::Put(put)] }))
        });
        made.map_err(|error| match error {
            CallMadeError::Maker(error) => error,
            CallMadeError::Store(error) => store_error(&error),
        })
    }
}

fn taken() -> DataError {
    DataError::Path { why: PathError::Taken }
}

type Put = Arc<Mutex<Option<FileWriter>>>;

/// The files of one project that callers give in parts, each by the connection that began it.
pub struct Puts {
    store: Arc<Store>,
    open: Mutex<BTreeMap<(u64, String), Put>>,
}

/// What a part made of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// Where the next part begins.
    pub next: Bytes<u64>,
    /// The entry that put the file at its path, after its last part.
    pub entry: Option<EntryRef>,
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().expect("a call that panicked while it took a part left the file half done")
}

impl Puts {
    /// The files that go into the project `store`.
    #[must_use]
    pub fn new(store: &Arc<Store>) -> Self {
        Self { store: Arc::clone(store), open: Mutex::default() }
    }

    /// Whether these go into the project `store`.
    #[must_use]
    pub fn is_of(&self, store: &Arc<Store>) -> bool {
        Arc::ptr_eq(&self.store, store)
    }

    /// Takes the next `part` of a file from `connection`, which acts as `by`. A part that begins at 0 begins the file, also
    /// one that this connection gave a part of before.
    ///
    /// # Errors
    ///
    /// As [FileWriter]'s, after which the file is begun anew; [DiskError::NotNext] with where the next part begins, and
    /// [LimitError::TooMany] for more than [PUTS_MAX] files at once, both of which change nothing.
    pub fn take(&self, connection: u64, by: Actor, part: &NewPartOwned) -> Result<Taken, DataError> {
        let key = (connection, part.path.0.to_string());
        let put = self.put(&key, part)?;
        let mut held = locked(&put);
        let Some(writer) = held.as_mut() else {
            return Err(not_next(Bytes::new(0)));
        };
        let has = writer.written();
        if part.at != has {
            return Err(not_next(has));
        }
        let taken = Self::add(&mut held, by, part);
        if held.is_none() {
            self.forget(&key, &put);
        }
        taken
    }

    /// Adds `part` to what is `held`, which is given up by an error and over with the last part.
    fn add(held: &mut Option<FileWriter>, by: Actor, part: &NewPartOwned) -> Result<Taken, DataError> {
        let mut writer = held.take().expect("the file was found");
        writer.write(match &part.content {
            PartContentOwned::Bytes(bytes) => bytes,
            PartContentOwned::Text(text) => text.as_bytes(),
            PartContentOwned::Unknown(_) => return Err(DataError::Disk { why: DiskError::NoText }),
        })?;
        let next = writer.written();
        if part.is_last {
            return Ok(Taken { next, entry: Some(writer.finish(by)?) });
        }
        *held = Some(writer);
        Ok(Taken { next, entry: None })
    }

    /// The file `key` names, begun anew by a part at 0.
    fn put(&self, key: &(u64, String), part: &NewPartOwned) -> Result<Put, DataError> {
        let mut open = locked(&self.open);
        if part.at != Bytes::new(0) {
            return open.get(key).cloned().ok_or_else(|| not_next(Bytes::new(0)));
        }
        if open.len() >= PUTS_MAX && !open.contains_key(key) {
            return Err(DataError::Limit { limit: LimitError::TooMany { max: PUTS_MAX as u32 } });
        }
        let begun = FileWriter::begin(&self.store, &key.1, part.replace)?;
        let put = Arc::new(Mutex::new(Some(begun)));
        open.insert(key.clone(), Arc::clone(&put));
        Ok(put)
    }

    /// Gives up the files of the connections that are not `there` any more: nothing of them is listed.
    pub fn end_gone(&self, there: impl Fn(u64) -> bool) {
        locked(&self.open).retain(|(connection, _), _| there(*connection));
    }

    /// Lets the file go, unless it was begun anew.
    fn forget(&self, key: &(u64, String), put: &Put) {
        let mut open = locked(&self.open);
        if open.get(key).is_some_and(|there| Arc::ptr_eq(there, put)) {
            open.remove(key);
        }
    }
}

fn not_next(next: Bytes<u64>) -> DataError {
    DataError::Disk { why: DiskError::NotNext { next } }
}
