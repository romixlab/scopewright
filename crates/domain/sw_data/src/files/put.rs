//! Files taken in.

use super::media::{LOOKED_AT_MAX, media_type};
use super::{check_new, locked};
use crate::tables::{check_kept, store_error};
use eventfull_core::{
    Actor, CallOwned, EditPathsOwned, EntryRef, PathBlobOwned, PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned,
};
use eventfull_store::{BlobWriter, CallMadeError, Store};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::{DataRoot, LimitError};
use sw_data_api::{DataError, DiskError, NewPartOwned, PartContentOwned, PathError};
use ww_si::Bytes;

/// Most files of one project that agents, tools and scripts give at once.
pub const PUTS_MAX: usize = 32;
/// Most files one connection gives at once, so that none keeps the others out.
pub const PUTS_OF_ONE_MAX: usize = 8;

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

/// A file begun: `None` once it is over.
type Put = Arc<Mutex<Option<Begun>>>;

/// A file on its way in. Its bytes count as given up when it goes before it is listed.
struct Begun {
    /// Taken out as the file is finished.
    writer: Option<FileWriter>,
    /// The person let it go below the room to keep.
    may_fill: bool,
    given_up: Arc<AtomicU64>,
}

impl Begun {
    fn writer(&mut self) -> &mut FileWriter {
        self.writer.as_mut().expect("the writer goes with the file")
    }

    /// Puts the file at its path.
    fn finish(mut self, by: Actor) -> Result<EntryRef, DataError> {
        let writer = self.writer.take().expect("the writer goes with the file");
        let bytes = writer.written().get();
        let made = writer.finish(by);
        if made.is_err() {
            self.given_up.fetch_add(bytes, Ordering::Relaxed);
        }
        made
    }
}

impl Drop for Begun {
    fn drop(&mut self) {
        if let Some(writer) = &self.writer {
            self.given_up.fetch_add(writer.written().get(), Ordering::Relaxed);
        }
    }
}

/// A file begun, and by whom.
struct Slot {
    put: Put,
    is_a_persons: bool,
}

/// Who gives a part.
#[derive(Debug, Clone, Copy)]
pub struct Giver {
    /// Their connection.
    pub connection: u64,
    /// Whether it is a person's: what others give at once never keeps theirs out.
    pub is_person: bool,
}

/// The room on the drive as a part comes.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// The bytes free; `None` where the system does not tell.
    pub free: Option<Bytes<u64>>,
    /// Those that stay free.
    pub keep: Bytes<u64>,
    /// Whether the person let this file have them too.
    pub is_let: bool,
}

impl Room {
    /// Refuses `part` where it takes of what stays free.
    fn takes(self, part: &NewPartOwned) -> Result<(), DataError> {
        if self.is_let {
            return Ok(());
        }
        crate::disk::room(self.free, self.keep, super::adds(part))
    }
}

/// The files of one project that callers give in parts, each by the connection that began it.
pub struct Puts {
    store: Arc<Store>,
    open: Mutex<BTreeMap<(u64, String), Slot>>,
    given_up: Arc<AtomicU64>,
}

/// What a part made of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// Where the next part begins.
    pub next: Bytes<u64>,
    /// The entry that put the file at its path, after its last part.
    pub entry: Option<EntryRef>,
}

impl Puts {
    /// The files that go into the project `store`.
    #[must_use]
    pub fn new(store: &Arc<Store>) -> Self {
        Self {
            store: Arc::clone(store),
            open: Mutex::default(),
            given_up: Arc::default(),
        }
    }

    /// Whether these go into the project `store`.
    #[must_use]
    pub fn is_of(&self, store: &Arc<Store>) -> bool {
        Arc::ptr_eq(&self.store, store)
    }

    /// The bytes of files begun and not finished, which the project holds and lists nowhere.
    #[must_use]
    pub fn given_up(&self) -> Bytes<u64> {
        Bytes::new(self.given_up.load(Ordering::Relaxed))
    }

    /// Whether the person let the file at `path` that `connection` began have the room to keep.
    #[must_use]
    pub fn may_fill(&self, connection: u64, path: &str) -> bool {
        let put = locked(&self.open).get(&(connection, path.to_owned())).map(|slot| Arc::clone(&slot.put));
        put.is_some_and(|put| locked(&put).as_ref().is_some_and(|begun| begun.may_fill))
    }

    /// Takes the next `part` of a file from `giver`, who acts as `by`, into `room`. A part that begins at 0 begins the file,
    /// also one that this connection gave a part of before.
    ///
    /// # Errors
    ///
    /// As [FileWriter]'s, after which the file is begun anew. These change nothing: [DiskError::NotNext] with where the next
    /// part begins, [DiskError::OtherReplace] for a part that says otherwise than the first, [DiskError::NoRoom], and
    /// [LimitError::TooMany] for more than [PUTS_OF_ONE_MAX] files at once of one connection, or [PUTS_MAX] of all who are
    /// no person.
    pub fn take(&self, giver: Giver, by: Actor, part: &NewPartOwned, room: Room) -> Result<Taken, DataError> {
        let key = (giver.connection, part.path.0.to_string());
        if part.at == Bytes::new(0) {
            // before it is begun, which would give up the one there
            room.takes(part)?;
        }
        let put = self.put(&key, giver, part)?;
        let mut held = locked(&put);
        let Some(begun) = held.as_mut() else {
            return Err(not_next(Bytes::new(0)));
        };
        let has = begun.writer().written();
        if part.at != has {
            return Err(not_next(has));
        }
        if part.replace != begun.writer().replace {
            return Err(DataError::Disk { why: DiskError::OtherReplace });
        }
        begun.may_fill |= room.is_let;
        Room { is_let: begun.may_fill, ..room }.takes(part)?;
        let taken = Self::add(&mut held, by, part);
        if held.is_none() {
            self.forget(&key, &put);
        }
        taken
    }

    /// Adds `part` to what is `held`, which is given up by an error and over with the last part.
    fn add(held: &mut Option<Begun>, by: Actor, part: &NewPartOwned) -> Result<Taken, DataError> {
        // out of its place while it writes: a panic in here gives the file up too
        let mut begun = held.take().expect("the file was found");
        begun.writer().write(match &part.content {
            PartContentOwned::Bytes(bytes) => bytes,
            PartContentOwned::Text(text) => text.as_bytes(),
            PartContentOwned::Unknown(_) => return Err(DataError::Disk { why: DiskError::NoText }),
        })?;
        let next = begun.writer().written();
        if part.is_last {
            return Ok(Taken { next, entry: Some(begun.finish(by)?) });
        }
        *held = Some(begun);
        Ok(Taken { next, entry: None })
    }

    /// The file `key` names, begun anew by a part at 0.
    fn put(&self, key: &(u64, String), giver: Giver, part: &NewPartOwned) -> Result<Put, DataError> {
        let mut open = locked(&self.open);
        if part.at != Bytes::new(0) {
            return open.get(key).map(|slot| Arc::clone(&slot.put)).ok_or_else(|| not_next(Bytes::new(0)));
        }
        if !open.contains_key(key) {
            let own = open.keys().filter(|(connection, _)| *connection == key.0).count();
            let others = if giver.is_person {
                0
            } else {
                open.values().filter(|slot| !slot.is_a_persons).count()
            };
            let full = [(others, PUTS_MAX), (own, PUTS_OF_ONE_MAX)].into_iter().find(|(there, max)| there >= max);
            if let Some((_, max)) = full {
                return Err(DataError::Limit { limit: LimitError::TooMany { max: max as u32 } });
            }
        }
        let begun = Begun {
            writer: Some(FileWriter::begin(&self.store, &key.1, part.replace)?),
            may_fill: false,
            given_up: Arc::clone(&self.given_up),
        };
        let put = Arc::new(Mutex::new(Some(begun)));
        let slot = Slot { put: Arc::clone(&put), is_a_persons: giver.is_person };
        open.insert(key.clone(), slot);
        Ok(put)
    }

    /// Gives up the files of the connections that are not `there` any more: nothing of them is listed.
    pub fn end_gone(&self, there: impl Fn(u64) -> bool) {
        locked(&self.open).retain(|(connection, _), _| there(*connection));
    }

    /// Lets the file go, unless it was begun anew.
    fn forget(&self, key: &(u64, String), put: &Put) {
        let mut open = locked(&self.open);
        if open.get(key).is_some_and(|there| Arc::ptr_eq(&there.put, put)) {
            open.remove(key);
        }
    }
}

fn not_next(next: Bytes<u64>) -> DataError {
    DataError::Disk { why: DiskError::NotNext { next } }
}
