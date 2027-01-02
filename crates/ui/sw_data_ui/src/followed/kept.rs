//! The bytes of a file, for its viewer: one of a project, or one of a folder.

use crate::file::{FileSource, OpenFile};
use eventfull_core::{BlobRef, PathContentOwned, PathValueOwned};
use eventfull_store::Store;
use std::sync::{Arc, Weak};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot};
use sw_api::sw_data_api::{DataError, FilePartOwned, PartContentOwned, PartWanted};
use sw_data::files::{Reads, StoredFile};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The bytes that `value` holds, where it is a file.
pub(super) fn blob_of(value: &PathValueOwned) -> Option<BlobRef> {
    match &value.content {
        PathContentOwned::Blob(kept) => Some(kept.blob),
        PathContentOwned::Typed(_) | PathContentOwned::Unknown(_) => None,
    }
}

/// The file at `path` of `store`, the project of `place`; `None` where no file lies.
pub(super) fn open(store: &Arc<Store>, reads: &Arc<Reads>, (place, path): (&DataPlaceOwned, &str)) -> Option<OpenFile> {
    let value = store.path_value(path)?;
    let PathContentOwned::Blob(kept) = value.content else { return None };
    let at = DataRefOwned {
        place: place.clone(),
        path: DataPathOwned(MaxLen::new(path.to_owned()).ok()?),
    };
    Some(OpenFile {
        at: at.clone(),
        media_type: kept.media_type.unwrap_or_default(),
        size: Bytes::new(kept.blob.len),
        source: Arc::new(Kept {
            store: Arc::downgrade(store),
            reads: Arc::clone(reads),
            at,
            blob: kept.blob,
        }),
    })
}

/// A file of a project as it was opened. A tile that shows it does not keep the project open.
struct Kept {
    store: Weak<Store>,
    reads: Arc<Reads>,
    at: DataRefOwned,
    /// Its bytes: all parts of a read are of them, also where another file is put at the path meanwhile.
    blob: BlobRef,
}

impl FileSource for Kept {
    fn read(&self, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String> {
        let store = self.store.upgrade().ok_or("Its project was closed")?;
        let file = StoredFile::new(&store, self.blob);
        bytes(from, most, |wanted| self.reads.part_of(&file, &self.at, wanted))
    }

    fn beside(&self, path: &str) -> Option<OpenFile> {
        let path = beside(self.at.path.0.as_str(), path)?;
        open(&self.store.upgrade()?, &self.reads, (&self.at.place, &path))
    }
}

/// At most `most` bytes from `from` on, of the file that `part` gives in parts.
fn bytes(from: Bytes<u64>, most: Bytes<u32>, part: impl Fn(PartWanted) -> Result<FilePartOwned, DataError>) -> Result<Vec<u8>, String> {
    let most = usize::try_from(most.get()).unwrap_or(usize::MAX);
    let mut read = Vec::new();
    while read.len() < most {
        let next = from.get().saturating_add(read.len() as u64);
        let part = part(PartWanted::BytesFrom(Bytes::new(next))).map_err(|why| why.to_string())?;
        let PartContentOwned::Bytes(bytes) = part.content else {
            return Err("Its bytes were not given".to_owned());
        };
        if bytes.is_empty() {
            break;
        }
        let room = most.saturating_sub(read.len());
        read.extend(bytes.iter().copied().take(room));
    }
    Ok(read)
}

/// What a script is told to be: a file does not say it.
const SCRIPT: &str = "text/x-script";

/// The file `at` of another place, read from `source`.
pub(super) fn of_place(source: Source, reads: &Arc<Reads>, at: &DataRefOwned) -> Result<OpenFile, DataError> {
    let first = reads.part_of(source.as_ref(), at, PartWanted::BytesFrom(Bytes::new(0)))?;
    let is_script = at.path.0.starts_with(DataRoot::Scripts.prefix());
    Ok(OpenFile {
        at: at.clone(),
        media_type: if is_script {
            SCRIPT.to_owned()
        } else {
            first.media_type.to_string()
        },
        size: source.size(),
        source: Arc::new(OfPlace { source, reads: Arc::clone(reads), at: at.clone() }),
    })
}

/// What a file of another place is read from.
pub(super) type Source = Arc<dyn sw_data::files::FileSource + Send + Sync>;

/// A file of another place. It names no other: a folder attached is no project.
struct OfPlace {
    source: Source,
    reads: Arc<Reads>,
    at: DataRefOwned,
}

impl FileSource for OfPlace {
    fn read(&self, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String> {
        bytes(from, most, |wanted| self.reads.part_of(self.source.as_ref(), &self.at, wanted))
    }
}

/// The path that a text in the file at `of` names by `path`, from its folder on; `None` for one that leads out of the files.
fn beside(of: &str, path: &str) -> Option<String> {
    let (root, own) = DataRoot::split(of)?;
    let mut parts: Vec<&str> = own.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(format!("{}{}", root.prefix(), parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::{beside, open};
    use eventfull_core::{Actor, ActorId};
    use eventfull_store::{Store, StoreOptions};
    use std::sync::Arc;
    use sw_api::sw_api_types::DataPlaceOwned;
    use sw_data::files::{FileWriter, Reads};
    use ww_si::Bytes;

    #[test]
    fn a_file_is_read_as_it_was_opened_when_a_longer_one_takes_its_place() {
        let root = tempfile::tempdir().expect("scratch");
        let store = Arc::new(Store::open(&root.path().join("p.wwt"), StoreOptions::deterministic()).expect("a project"));
        let put = |text: &[u8]| {
            let mut file = FileWriter::begin(&store, "files/panel.kdl", true).expect("a good path");
            file.write(text).expect("written");
            file.finish(Actor { id: ActorId(1), session: 0 }, None).expect("listed");
        };
        put(b"one {\n}\n");
        let file = open(&store, &Arc::new(Reads::default()), (&DataPlaceOwned::Project, "files/panel.kdl")).expect("a file");
        let start = file.source.read(Bytes::new(0), Bytes::new(5)).expect("read");
        put(b"one {\n    two\n}\n");
        let rest = file.source.read(Bytes::new(5), Bytes::new(100)).expect("read");
        assert_eq!([start, rest].concat(), b"one {\n}\n", "no byte of the other file");
    }

    #[test]
    fn a_text_names_files_of_the_project_alone() {
        let of = "files/bench/first run.md";
        assert_eq!(beside(of, "photo.jpg").as_deref(), Some("files/bench/photo.jpg"));
        assert_eq!(beside(of, "./setup/a.png").as_deref(), Some("files/bench/setup/a.png"));
        assert_eq!(beside(of, "../b.png").as_deref(), Some("files/b.png"));
        assert_eq!(beside(of, "../../data/gain"), None, "above the files is nothing");
    }
}
