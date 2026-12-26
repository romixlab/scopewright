//! Entries of a project copied to this PC, for every project.

use crate::copied::{self, Maker, Not, NotCopied, Room, Shift, Target};
use crate::error::{disk, io, path, store as store_error};
use crate::held;
use crate::pc::{self, KEPT};
use crate::places::{Places, script_at};
use core::ops::ControlFlow;
use eventfull_core::Actor;
use eventfull_store::Store;
use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api_types::DataRoot;
use sw_data::disk::{NotOut, Taking};
use sw_data_api::{DataError, DiskError, PathError};
use sw_script::library::file_name;
use tempfile::TempPath;
use ww_si::Permille;

/// Entries of a project that are about to be copied to this PC.
pub struct Keeping {
    places: Arc<Places>,
    store: Arc<Store>,
    scripts: Vec<(String, String)>,
    files: Option<Taking>,
    files_len: usize,
    /// The tables and grids, each with the project file it gets.
    sets: Vec<(String, PathBuf)>,
    replace: bool,
}

impl fmt::Debug for Keeping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keeping")
            .field("sets", &self.sets)
            .field("files", &self.files)
            .finish_non_exhaustive()
    }
}

/// The entries to copy, each kind apart.
#[derive(Default)]
struct Kinds<'a> {
    /// The name and the text of each script.
    scripts: Vec<(String, String)>,
    files: Vec<&'a str>,
    /// Where each of the files goes.
    file_places: Vec<PathBuf>,
    /// The tables and grids, each with the project file it gets.
    sets: Vec<(String, PathBuf)>,
}

impl<'a> Kinds<'a> {
    /// Takes the entry `at` of `store` to its kind; where it goes in `library`.
    fn take(&mut self, store: &Store, library: &Path, at: &'a str) -> Result<PathBuf, DataError> {
        if let Some(name) = at.strip_prefix(DataRoot::Scripts.prefix()) {
            let script = script_at(store, at).ok_or(path(PathError::NothingThere))?;
            self.scripts.push((name.to_owned(), script.text.into_inner()));
            return Ok(library.join("scripts").join(format!("{}.rhai", file_name(name))));
        }
        let place = pc::place_for(library, at)?;
        if at.starts_with(DataRoot::Files.prefix()) {
            self.files.push(at);
            self.file_places.push(place.clone());
        } else {
            sw_data::tables::open(store, at)?;
            self.sets.push((at.to_owned(), place.clone()));
        }
        Ok(place)
    }
}

impl Keeping {
    /// The entries at `paths` of `store`, for `places`. With `replace` they take the place of what this PC keeps there.
    ///
    /// # Errors
    ///
    /// Nothing is copied then: [PathError::NothingThere], [PathError::Malformed] for a name no file may have,
    /// [PathError::WrongRoot] for a setting, [PathError::ReadOnly] for a list of I2C transactions, [DiskError::Exists] for one
    /// this PC has, without `replace`, and for two that would lie in one file.
    pub fn new(places: &Arc<Places>, store: &Arc<Store>, paths: &[&str], replace: bool) -> Result<Self, DataError> {
        let library = made(places.folder())?;
        let (mut taken, mut kinds) = (BTreeSet::new(), Kinds::default());
        for at in paths {
            let place = kinds.take(store, &library, at)?;
            // drives of other systems take two names for one in another case
            let is_new = taken.insert(place.to_string_lossy().to_lowercase());
            if !is_new || (!replace && place.symlink_metadata().is_ok()) {
                return Err(disk(DiskError::Exists));
            }
        }
        let files_len = kinds.files.len();
        let files = if kinds.files.is_empty() {
            None
        } else {
            Some(Taking::new(store, &kinds.files, kinds.file_places, replace)?.fixed())
        };
        Ok(Self {
            places: Arc::clone(places),
            store: Arc::clone(store),
            scripts: kinds.scripts,
            files,
            files_len,
            sets: kinds.sets,
            replace,
        })
    }

    /// Copies them. `tell` hears how much is done, and may stop it. A stop, and a table that is refused, leave nothing of
    /// the tables, grids and files behind.
    ///
    /// # Errors
    ///
    /// [NotCopied].
    pub fn write(
        self,
        (maker, room): (&Maker, &Room),
        shift: Shift<'_>,
        tell: &mut dyn FnMut(Permille<u16>) -> ControlFlow<()>,
    ) -> Result<(), NotCopied> {
        let all = self.sets.len() + 1;
        let whole = self.sets_beside((maker, room), shift, &mut |done| tell(share(done, all)))?;
        if let Some(files) = &self.files {
            room.check(files.size()).map_err(|why| refused("files", why, 0))?;
            files.write(&mut |_part| tell(share(self.sets.len(), all))).map_err(|not| match not {
                NotOut::Stopped => NotCopied::Stopped,
                not => refused("files", not.data_error(), 0),
            })?;
        }
        self.write_scripts()?;
        self.put_sets(whole)
    }

    /// Each table and grid whole in a file beside its place, in their order. `tell` hears how many are done.
    fn sets_beside(
        &self,
        of: (&Maker, &Room),
        shift: Shift<'_>,
        tell: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> Result<Vec<TempPath>, NotCopied> {
        let mut whole = Vec::with_capacity(self.sets.len());
        for (at, (from, place)) in self.sets.iter().enumerate() {
            let written = self.beside((from, place), of, shift, &mut || tell(at));
            whole.push(written.map_err(|not| match not {
                Not::Stopped => NotCopied::Stopped,
                Not::Why(why) => refused(from, why, 0),
            })?);
        }
        Ok(whole)
    }

    fn write_scripts(&self) -> Result<(), NotCopied> {
        let shelf = pc::scripts(self.places.folder());
        for (at, (name, text)) in self.scripts.iter().enumerate() {
            let kept = if self.replace {
                shelf.replace(name, text)
            } else {
                shelf.add(name, text)
            };
            kept.map_err(|error| refused(name, pc::script_error(&error), self.files_len + at))?;
        }
        Ok(())
    }

    /// Moves `whole`, the files of the tables and grids in their order, to their places.
    fn put_sets(&self, whole: Vec<TempPath>) -> Result<(), NotCopied> {
        let before = self.files_len + self.scripts.len();
        for (at, (file, (from, place))) in whole.into_iter().zip(&self.sets).enumerate() {
            self.places.held().let_go(place);
            let moved = if self.replace {
                file.persist(place)
            } else {
                file.persist_noclobber(place)
            };
            moved.map_err(|error| refused(from, io(&error.error), before + at))?;
        }
        Ok(())
    }

    /// The table or the grid at `from` in a project file of its own beside `place`, whole; it goes as the answer is dropped.
    fn beside(
        &self,
        (from, place): (&str, &Path),
        (maker, room): (&Maker, &Room),
        shift: Shift<'_>,
        go: copied::Go<'_>,
    ) -> Result<TempPath, Not> {
        let folder = pc::folder_for(place)?;
        // a folder of its own: the store makes the file, and what it needs beside it goes too
        let aside = tempfile::Builder::new().prefix(".kept-").tempdir_in(folder).map_err(|error| io(&error))?;
        let file = aside.path().join("kept.wwt");
        let made = Store::open(&file, held::options()).map_err(|error| store_error(&error))?;
        let made = Arc::new(made);
        let nobody = Actor { id: eventfull_core::ActorId(0), session: 0 };
        let to = Target {
            store: &made,
            path: KEPT,
            replace: false,
            maker: Maker { by: nobody, record: maker.record.clone() },
            room,
        };
        copied::dataset(&self.store, from, to, shift, go)?;
        made.close().map_err(|error| store_error(&error))?;
        // out of its folder, which goes with all else in it
        let whole = tempfile::Builder::new()
            .prefix(".kept-")
            .suffix(".part")
            .tempfile_in(folder)
            .map_err(|error| io(&error))?;
        let whole = whole.into_temp_path();
        std::fs::rename(&file, &whole).map_err(|error| io(&error))?;
        Ok(whole)
    }
}

/// The entry at `path` is refused, `before` are copied.
fn refused(path: &str, why: DataError, before: usize) -> NotCopied {
    NotCopied::Refused { path: path.to_owned(), why, before }
}

/// The folder `library`, made if it is not there, by its path without a link.
fn made(library: &Path) -> Result<PathBuf, DataError> {
    std::fs::create_dir_all(library).and_then(|()| library.canonicalize()).map_err(|error| io(&error))
}

/// How much `done` is of `all`.
pub(crate) fn share(done: usize, all: usize) -> Permille<u16> {
    Permille::new((done * 1000).checked_div(all).and_then(|share| u16::try_from(share).ok()).unwrap_or(1000).min(1000))
}
