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

impl Keeping {
    /// The entries at `paths` of `store`, for `places`. With `replace` they take the place of what this PC keeps there.
    ///
    /// # Errors
    ///
    /// Nothing is copied then: [PathError::NothingThere], [PathError::Malformed] for a name no file may have,
    /// [PathError::WrongRoot] for a setting, [PathError::ReadOnly] for a list of I2C transactions, [DiskError::Exists] for one
    /// this PC has, without `replace`, and for two that would lie in one file.
    pub fn new(places: &Arc<Places>, store: &Arc<Store>, paths: &[&str], replace: bool) -> Result<Self, DataError> {
        let library = made(places.library())?;
        let mut taken = BTreeSet::new();
        let (mut scripts, mut files, mut sets) = (Vec::new(), (Vec::new(), Vec::new()), Vec::new());
        for at in paths {
            let place = if let Some(name) = at.strip_prefix(DataRoot::Scripts.prefix()) {
                let script = script_at(store, at).ok_or(path(PathError::NothingThere))?;
                scripts.push((name.to_owned(), script.text.into_inner()));
                library.join("scripts").join(format!("{}.rhai", file_name(name)))
            } else {
                let place = pc::place_for(&library, at)?;
                if at.starts_with(DataRoot::Files.prefix()) {
                    files.0.push(*at);
                    files.1.push(place.clone());
                } else {
                    sw_data::tables::open(store, at)?;
                    sets.push(((*at).to_owned(), place.clone()));
                }
                place
            };
            // drives of other systems take two names for one in another case
            let is_new = taken.insert(place.to_string_lossy().to_lowercase());
            if !is_new || (!replace && place.symlink_metadata().is_ok()) {
                return Err(disk(DiskError::Exists));
            }
        }
        let files_len = files.0.len();
        let files = if files.0.is_empty() {
            None
        } else {
            Some(Taking::new(store, &files.0, files.1, replace)?.fixed())
        };
        Ok(Self {
            places: Arc::clone(places),
            store: Arc::clone(store),
            scripts,
            files,
            files_len,
            sets,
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
        let refused = |path: &str, why: DataError, before| NotCopied::Refused { path: path.to_owned(), why, before };
        let all = self.sets.len() + 1;
        let mut whole = Vec::with_capacity(self.sets.len());
        for (at, (from, place)) in self.sets.iter().enumerate() {
            let mut go = || tell(share(at, all));
            let written = self.beside((from, place), (maker, room), shift, &mut go);
            whole.push((
                written.map_err(|not| match not {
                    Not::Stopped => NotCopied::Stopped,
                    Not::Why(why) => refused(from, why, 0),
                })?,
                from,
                place,
            ));
        }
        if let Some(files) = &self.files {
            room.check(files.size()).map_err(|why| refused("files", why, 0))?;
            files.write(&mut |_part| tell(share(self.sets.len(), all))).map_err(|not| match not {
                NotOut::Stopped => NotCopied::Stopped,
                not => refused("files", not.data_error(), 0),
            })?;
        }
        let shelf = pc::scripts(self.places.library());
        for (at, (name, text)) in self.scripts.iter().enumerate() {
            let kept = if self.replace {
                shelf.replace(name, text)
            } else {
                shelf.add(name, text)
            };
            kept.map_err(|error| refused(name, pc::script_error(&error), self.files_len + at))?;
        }
        let before = self.files_len + self.scripts.len();
        for (at, (file, from, place)) in whole.into_iter().enumerate() {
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
        let folder = place.parent().ok_or(path(PathError::Malformed))?;
        std::fs::create_dir_all(folder).map_err(|error| io(&error))?;
        // a link on the way would lead out of the library
        if folder.canonicalize().map_err(|error| io(&error))? != folder {
            return Err(disk(DiskError::Refused).into());
        }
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

/// The folder `library`, made if it is not there, by its path without a link.
fn made(library: &Path) -> Result<PathBuf, DataError> {
    std::fs::create_dir_all(library).and_then(|()| library.canonicalize()).map_err(|error| io(&error))
}

/// How much `done` is of `all`.
pub(crate) fn share(done: usize, all: usize) -> Permille<u16> {
    Permille::new((done * 1000).checked_div(all).and_then(|share| u16::try_from(share).ok()).unwrap_or(1000).min(1000))
}
