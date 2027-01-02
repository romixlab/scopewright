//! Entries of a project copied to this PC, for every project.

use crate::copied::{self, Dataset, Maker, Not, NotCopied, PlaceOf, Room, Target};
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
use sw_data::disk::{NotOut, Taking, There};
use sw_data::seen::{self, Lying, Mark, ToFile};
use sw_data_api::{DataError, DiskError, PathError};
use sw_script::library::file_name;
use tempfile::TempPath;
use ww_si::Permille;

/// Entries of a project that are about to be copied to this PC.
pub struct Keeping {
    places: Arc<Places>,
    scripts: Vec<One<Script>>,
    files: Option<Taking>,
    files_len: usize,
    /// The tables and grids, each for a project file of its own.
    sets: Vec<One<Dataset>>,
    mark: Mark,
}

/// A script or a dataset, as it was read, and the file it goes to.
struct One<T> {
    /// Its path in the project.
    from: String,
    what: T,
    /// What lay at [Self::from] once it was read.
    lies: Mark,
    place: PathBuf,
    /// What was at the place: only that is written over.
    there: Option<There>,
}

struct Script {
    name: String,
    text: String,
}

impl<T> One<T> {
    fn new(store: &Store, (from, what): (&str, T), place: PathBuf) -> Self {
        Self {
            from: from.to_owned(),
            what,
            // after it was read: a mark the person was shown means what was read then
            lies: Lying::at(store, &[from]).mark,
            there: There::at(&place),
            place,
        }
    }

    fn to_file(&self) -> ToFile<'_> {
        ToFile {
            from: &self.from,
            lies: self.lies,
            place: &self.place,
            there: self.there,
        }
    }

    /// Whether it goes over a file. Another that is there now stays.
    fn goes_over(&self) -> Result<bool, DataError> {
        if self.there.is_some() && There::at(&self.place) != self.there {
            return Err(path(PathError::Changed));
        }
        Ok(self.there.is_some())
    }
}

impl fmt::Debug for Keeping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keeping")
            .field("sets", &self.sets.iter().map(|set| &set.from).collect::<Vec<_>>())
            .field("files", &self.files)
            .finish_non_exhaustive()
    }
}

/// The entries to copy, each kind apart.
#[derive(Default)]
struct Kinds<'a> {
    scripts: Vec<One<Script>>,
    files: Vec<&'a str>,
    /// Where each of the files goes.
    file_places: Vec<PathBuf>,
    sets: Vec<One<Dataset>>,
}

impl<'a> Kinds<'a> {
    /// Takes the entry `at` of `store` to its kind; where it goes in `library`.
    fn take(&mut self, store: &Store, library: &Path, at: &'a str) -> Result<PathBuf, DataError> {
        if let Some(name) = at.strip_prefix(DataRoot::Scripts.prefix()) {
            let script = script_at(store, at).ok_or(path(PathError::NothingThere))?;
            let place = library.join("scripts").join(format!("{}.rhai", file_name(name)));
            let script = Script { name: name.to_owned(), text: script.text.into_inner() };
            self.scripts.push(One::new(store, (at, script), place.clone()));
            return Ok(place);
        }
        let place = pc::place_for(library, at)?;
        if at.starts_with(DataRoot::Files.prefix()) {
            self.files.push(at);
            self.file_places.push(place.clone());
        } else {
            self.sets.push(One::new(store, (at, Dataset::of(store, at)?), place.clone()));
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
        let of_files = files.as_ref().map(|files| files.mark(&kinds.files));
        let others = kinds.scripts.iter().map(One::to_file).chain(kinds.sets.iter().map(One::to_file));
        let mark = seen::keeping(replace, of_files, others);
        Ok(Self {
            places: Arc::clone(places),
            scripts: kinds.scripts,
            files,
            files_len,
            sets: kinds.sets,
            mark,
        })
    }

    /// Tells what is copied, where to and what is there from any other: the bytes of each file, the version of each other entry.
    #[must_use]
    pub const fn mark(&self) -> Mark {
        self.mark
    }

    /// Whether it writes over something that this PC keeps.
    #[must_use]
    pub fn goes_over(&self) -> bool {
        let others = self.scripts.iter().map(|one| one.there).chain(self.sets.iter().map(|one| one.there));
        self.files.as_ref().is_some_and(|files| files.goes_over(|_file| true)) || others.flatten().next().is_some()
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
        place_of: PlaceOf<'_>,
        tell: &mut dyn FnMut(Permille<u16>) -> ControlFlow<()>,
    ) -> Result<(), NotCopied> {
        let all = self.sets.len() + 1;
        let whole = self.sets_beside((maker, room), place_of, &mut |done| tell(share(done, all)))?;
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
        place_of: PlaceOf<'_>,
        tell: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> Result<Vec<TempPath>, NotCopied> {
        let mut whole = Vec::with_capacity(self.sets.len());
        for (at, set) in self.sets.iter().enumerate() {
            let written = beside(set, of, place_of, &mut || tell(at));
            whole.push(written.map_err(|not| match not {
                Not::Stopped => NotCopied::Stopped,
                Not::Why(why) => refused(&set.from, why, 0),
            })?);
        }
        Ok(whole)
    }

    fn write_scripts(&self) -> Result<(), NotCopied> {
        let shelf = pc::scripts(self.places.folder());
        for (at, script) in self.scripts.iter().enumerate() {
            let refused = |why| refused(&script.from, why, self.files_len + at);
            let Script { name, text } = &script.what;
            let kept = if script.goes_over().map_err(refused)? {
                shelf.replace(name, text)
            } else {
                shelf.add(name, text)
            };
            kept.map_err(|error| refused(pc::script_error(&error)))?;
        }
        Ok(())
    }

    /// Moves `whole`, the files of the tables and grids in their order, to their places.
    fn put_sets(&self, whole: Vec<TempPath>) -> Result<(), NotCopied> {
        let before = self.files_len + self.scripts.len();
        for (at, (file, set)) in whole.into_iter().zip(&self.sets).enumerate() {
            let refused = |why| refused(&set.from, why, before + at);
            self.places.held().let_go(&set.place);
            let moved = if set.goes_over().map_err(refused)? {
                file.persist(&set.place)
            } else {
                file.persist_noclobber(&set.place)
            };
            moved.map_err(|error| refused(io(&error.error)))?;
        }
        Ok(())
    }
}

/// The table or the grid `set` in a project file of its own beside its place, whole; it goes as the answer is dropped.
fn beside(set: &One<Dataset>, (maker, room): (&Maker, &Room), place_of: PlaceOf<'_>, go: copied::Go<'_>) -> Result<TempPath, Not> {
    let folder = pc::folder_for(&set.place)?;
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
        seen: None,
        maker: Maker { by: nobody, record: maker.record.clone() },
        room,
    };
    set.what.copy(to, place_of, go)?;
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
