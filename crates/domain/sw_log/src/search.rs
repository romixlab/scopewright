//! The firmware file of a device on this PC, found by its build id (LOG-1).
//!
//! The places and their order are those of WireWeaver's own tools: what `WW_ELF_PATH` names, the folders under
//! `[elf] dirs` in `ww/config.toml`, and the cache `ww/elf`, where a file is called by its build id. Every file is
//! foreign: how much of it is read has a limit, and one that is broken is passed over.

use crate::build_id::BuildId;
use crate::firmware::{FILE_MAX, Firmware, FirmwareError, Fit};
use crate::opened::{Opened, Origin, Problem, SettingsError};
use object::{Object as _, ReadCache};
use serde::Deserialize;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use ww_log::DefmtInfoOwned;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The variable with files and folders of firmware files, separated as `PATH` is.
pub const PATH_VARIABLE: &str = "WW_ELF_PATH";
/// The largest settings of ww that are read.
pub const SETTINGS_MAX: Bytes<u64> = Bytes::new(1 << 20);
/// Most files and folders looked at, named by the variable and the settings together.
pub const PLACES_MAX: Count<Item, u32> = Count::new(64);
/// Most entries of one folder looked at.
pub const FILES_MAX: Count<Item, u32> = Count::new(2_000);
/// Most bytes of one file read to learn its build id. A broken file may name the same bytes again and again.
const LOOK_MAX: Bytes<u64> = Bytes::new(64 << 20);

/// Tells two files being written by this process apart.
static WRITTEN: AtomicU64 = AtomicU64::new(0);

/// Which system's folders are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// Linux and the other systems with the folders of XDG.
    Xdg,
    /// macOS.
    Mac,
    /// Windows.
    Windows,
}

impl System {
    /// The one this program runs on.
    pub const fn this() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Xdg
        }
    }
}

/// Where firmware files are looked for. Making it reads no file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    /// What [PATH_VARIABLE] holds.
    pub variable: Option<OsString>,
    /// The person's home folder, which a leading `~` in the settings means.
    pub home: Option<PathBuf>,
    /// The file of ww's settings.
    pub settings: Option<PathBuf>,
    /// The folder of the cache.
    pub cache: Option<PathBuf>,
}

/// What a search found.
#[derive(Debug, Default)]
pub struct Search {
    /// The file of the device's build; `None` when there is none.
    pub opened: Option<Opened>,
    /// What could not be looked at.
    pub problems: Vec<Problem>,
}

/// The part of ww's settings that is read.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Settings {
    elf: ElfSettings,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ElfSettings {
    dirs: Vec<PathBuf>,
}

impl Roots {
    /// Those of `system`, whose environment variables `var` reads.
    pub fn of(system: System, var: impl Fn(&str) -> Option<OsString>) -> Self {
        let folder = |name: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home = folder(if system == System::Windows { "USERPROFILE" } else { "HOME" });
        let under_home = |path: &str| home.as_ref().map(|home| home.join(path));
        let (settings, cache) = match system {
            System::Xdg => (
                folder("XDG_CONFIG_HOME").or_else(|| under_home(".config")),
                folder("XDG_CACHE_HOME").or_else(|| under_home(".cache")),
            ),
            System::Mac => (under_home("Library/Application Support"), under_home("Library/Caches")),
            System::Windows => (folder("APPDATA"), folder("LOCALAPPDATA")),
        };
        Self {
            variable: var(PATH_VARIABLE).filter(|paths| !paths.is_empty()),
            settings: settings.map(|folder| folder.join("ww").join("config.toml")),
            cache: cache.map(|folder| folder.join("ww").join("elf")),
            home,
        }
    }

    /// Those of this PC and this process.
    pub fn this_pc() -> Self {
        Self::of(System::this(), |name| std::env::var_os(name))
    }

    /// Looks for the file of the firmware that said `info`, in the order of the places. It reads files: call it on a
    /// thread of its own. Without a build id nothing is looked for.
    pub fn search(&self, info: &DefmtInfoOwned) -> Search {
        let mut search = Search::default();
        let Some(id) = BuildId::of(info.build_id.as_slice()) else {
            return search;
        };
        let wanted = Wanted { name: id.file_name(), id, info };
        for (origin, place) in self.places(&mut search.problems) {
            search.opened = wanted.at(&origin, &place, &mut search.problems);
            if search.opened.is_some() {
                return search;
            }
        }
        if let Some(cache) = &self.cache {
            search.opened = wanted.named_in(&Origin::Cache, cache, &mut search.problems);
        }
        search
    }

    /// The files and folders that are named, the first [PLACES_MAX] of them.
    fn places(&self, problems: &mut Vec<Problem>) -> Vec<(Origin, PathBuf)> {
        let named = self.variable.iter().flat_map(std::env::split_paths);
        let named = named.filter(|path| !path.as_os_str().is_empty()).map(|path| (Origin::Variable, path));
        let folders = self.settings.as_deref().map_or_else(Vec::new, |path| {
            folders_of(path).unwrap_or_else(|source| {
                problems.push(Problem::Settings { path: path.to_owned(), source });
                Vec::new()
            })
        });
        let folders = folders.into_iter().map(|folder| (Origin::Configured, self.at_home(folder)));
        let mut places: Vec<_> = named.chain(folders).collect();
        let max = PLACES_MAX.get() as usize;
        if let Some((_, from)) = places.get(max) {
            problems.push(Problem::TooManyPlaces { from: from.clone() });
            places.truncate(max);
        }
        places
    }

    /// `path` with the home folder in the place of a leading `~`.
    fn at_home(&self, path: PathBuf) -> PathBuf {
        match (path.strip_prefix("~"), &self.home) {
            (Ok(rest), Some(home)) => home.join(rest),
            _ => path,
        }
    }

    /// Keeps the file `elf` of the build `id` in the cache, whole or not at all. Gives back where it is.
    ///
    /// # Errors
    ///
    /// When it cannot be written, or this PC has no folder for it.
    pub fn keep(&self, id: &BuildId, elf: &[u8]) -> io::Result<PathBuf> {
        let none = || io::Error::new(io::ErrorKind::NotFound, "this PC has no cache folder");
        let cache = self.cache.as_ref().ok_or_else(none)?;
        fs::create_dir_all(cache)?;
        let path = cache.join(id.file_name());
        let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
        let part = cache.join(format!(".{id}.{}.{number}.part", std::process::id()));
        let written = write_new(&part, elf).and_then(|()| fs::rename(&part, &path));
        if let Err(error) = written {
            // the error of the write is the one to tell
            fs::remove_file(&part).ok();
            return Err(error);
        }
        Ok(path)
    }
}

/// Writes `bytes` to the file `path`, which must not be there yet.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// The folders under `[elf] dirs` of ww's settings at `path`; none when there are no settings.
fn folders_of(path: &Path) -> Result<Vec<PathBuf>, SettingsError> {
    let file = match File::open(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        opened => opened.map_err(SettingsError::Io)?,
    };
    let mut text = Vec::new();
    file.take(SETTINGS_MAX.get() + 1).read_to_end(&mut text).map_err(SettingsError::Io)?;
    if text.len() as u64 > SETTINGS_MAX.get() {
        return Err(SettingsError::TooLarge);
    }
    let settings: Settings = toml::from_slice(&text).map_err(|error| SettingsError::Unreadable(error.message().to_owned()))?;
    Ok(settings.elf.dirs)
}

/// The file a search is for.
struct Wanted<'a> {
    id: BuildId,
    /// What it is called in a folder of files named by their build ids.
    name: String,
    info: &'a DefmtInfoOwned,
}

impl Wanted<'_> {
    /// The file at `place`, which is the file itself or a folder with it.
    fn at(&self, origin: &Origin, place: &Path, problems: &mut Vec<Problem>) -> Option<Opened> {
        let unreadable = |source| Problem::Unreadable { path: place.to_owned(), source };
        match fs::metadata(place) {
            Err(error) => {
                problems.push(unreadable(error));
                None
            }
            Ok(about) if about.is_dir() => {
                let named = self.named_in(origin, place, problems);
                named.or_else(|| self.among(origin, place, problems))
            }
            Ok(_) if self.is_file_of_build(place) => self.open(origin, place, problems),
            Ok(_) => None,
        }
    }

    /// The file called by the build id in `folder`.
    fn named_in(&self, origin: &Origin, folder: &Path, problems: &mut Vec<Problem>) -> Option<Opened> {
        let path = folder.join(&self.name);
        path.is_file().then(|| self.open(origin, &path, problems)).flatten()
    }

    /// The file among those of `folder`, called as it may be. Folders in it are not entered.
    fn among(&self, origin: &Origin, folder: &Path, problems: &mut Vec<Problem>) -> Option<Opened> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(source) => {
                problems.push(Problem::Unreadable { path: folder.to_owned(), source });
                return None;
            }
        };
        // a stripped copy may lie beside the file, with the same build id and without the texts
        let mut unfit = Vec::new();
        for (looked, entry) in (0..).zip(entries) {
            if looked >= FILES_MAX.get() {
                problems.push(Problem::TooManyFiles { folder: folder.to_owned() });
                break;
            }
            // an entry that went meanwhile is no file to use
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            // the one of this name was opened before
            if entry.file_name() != self.name.as_str() && self.is_file_of_build(&path) {
                let opened = self.open(origin, &path, &mut unfit);
                if opened.is_some() {
                    return opened;
                }
                unfit.truncate(1);
            }
        }
        problems.append(&mut unfit);
        None
    }

    /// Whether `path` is a file of the device's build. One that cannot be read or is no firmware is none.
    fn is_file_of_build(&self, path: &Path) -> bool {
        let is_file = fs::metadata(path).is_ok_and(|about| about.is_file() && about.len() <= FILE_MAX.get());
        is_file && build_id_of(path).is_some_and(|id| self.id.is(&id))
    }

    /// The file at `path` when it reads the log of the device.
    fn open(&self, origin: &Origin, path: &Path, problems: &mut Vec<Problem>) -> Option<Opened> {
        let firmware = Firmware::open(path).and_then(|firmware| match firmware.fits(self.info)? {
            Fit::Same => Ok(firmware),
            Fit::Unproven => Err(FirmwareError::OtherBuild),
        });
        match firmware {
            Ok(firmware) => Some(Opened {
                firmware: Arc::new(firmware),
                origin: origin.clone(),
                path: Some(path.to_owned()),
            }),
            Err(source) => {
                problems.push(Problem::Unfit { path: path.to_owned(), source });
                None
            }
        }
    }
}

/// The build id of the file at `path`, read without the rest of the file; `None` when it has none.
fn build_id_of(path: &Path) -> Option<Vec<u8>> {
    let file = Budgeted { file: File::open(path).ok()?, left: LOOK_MAX };
    let cache = ReadCache::new(file);
    let elf = object::File::parse(&cache).ok()?;
    elf.build_id().ok().flatten().map(<[u8]>::to_vec)
}

/// A file of which only so many bytes are read.
struct Budgeted {
    file: File,
    left: Bytes<u64>,
}

impl Read for Budgeted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.left.get() {
            return Err(io::Error::other("the file names more bytes than are read"));
        }
        let read = self.file.read(buf)?;
        self.left = Bytes::new(self.left.get().saturating_sub(read as u64));
        Ok(read)
    }
}

impl Seek for Budgeted {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}
