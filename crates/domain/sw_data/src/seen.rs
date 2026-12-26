//! What lies at some entries as a person is asked about them, so that their yes counts for that alone (DATA-9).

#[cfg(not(target_arch = "wasm32"))]
use crate::disk::Taking;
use crate::edit::names_below;
use crate::files::find;
use eventfull_core::{BlobRef, EDIT_PATHS_MAX, ProjectModel};
use eventfull_store::Store;
use sha2::{Digest, Sha256};
use sw_data_api::DataError;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Tells one state of some entries from any other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark([u8; 32]);

impl Mark {
    /// Its bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Folds texts and numbers into a [Mark], each with its length, so that no two lists fold to the same.
struct Folding(Sha256);

impl Folding {
    fn new(kind: &str) -> Self {
        let mut new = Self(Sha256::new());
        new.add(kind.as_bytes());
        new
    }

    fn add(&mut self, part: &[u8]) {
        self.0.update((part.len() as u64).to_le_bytes());
        self.0.update(part);
    }

    fn mark(self) -> Mark {
        Mark(self.0.finalize().into())
    }
}

/// Some entries that a call removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Removing {
    /// Which they are, and which version of each.
    pub mark: Mark,
    /// How many, those in folders each.
    pub entries: Count<Item, u64>,
}

impl Removing {
    /// What lies at each of `paths` of `store`, and in it.
    #[must_use]
    pub fn of(store: &Store, paths: &[&str]) -> Self {
        let versions = |path: &str| store.path_versions(path).last().map(|version| version.by.place);
        let below = |path: &str| {
            let count = Count::new(EDIT_PATHS_MAX as u32 + 1);
            let own = store.path_value(path).map(|_| path.to_owned());
            own.into_iter().chain(store.paths_below(path, None, count).paths).collect()
        };
        Self::folded(paths, below, versions)
    }

    /// [Self::of] within a call that changes `model`.
    pub(crate) fn within(model: &ProjectModel, paths: &[&str]) -> Self {
        let versions = |path: &str| model.path_versions(path).last().map(|version| version.by.place);
        let below = |path: &str| names_below(model, path).take(EDIT_PATHS_MAX + 2).map(str::to_owned).collect();
        Self::folded(paths, below, versions)
    }

    fn folded(paths: &[&str], below: impl Fn(&str) -> Vec<String>, version: impl Fn(&str) -> Option<u64>) -> Self {
        let mut folding = Folding::new("remove");
        let mut entries = std::collections::BTreeSet::new();
        for path in paths {
            folding.add(path.as_bytes());
            entries.extend(below(path));
        }
        for entry in &entries {
            folding.add(entry.as_bytes());
            folding.add(&version(entry).unwrap_or(u64::MAX).to_le_bytes());
        }
        Self { mark: folding.mark(), entries: Count::new(entries.len() as u64) }
    }
}

/// Some files that a call takes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TakingOut {
    /// Which they are, the bytes of each, and where they go.
    pub mark: Mark,
    /// The bytes of all.
    pub size: Bytes<u64>,
    /// Which version of its entry the first is, 1 the oldest; 0 for no file.
    pub version: Count<Item, u64>,
}

impl TakingOut {
    /// The files at `entries` of `store`, on their way to `to` over what is there with `replace`.
    ///
    /// # Errors
    ///
    /// As [find].
    pub fn of(store: &Store, entries: &[&str], (to, replace): (&str, bool)) -> Result<Self, DataError> {
        let blobs = entries.iter().map(|path| find(store, path)).collect::<Result<Vec<_>, _>>()?;
        let first = entries.first().map(|path| store.path_trail(path, Count::new(u32::MAX)).steps.len() as u64);
        Ok(Self {
            mark: taken_out(entries, blobs.iter(), (to, replace)),
            size: size(blobs.iter()),
            version: Count::new(first.unwrap_or(0)),
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Taking {
    /// The mark [TakingOut::of] gives for the bytes this writes, taken from `entries` to `to`.
    #[must_use]
    pub fn mark(&self, entries: &[&str], to: &str) -> Mark {
        taken_out(entries, self.blobs(), (to, self.replaces()))
    }

    /// The bytes of all its files.
    #[must_use]
    pub fn size(&self) -> Bytes<u64> {
        size(self.blobs())
    }
}

fn size<'b>(blobs: impl Iterator<Item = &'b BlobRef>) -> Bytes<u64> {
    Bytes::new(blobs.fold(0, |sum, blob| sum.saturating_add(blob.len)))
}

fn taken_out<'b>(entries: &[&str], blobs: impl Iterator<Item = &'b BlobRef>, (to, replace): (&str, bool)) -> Mark {
    let mut folding = Folding::new("take_out");
    folding.add(to.as_bytes());
    folding.add(&[u8::from(replace)]);
    for (entry, blob) in entries.iter().zip(blobs) {
        folding.add(entry.as_bytes());
        folding.add(&blob.hash.0);
        folding.add(&blob.len.to_le_bytes());
    }
    folding.mark()
}

/// `size` as a question says it: in the largest unit it fills, with one decimal, rounded down.
#[must_use]
pub fn told(size: Bytes<u64>) -> String {
    let size = size.get();
    let units = [(1_u64 << 30, "GiB"), (1 << 20, "MiB"), (1 << 10, "KiB")];
    match units.into_iter().find(|(unit, _)| size >= *unit) {
        Some((unit, name)) => format!("{}.{} {name}", size / unit, u128::from(size % unit) * 10 / u128::from(unit)),
        None => format!("{size} bytes"),
    }
}
