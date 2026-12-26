//! The bytes of a file of the project, for its viewer.

use crate::open::{FileSource, OpenFile};
use eventfull_core::{BlobRef, PathContentOwned, PathValueOwned};
use eventfull_store::Store;
use std::sync::{Arc, Weak};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot};
use sw_api::sw_data_api::{PartContentOwned, PartWanted};
use sw_data::files::Reads;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The bytes that `value` holds, where it is a file.
pub(super) fn blob_of(value: &PathValueOwned) -> Option<BlobRef> {
    match &value.content {
        PathContentOwned::Blob(kept) => Some(kept.blob),
        PathContentOwned::Typed(_) | PathContentOwned::Unknown(_) => None,
    }
}

/// The file at `path` of `store`; `None` where no file lies.
pub(super) fn open(store: &Arc<Store>, reads: &Arc<Reads>, path: &str) -> Option<OpenFile> {
    let value = store.path_value(path)?;
    let PathContentOwned::Blob(kept) = value.content else { return None };
    let at = DataRefOwned {
        place: DataPlaceOwned::Project,
        path: DataPathOwned(MaxLen::new(path.to_owned()).ok()?),
    };
    Some(OpenFile {
        at: at.clone(),
        media_type: kept.media_type.unwrap_or_default(),
        size: Bytes::new(kept.blob.len),
        source: Arc::new(Kept { store: Arc::downgrade(store), reads: Arc::clone(reads), at }),
    })
}

/// A file of a project. A tile that shows it does not keep the project open.
struct Kept {
    store: Weak<Store>,
    reads: Arc<Reads>,
    at: DataRefOwned,
}

impl FileSource for Kept {
    fn read(&self, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String> {
        let store = self.store.upgrade().ok_or("Its project was closed")?;
        let most = usize::try_from(most.get()).unwrap_or(usize::MAX);
        let mut read = Vec::new();
        while read.len() < most {
            let next = from.get().saturating_add(read.len() as u64);
            let part = self.reads.part(&store, &self.at, PartWanted::BytesFrom(Bytes::new(next)));
            let part = part.map_err(|why| why.to_string())?;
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

    fn beside(&self, path: &str) -> Option<OpenFile> {
        let path = beside(self.at.path.0.as_str(), path)?;
        open(&self.store.upgrade()?, &self.reads, &path)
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
    use super::beside;

    #[test]
    fn a_text_names_files_of_the_project_alone() {
        let of = "files/bench/first run.md";
        assert_eq!(beside(of, "photo.jpg").as_deref(), Some("files/bench/photo.jpg"));
        assert_eq!(beside(of, "./setup/a.png").as_deref(), Some("files/bench/setup/a.png"));
        assert_eq!(beside(of, "../b.png").as_deref(), Some("files/b.png"));
        assert_eq!(beside(of, "../../data/gain"), None, "above the files is nothing");
    }
}
