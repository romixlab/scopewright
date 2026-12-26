//! What this PC keeps for every project: where each entry lies in the library, and what it is.

use crate::error::{disk, io, path};
use crate::folder::{self, Entry};
use crate::held::{Held, Opened, Stamp};
use crate::places::Found;
use std::path::{Path, PathBuf};
use sw_api_types::{ActorId, DataPathOwned, DataRoot};
use sw_data::files::{FileSource as _, check_new, media_type_from};
use sw_data::on_pc::PlainFile;
use sw_data_api::{DataError, DiskError, EntryInfoOwned, EntryKindOwned, EntryQueryOwned, EntrySort, EntryStateOwned, PathError};
use sw_script::library::{Library, LibraryError, file_name};
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The path of the one table or grid within the project file that keeps it: the file may be renamed.
pub(crate) const KEPT: &str = "data/kept";
/// What the files of tables and grids end in.
const PROJECT: &str = ".wwt";
/// The folder of the saved lists of I2C transactions among the files.
const I2C: &str = "i2c";
/// What the files of scripts end in.
const SCRIPT: &str = ".rhai";
/// What a script is told to be: a file does not say what it is for.
const SCRIPT_TYPE: &str = "text/x-script";

/// The folder of the files, or of the tables and grids, of `library`.
fn folder_of(library: &Path, root: DataRoot) -> PathBuf {
    library.join(root.prefix().trim_end_matches('/'))
}

/// The scripts of `library`.
pub(crate) fn scripts(library: &Path) -> Library {
    Library::new(library.to_owned())
}

/// Where a new entry at `at` is written. A script has no place here: [scripts] takes it.
///
/// # Errors
///
/// [PathError::Malformed] for a name no file may have, [PathError::ReadOnly] for the lists of I2C transactions: what is written
/// there would be sent to devices; [PathError::WrongRoot] for another root.
pub(crate) fn place_for(library: &Path, at: &str) -> Result<PathBuf, DataError> {
    let root = check_new(at)?;
    let rest = at.strip_prefix(root.prefix()).unwrap_or_default();
    match root {
        DataRoot::Files if is_i2c(rest) => Err(path(PathError::ReadOnly)),
        DataRoot::Files => Ok(folder_of(library, root).join(rest)),
        DataRoot::Data => {
            let name = format!("{rest}{PROJECT}");
            // the name grew
            check_new(&format!("{}{name}", root.prefix()))?;
            Ok(folder_of(library, root).join(name))
        }
        DataRoot::Scripts | DataRoot::Settings => Err(path(PathError::WrongRoot)),
    }
}

/// The entry at `at`.
pub(crate) fn find(held: &Held, library: &Path, at: &str) -> Result<Found, DataError> {
    let file = file_of(library, at)?;
    if at.starts_with(DataRoot::Data.prefix()) {
        let project = held.open(&file)?;
        return Ok(Found::Stored { project, path: kept_path() });
    }
    PlainFile::open(&file).map(Found::OnDisk).map_err(|error| io(&error))
}

/// The file that keeps the entry at `at`, with all links on the way followed.
fn file_of(library: &Path, at: &str) -> Result<PathBuf, DataError> {
    let (root, rest) = DataRoot::split(at).ok_or(path(PathError::Malformed))?;
    match root {
        DataRoot::Scripts if file_name(rest) == rest => folder::file_in(&library.join("scripts"), &format!("{rest}{SCRIPT}")),
        DataRoot::Scripts | DataRoot::Settings => Err(path(PathError::NothingThere)),
        DataRoot::Files => match rest.split_once('/') {
            Some((I2C, list)) => folder::file_in(&library.join(I2C), list),
            _ => folder::file_in(&folder_of(library, root), rest),
        },
        DataRoot::Data => folder::file_in(&folder_of(library, root), &format!("{rest}{PROJECT}")),
    }
}

/// [file_of], for an entry that is about to be renamed or removed.
///
/// # Errors
///
/// [PathError::ReadOnly] for the lists of I2C transactions, which the panel of a bus changes.
pub(crate) fn file_to_change(library: &Path, at: &str) -> Result<PathBuf, DataError> {
    if DataRoot::split(at).is_some_and(|(root, rest)| root == DataRoot::Files && is_i2c(rest)) {
        return Err(path(PathError::ReadOnly));
    }
    let file = file_of(library, at)?;
    if file.is_file() {
        Ok(file)
    } else {
        Err(path(PathError::NothingThere))
    }
}

/// [place_for], where a script has its place too.
///
/// # Errors
///
/// As [place_for]; [PathError::Malformed] for a script whose name its file cannot have.
pub(crate) fn place_for_kept(library: &Path, at: &str) -> Result<PathBuf, DataError> {
    match at.strip_prefix(DataRoot::Scripts.prefix()) {
        Some(name) if file_name(name) == name => Ok(library.join("scripts").join(format!("{name}{SCRIPT}"))),
        Some(_) => Err(path(PathError::Malformed)),
        None => place_for(library, at),
    }
}

/// Makes the folder of the file `place` where it is not there.
///
/// # Errors
///
/// [DiskError::Refused] where a link on the way leads out of the library.
pub(crate) fn folder_for(place: &Path) -> Result<&Path, DataError> {
    let folder = place.parent().ok_or(path(PathError::Malformed))?;
    std::fs::create_dir_all(folder).map_err(|error| io(&error))?;
    if folder.canonicalize().map_err(|error| io(&error))? == folder {
        Ok(folder)
    } else {
        Err(disk(DiskError::Refused))
    }
}

/// Whether the file `rest` is one of the saved lists of I2C transactions. A drive may take `I2C` for the same folder.
fn is_i2c(rest: &str) -> bool {
    rest.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(I2C))
}

/// [KEPT] as a path.
pub(crate) fn kept_path() -> DataPathOwned {
    DataPathOwned(MaxLen::new(KEPT.to_owned()).expect("a short path"))
}

/// Why the scripts of this PC give or take none, as a command answers it.
pub(crate) fn script_error(error: &LibraryError) -> DataError {
    match error {
        LibraryError::Exists => disk(DiskError::Exists),
        LibraryError::Unknown => path(PathError::NothingThere),
        LibraryError::NotAScript => DataError::Damaged,
        LibraryError::Io(error) => io(error),
    }
}

/// Everything this PC keeps.
pub(crate) fn infos(held: &Held, library: &Path) -> Result<Vec<EntryInfoOwned>, DataError> {
    let mut all = Vec::new();
    for name in scripts(library).names().map_err(|error| io(&error))? {
        let file = library.join("scripts").join(format!("{name}{SCRIPT}"));
        let Ok(said) = file.symlink_metadata() else { continue };
        all.extend(bare(&format!("{}{name}", DataRoot::Scripts.prefix()), script_kind(), Stamp::of(&said)));
    }
    for list in folder::files(&library.join(I2C))? {
        let at = format!("{}{I2C}/{}", DataRoot::Files.prefix(), list.name);
        all.extend(plain(held, &at, &list));
    }
    let is_list = |file: &Entry| file.name.split_once('/').is_some_and(|(first, _)| first == I2C);
    for file in folder::files(&folder_of(library, DataRoot::Files))?.iter().filter(|file| !is_list(file)) {
        all.extend(plain(held, &format!("{}{}", DataRoot::Files.prefix(), file.name), file));
    }
    for file in folder::files(&folder_of(library, DataRoot::Data))? {
        let Some(name) = file.name.strip_suffix(PROJECT) else { continue };
        all.extend(dataset(held, &format!("{}{name}", DataRoot::Data.prefix()), &file));
    }
    Ok(all)
}

/// A script as a file.
pub(crate) fn script_kind() -> EntryKindOwned {
    file_kind(SCRIPT_TYPE)
}

fn file_kind(media_type: &str) -> EntryKindOwned {
    EntryKindOwned::File {
        media_type: MaxLen::new(media_type.to_owned()).expect("a known media type is short"),
    }
}

/// The file `file` as the entry `at`.
pub(crate) fn on_disk(at: &str, file: &PlainFile) -> Result<EntryInfoOwned, DataError> {
    let kind = if at.starts_with(DataRoot::Scripts.prefix()) {
        script_kind()
    } else {
        file_kind(media_type_from(file, at)?)
    };
    let stamp = Stamp { size: file.size(), changed: file.changed() };
    bare(at, kind, stamp).ok_or(path(PathError::Malformed))
}

/// The entry `at` of a kind; `None` for a path longer than one may be.
pub(crate) fn bare(at: &str, kind: EntryKindOwned, stamp: Stamp) -> Option<EntryInfoOwned> {
    Some(EntryInfoOwned {
        path: DataPathOwned(MaxLen::new(at.to_owned()).ok()?),
        kind,
        size: stamp.size,
        state: EntryStateOwned::Whole,
        is_stale: false,
        is_from_outside: None,
        // a folder does not say who put a file in
        by: ActorId(0),
        by_name: None,
        changed: stamp.changed,
    })
}

/// The plain file `file` as the entry `at`.
pub(crate) fn plain(held: &Held, at: &str, file: &Entry) -> Option<EntryInfoOwned> {
    let stamp = Stamp::of(&file.said);
    let unknown = EntryKindOwned::File { media_type: MaxLen::default() };
    let info = bare(at, unknown, stamp)?;
    Some(held.told(&file.file, stamp, || {
        let opened = PlainFile::open(&file.file).map_err(|error| io(&error));
        match opened.and_then(|opened| media_type_from(&opened, at)) {
            Ok(media_type) => EntryInfoOwned { kind: file_kind(media_type), ..info },
            Err(why) => damaged(info, &why),
        }
    }))
}

/// The table or the grid in the project file `file` as the entry `at`.
fn dataset(held: &Held, at: &str, file: &Entry) -> Option<EntryInfoOwned> {
    let stamp = Stamp::of(&file.said);
    let unknown = EntryKindOwned::Table { rows: Count::new(0), columns: Count::new(0) };
    let info = bare(at, unknown, stamp)?;
    // opened for this alone: a long list would push out what is read
    Some(held.told(&file.file, stamp, || match kept_in(&file.file) {
        Ok(kept) => EntryInfoOwned { kind: kept.kind, state: kept.state, ..info },
        Err(why) => damaged(info, &why),
    }))
}

/// What the project file `file` says of the entry it keeps.
fn kept_in(file: &Path) -> Result<EntryInfoOwned, DataError> {
    let opened = Opened::new(file)?;
    let all = EntryQueryOwned {
        place: sw_api_types::DataPlaceOwned::Project,
        under: None,
        kind: None,
        text: None,
        sort: EntrySort::Path,
    };
    let page = opened.entries.page(&opened.store, &all, None, Vec::new())?;
    page.entries
        .into_inner()
        .into_iter()
        .find(|entry| entry.path.0.as_str() == KEPT)
        .ok_or(path(PathError::NothingThere))
}

fn damaged(info: EntryInfoOwned, why: &DataError) -> EntryInfoOwned {
    EntryInfoOwned {
        state: EntryStateOwned::Damaged { why: cut(&why.to_string()) },
        ..info
    }
}

/// The start of `text` that fits.
pub(crate) fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let start = text.get(..text.floor_char_boundary(MAX)).unwrap_or_default();
    MaxLen::new(start.to_owned()).expect("cut to fit")
}
