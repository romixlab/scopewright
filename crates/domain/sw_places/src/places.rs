//! The places, and an entry in one.

use crate::attached::{self, Attached};
use crate::error::path;
use crate::folder;
use crate::held::{Held, Opened, Stamp};
use crate::pc;
use eventfull_core::PathContentOwned;
use eventfull_store::Store;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api_types::{ActorId, DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot};
use sw_data::files::{FileSource, TextFile};
use sw_data::on_pc::PlainFile;
use sw_data_api::{
    DataError, EntryDetailOwned, EntryInfoOwned, EntryPageOwned, EntryQueryOwned, PLACES_MAX, PathError, PlaceInfoOwned, WallTime,
};
use sw_items::project_script::{self, StoredScriptOwned};
use sw_script::store::used_as;
use sw_script_api::{SCRIPTS_MAX, ScriptUse};
use sw_session_api::FilePathOwned;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index, Nanos};

/// The places of data outside a project: this PC and what is attached.
pub struct Places {
    /// The folder with what this PC keeps.
    library: PathBuf,
    held: Held,
}

impl core::fmt::Debug for Places {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Places").field("library", &self.library).finish_non_exhaustive()
    }
}

/// An entry of a place.
#[derive(Debug)]
pub enum Found {
    /// At a path of a project file: a table, a grid, a file, or something that is described alone.
    Stored {
        /// The project, open to read.
        project: Arc<Opened>,
        /// Its path in there, which may be another than that in the place.
        path: DataPathOwned,
    },
    /// A file of a folder.
    OnDisk(PlainFile),
    /// A script of a project attached.
    Script {
        /// Its text.
        text: TextFile,
        /// What it is for.
        used_as: ScriptUse,
        /// Its line of a list.
        info: EntryInfoOwned,
    },
}

impl Places {
    /// This PC keeps its entries in the folder `library`, which the first of them makes.
    #[must_use]
    pub fn new(library: PathBuf) -> Self {
        Self { library, held: Held::default() }
    }

    /// The folder with what this PC keeps, whose drive takes what is copied.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.library
    }

    pub(crate) fn held(&self) -> &Held {
        &self.held
    }

    /// The project, this PC and what is attached, by name; each with where it lies and whether it is here.
    ///
    /// # Errors
    ///
    /// The list of what is attached does not read.
    pub fn list(&self) -> Result<MaxLen<Vec<PlaceInfoOwned>, PLACES_MAX>, DataError> {
        let told = |at: &Path| Some(FilePathOwned(MaxLen::new(at.to_str()?.to_owned()).ok()?));
        let mut all = vec![
            PlaceInfoOwned { place: DataPlaceOwned::Project, path: None, is_here: true },
            PlaceInfoOwned {
                place: DataPlaceOwned::Pc,
                path: told(&self.library),
                is_here: true,
            },
        ];
        let mut attached = attached::list(&self.library)?;
        attached.sort_by(|one, other| one.name.cmp(&other.name));
        all.extend(attached.into_iter().filter_map(|one| {
            Some(PlaceInfoOwned {
                place: DataPlaceOwned::Attached(MaxLen::new(one.name).ok()?),
                path: told(&one.path),
                is_here: one.path.exists(),
            })
        }));
        Ok(MaxLen::new(all).expect("so many are attached at most"))
    }

    /// Attaches the folder or the project file at `at`, called `name`.
    ///
    /// # Errors
    ///
    /// Nothing is attached then: [PathError::Malformed] for a name no place may have, [PathError::Taken] for one in use,
    /// [PathError::TooMany] past [ATTACHED_MAX](crate::ATTACHED_MAX), and
    /// [DiskError::NotFound](sw_data_api::DiskError::NotFound) where `at` is no folder and no project file, and
    /// [DiskError::Refused](sw_data_api::DiskError::Refused) for a folder with what the app keeps for itself.
    pub fn attach(&self, name: &str, at: &Path) -> Result<(), DataError> {
        attached::add(&self.library, name, at)
    }

    /// Lets go of the place called `name`; what lies there stays.
    ///
    /// # Errors
    ///
    /// [PathError::NoPlace].
    pub fn detach(&self, name: &str) -> Result<(), DataError> {
        attached::remove(&self.library, name)
    }

    /// The place attached as `name`, where it is here.
    fn attached(&self, name: &str) -> Result<Attached, DataError> {
        let found = attached::list(&self.library)?.into_iter().find(|one| one.name == name);
        found.filter(|one| one.path.exists()).ok_or(path(PathError::NoPlace))
    }

    /// The entries of the place of `query` that it finds, the page after `after`.
    ///
    /// # Errors
    ///
    /// [PathError::NoPlace], also for the project, which is not here; [PathError::TooMany] for a folder with more in it than is
    /// looked at; [PathError::NothingThere] for an `after` that is gone.
    pub fn page(&self, query: &EntryQueryOwned, after: Option<&DataPathOwned>) -> Result<EntryPageOwned, DataError> {
        let name = match &query.place {
            DataPlaceOwned::Pc => return sw_entries::page_of(query, after, pc::infos(&self.held, &self.library)?),
            DataPlaceOwned::Attached(name) => name.as_str(),
            DataPlaceOwned::Project | DataPlaceOwned::Unknown(_) => return Err(path(PathError::NoPlace)),
        };
        let attached = self.attached(name)?;
        if attached.path.is_dir() {
            let files = folder::files(&attached.path)?;
            let info = |file: &folder::Entry| pc::plain(&self.held, &format!("{}{}", DataRoot::Files.prefix(), file.name), file);
            return sw_entries::page_of(query, after, files.iter().filter_map(info).collect());
        }
        let project = self.held.open(&attached.path)?;
        let scripts = scripts_of(&project.store);
        project.entries.page(&project.store, query, after, scripts)
    }

    /// The entry `at`.
    ///
    /// # Errors
    ///
    /// [PathError::NoPlace], [PathError::NothingThere], [PathError::Malformed], and [DataError::Damaged] for a project file or a
    /// script that does not read.
    pub fn find(&self, at: &DataRefOwned) -> Result<Found, DataError> {
        let name = match &at.place {
            DataPlaceOwned::Pc => return pc::find(&self.held, &self.library, at.path.0.as_str()),
            DataPlaceOwned::Attached(name) => name.as_str(),
            DataPlaceOwned::Project | DataPlaceOwned::Unknown(_) => return Err(path(PathError::NoPlace)),
        };
        let attached = self.attached(name)?;
        let (root, rest) = DataRoot::split(at.path.0.as_str()).ok_or(path(PathError::Malformed))?;
        if attached.path.is_dir() {
            if root != DataRoot::Files {
                return Err(path(PathError::NothingThere));
            }
            let file = folder::file_in(&attached.path, rest)?;
            return PlainFile::open(&file).map(Found::OnDisk).map_err(|error| crate::error::io(&error));
        }
        in_project(self.held.open(&attached.path)?, root, &at.path)
    }

    /// The entry `at` in full, its columns from the one at `from` on.
    ///
    /// # Errors
    ///
    /// As [Self::find].
    pub fn describe(&self, at: &DataRefOwned, from: Option<Index<Item, u32>>) -> Result<EntryDetailOwned, DataError> {
        match self.find(at)? {
            Found::Stored { project, path } => {
                let mut detail = project.entries.describe(&project.store, &path, from)?;
                if at.place == DataPlaceOwned::Pc {
                    // the file that keeps it knows no maker, and may have another name than it says
                    detail.info = EntryInfoOwned {
                        path: at.path.clone(),
                        by: ActorId(0),
                        by_name: None,
                        ..detail.info
                    };
                }
                Ok(detail)
            }
            Found::OnDisk(file) => pc::on_disk(at.path.0.as_str(), &file).map(sw_entries::bare),
            Found::Script { info, .. } => Ok(sw_entries::bare(info)),
        }
    }
}

/// The entry `at`, below `root`, of the attached `project`.
fn in_project(project: Arc<Opened>, root: DataRoot, at: &DataPathOwned) -> Result<Found, DataError> {
    let nothing = path(PathError::NothingThere);
    if root == DataRoot::Scripts {
        let (script, info) = script_info(&project.store, at.0.as_str()).ok_or(nothing)?;
        let text = TextFile::new(script.text.as_str());
        return Ok(Found::Script { text, used_as: used_as(script.used_as), info });
    }
    if project.store.path_value(at.0.as_str()).is_none() {
        return Err(nothing);
    }
    Ok(Found::Stored { project, path: at.clone() })
}

impl Found {
    /// Its bytes to read in parts; `None` for what lies at a path of a project.
    #[must_use]
    pub fn source(&self) -> Option<&dyn FileSource> {
        match self {
            Self::Stored { .. } => None,
            Self::OnDisk(file) => Some(file),
            Self::Script { text, .. } => Some(text),
        }
    }
}

/// The script at `at` of `store`; `None` where none lies that this version reads.
pub(crate) fn script_at(store: &Store, at: &str) -> Option<StoredScriptOwned> {
    let PathContentOwned::Typed(item) = store.path_value(at)?.content else {
        return None;
    };
    project_script::read(&item.ty.krate.crate_id, &item.ty.path, &item.value)
}

/// The script at `at` of `store` as an entry. It is told as a file: its number would name another script in the project of
/// whoever reads it.
fn script_info(store: &Store, at: &str) -> Option<(StoredScriptOwned, EntryInfoOwned)> {
    let script = script_at(store, at)?;
    let newest = store.path_trail(at, Count::new(1)).steps.pop().map(|step| step.version.by);
    let stamp = Stamp {
        size: Bytes::new(script.text.len() as u64),
        changed: WallTime::new(Nanos::new(newest.map_or(0, |by| by.wall.0))),
    };
    let by_name = newest.and_then(|by| store.actor_name(by.actor)).map(|name| sw_entries::short(&name));
    let info = EntryInfoOwned {
        by: newest.map_or(ActorId(0), |by| by.actor),
        by_name,
        ..pc::bare(at, pc::script_kind(), stamp)?
    };
    Some((script, info))
}

/// The scripts of the project in `store` as entries.
fn scripts_of(store: &Store) -> Vec<EntryInfoOwned> {
    let most = Count::new(u32::try_from(SCRIPTS_MAX).expect("few"));
    let paths = store.paths_below("scripts", None, most).paths;
    paths.iter().filter_map(|at| script_info(store, at)).map(|(_, info)| info).collect()
}
