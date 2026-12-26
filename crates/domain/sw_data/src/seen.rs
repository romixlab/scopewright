//! What lies at some entries as a person is asked about them, so that their yes counts for that alone (DATA-9).

#[cfg(not(target_arch = "wasm32"))]
use crate::disk::{Taking, There};
use crate::edit::names_below;
use eventfull_core::{EDIT_PATHS_MAX, ProjectModel};
use eventfull_store::Store;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use sw_data_api::{DataError, PathError};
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

/// What lies at some paths of a project: at each the entry, and all in a folder of that name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lying {
    /// Which entries they are, and which version of each.
    pub mark: Mark,
    /// How many, those in folders each; no more are counted once they are too many for one call.
    pub entries: Count<Item, u64>,
}

impl Lying {
    /// What lies at each of `paths` of `store`.
    #[must_use]
    pub fn at(store: &Store, paths: &[&str]) -> Self {
        let versions = |path: &str| store.path_versions(path).last().map(|version| version.by.place);
        let below = |path: &str, most: usize| {
            let count = Count::new(u32::try_from(most).unwrap_or(u32::MAX));
            let own = store.path_value(path).map(|_| path.to_owned());
            own.into_iter().chain(store.paths_below(path, None, count).paths).take(most).collect()
        };
        Self::folded(paths, below, versions)
    }

    /// [Self::at] within a call that changes `model`.
    fn within(model: &ProjectModel, paths: &[&str]) -> Self {
        let versions = |path: &str| model.path_versions(path).last().map(|version| version.by.place);
        let below = |path: &str, most: usize| names_below(model, path).take(most).map(str::to_owned).collect();
        Self::folded(paths, below, versions)
    }

    /// `below` gives the entries at a path, at most so many.
    fn folded(paths: &[&str], below: impl Fn(&str, usize) -> Vec<String>, version: impl Fn(&str) -> Option<u64>) -> Self {
        let mut folding = Folding::new("entries");
        let mut entries = Vec::new();
        for path in outermost(paths) {
            folding.add(path.as_bytes());
            // none lies at two of them; one more than a call takes tells that they are too many
            entries.append(&mut below(path, (EDIT_PATHS_MAX + 1).saturating_sub(entries.len())));
        }
        for entry in &entries {
            folding.add(entry.as_bytes());
            folding.add(&version(entry).unwrap_or(u64::MAX).to_le_bytes());
        }
        Self { mark: folding.mark(), entries: Count::new(entries.len() as u64) }
    }

    /// Refuses a call that changes `model` where something else lies at `paths` than was `seen`.
    ///
    /// # Errors
    ///
    /// [PathError::Changed].
    pub fn check(model: &ProjectModel, paths: &[&str], seen: Option<Mark>) -> Result<(), DataError> {
        same(seen, || Self::within(model, paths).mark)
    }

    /// [Self::check] just before a call that is made elsewhere.
    ///
    /// # Errors
    ///
    /// [PathError::Changed].
    pub fn check_now(store: &Store, path: &str, seen: Option<Mark>) -> Result<(), DataError> {
        same(seen, || Self::at(store, &[path]).mark)
    }
}

fn same(seen: Option<Mark>, now: impl FnOnce() -> Mark) -> Result<(), DataError> {
    if seen.is_some_and(|seen| now() != seen) {
        return Err(DataError::Path { why: PathError::Changed });
    }
    Ok(())
}

/// What lies at each of some paths that one call takes, one after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Each {
    /// Which paths, and what lies at each.
    pub mark: Mark,
    of: BTreeMap<String, Mark>,
}

impl Each {
    /// What lies at each of `paths` of `store`.
    #[must_use]
    pub fn at(store: &Store, paths: &[&str]) -> Self {
        let mut folding = Folding::new("each");
        let mut of = BTreeMap::new();
        for path in paths {
            let mark = Lying::at(store, &[path]).mark;
            folding.add(path.as_bytes());
            folding.add(mark.as_bytes());
            of.insert((*path).to_owned(), mark);
        }
        Self { mark: folding.mark(), of }
    }

    /// What lies at `path`; `None` for one that is not among them.
    #[must_use]
    pub fn of(&self, path: &str) -> Option<Mark> {
        self.of.get(path).copied()
    }
}

/// `paths` in their order, without one that is named again or lies in another of them.
#[must_use]
pub fn outermost<'a>(paths: &[&'a str]) -> Vec<&'a str> {
    let all: BTreeSet<&str> = paths.iter().copied().collect();
    let is_in_another = |path: &str| path.match_indices('/').any(|(at, _)| all.contains(&path[..at]));
    let mut kept = BTreeSet::new();
    paths.iter().copied().filter(|path| !is_in_another(path) && kept.insert(*path)).collect()
}

/// What the person let a file do that comes into a project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Let {
    /// Be larger than a file that asks nobody.
    pub is_large: bool,
    /// Take of the room that stays free.
    pub fills: bool,
}

/// A file on its way into a project, or a part of one, as the person is asked about it.
#[derive(Debug, Clone, Copy)]
pub struct Coming<'a> {
    /// The path it gets.
    pub path: &'a str,
    /// Where the part begins, 0 for a file that comes at once.
    pub at: Bytes<u64>,
    /// Where it ends.
    pub end: Bytes<u64>,
    /// The size the call names for all of it.
    pub whole: Option<Bytes<u64>>,
    /// What lies at the path, where it takes the place of that.
    pub over: Option<Mark>,
}

impl Coming<'_> {
    /// Tells it from any other, with what a yes to it lets it do.
    #[must_use]
    pub fn mark(&self, lets: Let) -> Mark {
        let mut folding = Folding::new("coming");
        folding.add(self.path.as_bytes());
        for number in [self.at, self.end] {
            folding.add(&number.get().to_le_bytes());
        }
        folding.add(self.whole.map(|whole| whole.get().to_le_bytes()).as_ref().map_or(&[], |whole| whole));
        folding.add(self.over.as_ref().map_or(&[], |over| over.as_bytes()));
        folding.add(&[u8::from(lets.is_large), u8::from(lets.fills)]);
        folding.mark()
    }
}

/// Some files that a call takes out.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TakingOut {
    /// Which they are, the bytes of each, where they go, and what lies there.
    pub mark: Mark,
    /// The bytes of all.
    pub size: Bytes<u64>,
    /// Which version of its entry the first is, 1 the oldest; 0 for no file.
    pub version: Count<Item, u64>,
}

#[cfg(not(target_arch = "wasm32"))]
impl TakingOut {
    /// What `taking` writes, which it takes from `entries` of `store`.
    #[must_use]
    pub fn of(store: &Store, entries: &[&str], taking: &Taking) -> Self {
        let first = entries.first().map(|path| store.path_trail(path, Count::new(u32::MAX)).steps.len() as u64);
        Self {
            mark: taking.mark(entries),
            size: taking.size(),
            version: Count::new(first.unwrap_or(0)),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Taking {
    /// Tells the bytes this writes, taken from `entries`, their places and what lies there from any other.
    #[must_use]
    pub fn mark(&self, entries: &[&str]) -> Mark {
        let mut folding = Folding::new("take_out");
        folding.add(&[u8::from(self.replaces())]);
        for (entry, file) in entries.iter().zip(self.files()) {
            folding.add(entry.as_bytes());
            folding.add(&file.blob.hash.0);
            folding.add(&file.blob.len.to_le_bytes());
            folding.add(file.place.as_os_str().as_encoded_bytes());
            folding.add(format!("{:?}", file.there).as_bytes());
        }
        folding.mark()
    }

    /// The bytes of all its files.
    #[must_use]
    pub fn size(&self) -> Bytes<u64> {
        Bytes::new(self.files().iter().fold(0, |sum, file| sum.saturating_add(file.blob.len)))
    }
}

/// An entry of a project on its way to a file of this PC.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy)]
pub struct ToFile<'a> {
    /// Its path in the project.
    pub from: &'a str,
    /// What lies there.
    pub lies: Mark,
    /// The file.
    pub place: &'a Path,
    /// What is at its place.
    pub there: Option<There>,
}

/// Tells a call that keeps `files` and `others` on this PC, over what is there with `replace`, from any other.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn keeping<'a>(replace: bool, files: Option<Mark>, others: impl IntoIterator<Item = ToFile<'a>>) -> Mark {
    let mut folding = Folding::new("keep_on_pc");
    folding.add(&[u8::from(replace)]);
    folding.add(files.as_ref().map_or(&[], |files| files.as_bytes()));
    for one in others {
        folding.add(one.from.as_bytes());
        folding.add(one.lies.as_bytes());
        folding.add(one.place.as_os_str().as_encoded_bytes());
        folding.add(format!("{:?}", one.there).as_bytes());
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
