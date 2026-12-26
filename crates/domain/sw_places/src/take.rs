//! Entries of this PC, or of a place attached, copied into a project.

use crate::copied::{self, Dataset, Maker, Not, NotCopied, Room, Target};
use crate::error::path;
use crate::keep::share;
use crate::places::{Found, Places, script_at};
use core::ops::ControlFlow;
use eventfull_core::BlobRef;
use eventfull_store::Store;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{DataRefOwned, DataRoot};
use sw_data::files::{self, FileSource as _, FileWriter};
use sw_data::on_pc::PlainFile;
use sw_data::seen::Each;
use sw_data::tables::{check_new, open, store_error};
use sw_data_api::{DataError, PathError};
use sw_items::project_script::StoredScriptOwned;
use sw_script_api::{SCRIPT_TEXT_MAX, ScriptUse};
use ww_si::{Bytes, Permille};

/// A script that is taken along. Whoever puts it into the project does so as with one that somebody typed: it brings no rights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenScript {
    /// Its name.
    pub name: String,
    /// Its text.
    pub text: String,
    /// What it is for; `None` for one of this PC, whose file does not say.
    pub used_as: Option<ScriptUse>,
    /// The script of the project whose place it takes.
    pub over: Option<StoredScriptOwned>,
}

/// Entries of places that are about to be copied into a project.
#[derive(Debug)]
pub struct TakingIn {
    store: Arc<Store>,
    ones: Vec<(String, Found)>,
    replace: bool,
    /// What lay at the paths as the person was asked: they take the place of that alone.
    seen: Option<Each>,
}

impl TakingIn {
    /// The `entries` of `places` for the same paths of `store`, and the scripts among them, which the caller puts there. With
    /// `replace` they take the place of what the project has there, which stays as an older version.
    ///
    /// # Errors
    ///
    /// Nothing is copied then: those of [Places::find]; [PathError::Taken] for a path in use, without `replace`, and for two of
    /// one path; [PathError::Malformed] for a name no entry may have; [DataError::Damaged] for a script that is no text.
    pub fn new(
        places: &Places,
        store: &Arc<Store>,
        entries: &[DataRefOwned],
        replace: bool,
    ) -> Result<(Self, Vec<TakenScript>), DataError> {
        let mut seen = BTreeSet::new();
        let (mut ones, mut scripts) = (Vec::new(), Vec::new());
        for entry in entries {
            let at = entry.path.0.as_str();
            if !seen.insert(at) || (!replace && store.path_value(at).is_some()) {
                return Err(path(PathError::Taken));
            }
            let found = places.find(entry)?;
            let root = files::check_new(at)?;
            if root == DataRoot::Scripts {
                scripts.push(TakenScript { over: script_at(store, at), ..script(at, &found)? });
            } else {
                check_goes(store, (root, at), &found, replace)?;
                ones.push((at.to_owned(), found));
            }
        }
        let taking = Self { store: Arc::clone(store), ones, replace, seen: None };
        Ok((taking, scripts))
    }

    /// The same, for the places of what was `seen` alone: an entry that changed since stays.
    #[must_use]
    pub fn held_to(self, seen: Option<Each>) -> Self {
        Self { seen, ..self }
    }

    /// Whether only scripts were asked for.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ones.is_empty()
    }

    /// Copies them, each by an entry of `maker` that one undo takes back; the limits of a table are one more. `listed` hears
    /// each path as it is there, `tell` how much is done, and may stop it: those before stay.
    ///
    /// # Errors
    ///
    /// [NotCopied].
    pub fn write(
        self,
        (maker, room): (&Maker, &Room),
        listed: &dyn Fn(&str),
        tell: &mut dyn FnMut(Permille<u16>) -> ControlFlow<()>,
    ) -> Result<(), NotCopied> {
        let all = self.ones.len();
        for (before, (at, found)) in self.ones.iter().enumerate() {
            let to = Target {
                store: &self.store,
                path: at,
                replace: self.replace,
                seen: self.seen.as_ref().and_then(|seen| seen.of(at)),
                maker: maker.clone(),
                room,
            };
            copy(found, at, to, &mut || tell(share(before, all))).map_err(|not| match not {
                Not::Stopped => NotCopied::Stopped,
                Not::Why(why) => NotCopied::Refused { path: at.clone(), why, before },
            })?;
            listed(at);
        }
        Ok(())
    }
}

/// Refuses what was `found` where it may not go to the path `at`, below `root`, of `store`. Nothing is written.
fn check_goes(store: &Arc<Store>, (root, at): (DataRoot, &str), found: &Found, replace: bool) -> Result<(), DataError> {
    match root {
        DataRoot::Data => {
            check_new(store, at, replace)?;
            if let Found::Stored { project, path } = found {
                open(&project.store, path.0.as_str())?;
            }
            Ok(())
        }
        DataRoot::Files => FileWriter::begin(store, at, replace).map(drop),
        DataRoot::Scripts | DataRoot::Settings => Err(path(PathError::WrongRoot)),
    }
}

/// Copies what was `found` for the path `at`.
fn copy(found: &Found, at: &str, to: Target<'_>, go: copied::Go<'_>) -> Result<(), Not> {
    match found {
        // the clocks of another project lead nowhere here
        Found::Stored { project, path } if at.starts_with(DataRoot::Data.prefix()) => {
            Dataset::of(&project.store, path.0.as_str())?.copy(to, &|_clock| None, go)
        }
        Found::Stored { project, path } => stored_file(&project.store, files::find(&project.store, path.0.as_str())?, to, go),
        Found::OnDisk(file) => plain_file(file, to, go),
        Found::Script { .. } => Err(path(PathError::WrongRoot).into()),
    }
}

fn stored_file(from: &Store, blob: BlobRef, to: Target<'_>, go: copied::Go<'_>) -> Result<(), Not> {
    let mut reader = from.blob_reader(&blob).map_err(|error| store_error(&error))?;
    let mut next = |_at| match reader.next_part() {
        Ok(part) => Ok(part.map(<[u8]>::to_vec)),
        Err(error) => Err(store_error(&error)),
    };
    copied::file(Bytes::new(blob.len), &mut next, to, go)
}

fn plain_file(file: &PlainFile, to: Target<'_>, go: copied::Go<'_>) -> Result<(), Not> {
    let mut next = |at| {
        let part = file.read_at(at)?;
        if part.is_empty() && !file.is_unchanged() {
            return Err(path(PathError::Changed));
        }
        Ok(Some(part).filter(|part| !part.is_empty()))
    };
    copied::file(file.size(), &mut next, to, go)
}

/// The script `found` at the path `at`.
fn script(at: &str, found: &Found) -> Result<TakenScript, DataError> {
    let name = at.strip_prefix(DataRoot::Scripts.prefix()).unwrap_or(at).to_owned();
    match found {
        Found::Script { text, used_as, .. } => Ok(TakenScript {
            name,
            text: text.text().to_owned(),
            used_as: Some(*used_as),
            over: None,
        }),
        Found::OnDisk(file) if file.size().get() <= SCRIPT_TEXT_MAX as u64 => {
            let text = String::from_utf8(file.read_at(Bytes::new(0))?).map_err(|_error| DataError::Damaged)?;
            Ok(TakenScript { name, text, used_as: None, over: None })
        }
        Found::OnDisk(_) | Found::Stored { .. } => Err(DataError::Damaged),
    }
}
