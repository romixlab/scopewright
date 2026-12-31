//! The programs named `scopewright-NAME` in the folders of PATH (DATA-24), listed as modules beside those of the module
//! folders.
//!
//! - To be found starts none and allows none. What one does is read from the shape file beside it, and the person allows it
//!   by the hash of its files, or its signature does, as in the module folders.
//! - A folder counts only where nobody but the person and the system can write. A relative or an empty entry of PATH is
//!   another folder in each place a program is started, so it counts for none.
//! - The first of two programs with one name is listed, and the other one is named with what hides it. The module folders go
//!   before PATH, by the name of a program and by the id of its module.
//! - A link is followed once, as package managers put links there. The program has the name of the link, and is read and
//!   started where it really lies. The folder there must count too. A link that leads elsewhere later is another program.
//! - PATH is given by the app, so a test never reads that of its PC.

use crate::Programs;
use crate::judge::{One, Place};
use crate::signed::{SIGNATURE_FILE_SUFFIX, beside};
use crate::start::with_causes;
use eventfull_module_api::SHAPE_FILE_SUFFIX;
use eventfull_module_host::{ModuleFile, path_text, read_module};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use sw_session_host::lock::locked;
use ww_si::Bytes;

/// What the name of a module on PATH begins with.
const PREFIX: &str = "scopewright-";
/// Scopewright's own programs: the app, what starts its newest release, and its worker. A link to one is none either.
const OWN: [&str; 3] = ["scopewright", "scopewright-launch", "sw_worker"];
/// The most entries of PATH that are read.
const FOLDERS_MAX: usize = 64;
/// The most entries of one of its folders. A folder with all programs of a PC has some thousands.
const ENTRIES_MAX: usize = 32_768;
/// The most programs listed of all its folders.
const PROGRAMS_MAX: usize = 64;
/// The most bytes of programs read in one look, as many as of the module folders.
const BYTES_MAX: Bytes<u64> = Bytes::new(4 << 30);

/// Why an empty entry of PATH does not count.
const EMPTY: &str = "an empty entry stands for the folder a program is started in, whichever that is";
/// Why a relative one does not.
const RELATIVE: &str = "it is not a whole path, so it is another folder wherever a program is started";
/// Why one that others can write to does not.
const OPEN_TO_OTHERS: &str = "others than you can write to it, or that is not known";
/// What the person reads of a program without a shape file.
const NO_SHAPE: &str = "It has to be allowed before it can say what it does: no shape file lies beside it, and Scopewright did not \
    start it to find out. This version can't ask a program for that, so it can't be allowed yet. The program writes the file itself \
    when it is run with --shape.";
/// Why a program past [BYTES_MAX] is not read.
const TOO_MUCH: &str = "It is not read: the programs on PATH before it are too large together";

/// What of the folders of PATH is not among the programs listed, and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnPath {
    /// The programs that another one hides.
    pub hidden: Vec<HiddenProgram>,
    /// The entries of PATH that do not count.
    pub skipped: Vec<SkippedFolder>,
}

/// A program on PATH that is not used, as another one of its name goes before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenProgram {
    /// Its whole path, as it can be shown.
    pub path: String,
    /// The path of the one that goes before it.
    pub by: String,
}

/// An entry of PATH whose programs are not listed, or not all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedFolder {
    /// The entry, as it can be shown; empty for an empty one.
    pub folder: String,
    /// Why, as the end of a sentence.
    pub why: String,
}

/// Where the programs on PATH are looked for, and what the last look left out.
#[derive(Default)]
pub(crate) struct Search {
    /// PATH, once the app gave it.
    path: OnceLock<OsString>,
    /// Whether the person switched it off.
    is_off: AtomicBool,
    /// Whether that changed since the last look began.
    is_due: AtomicBool,
    found: Mutex<Arc<OnPath>>,
}

impl Search {
    /// Notes that a look begins: it reads the switch as it is from here on.
    pub(crate) fn begin(&self) {
        self.is_due.store(false, Ordering::Release);
    }

    /// Whether a look is needed, as the switch changed since the last one began.
    pub(crate) fn is_due(&self) -> bool {
        self.is_due.load(Ordering::Acquire)
    }

    /// What lies in the folders now; nothing while it is switched off.
    pub(crate) fn listing(&self) -> Listing {
        let is_off = self.is_off.load(Ordering::Acquire);
        let path = self.path.get().filter(|_| !is_off);
        path.map(|path| Listing::of(path)).unwrap_or_default()
    }

    /// Keeps what a look left out.
    pub(crate) fn keep(&self, found: OnPath) {
        *locked(&self.found) = Arc::new(found);
    }

    /// What the last look left out.
    pub(crate) fn found(&self) -> Arc<OnPath> {
        Arc::clone(&locked(&self.found))
    }
}

impl Programs {
    /// Looks for programs in the folders of `path`, a value of PATH, too. Called once, before [Self::use_programs]; without
    /// it no folder of PATH is read.
    pub fn search_path(&self, path: OsString) {
        // the first one stays: a process has one PATH
        self.kept.path.path.set(path).ok();
    }

    /// Lists the programs on PATH or, unless `is_on`, none of them, from now on. Where that is another answer than before,
    /// they are looked for again, in the background.
    pub fn use_path(self: &Arc<Self>, is_on: bool) {
        let search = &self.kept.path;
        let was_off = search.is_off.swap(!is_on, Ordering::AcqRel);
        if was_off == is_on && search.path.get().is_some() {
            search.is_due.store(true, Ordering::Release);
            // the end of any work looks again where that is due
            self.in_background(|_busy| false);
        }
    }
}

/// What lies in the folders of PATH by its name. No file is read for it.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    /// The folders that count, each once, as the system resolves them.
    folders: Vec<PathBuf>,
    /// The programs in them, in the order of PATH, then by name.
    programs: Vec<Program>,
    skipped: Vec<SkippedFolder>,
}

/// A program by its name in a folder of PATH.
#[derive(Debug)]
struct Program {
    path: PathBuf,
    /// Where the file itself lies, followed once if `path` is a link, or why the link does not count.
    real: Result<PathBuf, String>,
}

impl Program {
    /// The program at `path`; `None` where it is a link to one of Scopewright's own, such as one release under a name of its
    /// own.
    fn of(path: PathBuf) -> Option<Self> {
        if !std::fs::symlink_metadata(&path).is_ok_and(|about| about.is_symlink()) {
            return Some(Self { real: Ok(path.clone()), path });
        }
        let unread = |error: io::Error| format!("It is a link that does not read: {error}");
        let real = match std::fs::canonicalize(&path) {
            Ok(real) if OWN.contains(&name_of(&real).as_str()) => return None,
            real => real.map_err(unread),
        };
        let real = real.and_then(|real| {
            let folder = real.parent().unwrap_or(&real);
            if sw_paths::is_kept_from_others(folder).map_err(unread)? {
                Ok(real)
            } else {
                Err(format!("It is a link into {}, which does not count: {OPEN_TO_OTHERS}", path_text(folder)))
            }
        });
        Some(Self { path, real })
    }

    /// Its real path as it can be shown, where that is another one.
    fn elsewhere(&self) -> Option<String> {
        self.real.as_ref().ok().filter(|real| **real != self.path).map(|real| path_text(real))
    }
}

impl Listing {
    /// What lies in the folders of `path`, a value of PATH.
    pub(crate) fn of(path: &OsStr) -> Self {
        let mut listing = Self::default();
        for (at, entry) in std::env::split_paths(path).enumerate() {
            if at == FOLDERS_MAX {
                listing.skip(
                    &entry,
                    format!("PATH has more than {FOLDERS_MAX} folders, and this one and those after it are not read"),
                );
                break;
            }
            listing.add(&entry);
        }
        listing
    }

    /// Adds the programs of `entry` of PATH, or why it does not count. One that is not there has none.
    fn add(&mut self, entry: &Path) {
        let folder = match counted(entry) {
            Ok(Some(folder)) if !self.folders.contains(&folder) => folder,
            Ok(_) => return,
            Err(why) => return self.skip(entry, why),
        };
        // Windows resolves a path to a form that no person writes
        let programs = programs(if cfg!(windows) { entry } else { &folder }, ENTRIES_MAX);
        self.folders.push(folder);
        match programs {
            Ok(mut programs) => {
                let room = PROGRAMS_MAX.saturating_sub(self.programs.len());
                if programs.len() > room {
                    programs.truncate(room);
                    self.skip(entry, format!("PATH has more than {PROGRAMS_MAX} modules, and the rest is not listed"));
                }
                self.programs.append(&mut programs);
            }
            Err(why) => self.skip(entry, why),
        }
    }

    fn skip(&mut self, entry: &Path, why: String) {
        self.skipped.push(SkippedFolder { folder: path_text(entry), why });
    }

    /// The paths whose change makes another look necessary: the folders, and the files of each program.
    pub(crate) fn files(&self) -> impl Iterator<Item = PathBuf> {
        let of_program = |program: &Program| {
            let real = program.real.as_ref().unwrap_or(&program.path);
            [
                program.path.clone(),
                real.clone(),
                beside(real, SHAPE_FILE_SUFFIX),
                beside(real, SIGNATURE_FILE_SUFFIX),
            ]
        };
        self.folders.iter().cloned().chain(self.programs.iter().flat_map(of_program))
    }

    /// Reads the files of the programs and adds them to `found`, those of the module folders, which go before them. What was
    /// left out.
    pub(crate) fn read(self, found: &mut Vec<One>) -> OnPath {
        self.read_within(found, Room(BYTES_MAX))
    }

    /// [Self::read], as far as `room` has room for the programs.
    fn read_within(self, found: &mut Vec<One>, mut room: Room) -> OnPath {
        let id = |one: &One| one.file.as_ref().ok().map(|file| file.shape.module.clone());
        let ids: BTreeMap<String, String> = found.iter().filter_map(|one| Some((id(one)?, one.path.clone()))).collect();
        let mut names: BTreeMap<String, String> =
            found.iter().map(|one| (plain_name(OsStr::new(&one.program)), one.path.clone())).collect();
        let mut reals: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut hidden = Vec::new();
        for program in self.programs {
            let (name, path) = (name_of(&program.path), path_text(&program.path));
            // two links to one program are one, too
            let same = program.real.as_ref().ok().and_then(|real| reals.get(real));
            if let Some(by) = names.get(&name).or(same) {
                hidden.push(HiddenProgram { path, by: by.clone() });
                continue;
            }
            names.insert(name, path.clone());
            let real = program.elsewhere();
            let file = program.real.and_then(|real| {
                let file = room.read(&real);
                reals.insert(real, path.clone());
                file
            });
            let one = One { real, ..One::new(&program.path, Place::Path, file) };
            match id(&one).and_then(|id| ids.get(&id)) {
                Some(by) => hidden.push(HiddenProgram { path, by: by.clone() }),
                None => found.push(one),
            }
        }
        OnPath { hidden, skipped: self.skipped }
    }
}

/// The folder that `entry` of PATH leads to, `None` where there is none, or why it does not count.
fn counted(entry: &Path) -> Result<Option<PathBuf>, String> {
    if entry.as_os_str().is_empty() {
        return Err(EMPTY.to_owned());
    }
    if !entry.is_absolute() {
        return Err(RELATIVE.to_owned());
    }
    let unread = |error: io::Error| format!("it does not read: {error}");
    let folder = match std::fs::canonicalize(entry) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        resolved => resolved.map_err(unread)?,
    };
    if sw_paths::is_kept_from_others(&folder).map_err(unread)? {
        Ok(Some(folder))
    } else {
        Err(OPEN_TO_OTHERS.to_owned())
    }
}

/// The programs of `folder` that are named as modules, by name, or why they are not listed: also where it has more than
/// `entries_max` files and folders.
fn programs(folder: &Path, entries_max: usize) -> Result<Vec<Program>, String> {
    let unread = |error: io::Error| format!("it does not read: {error}");
    let mut programs = Vec::new();
    for (at, entry) in std::fs::read_dir(folder).map_err(unread)?.enumerate() {
        if at == entries_max {
            return Err(format!("it has more than {entries_max} files and folders"));
        }
        let entry = entry.map_err(unread)?;
        if is_named(&entry.file_name()) && is_program(&entry.path()) {
            programs.extend(Program::of(entry.path()));
        }
    }
    programs.sort_by(|one: &Program, other| one.path.cmp(&other.path));
    Ok(programs)
}

/// `name` as two programs are compared by: where the system does so, without the case and the extension of a program.
fn plain_name(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    if cfg!(windows) {
        let name = name.to_ascii_lowercase();
        name.strip_suffix(std::env::consts::EXE_SUFFIX).unwrap_or(&name).to_owned()
    } else {
        name.into_owned()
    }
}

/// The [plain_name] of the file `program`.
fn name_of(program: &Path) -> String {
    plain_name(program.file_name().unwrap_or_default())
}

/// Whether a program called `name` is a module: `scopewright-NAME`, and neither one of Scopewright's own nor a file beside
/// a program.
fn is_named(name: &OsStr) -> bool {
    let name = plain_name(name);
    let is_beside = [SHAPE_FILE_SUFFIX, SIGNATURE_FILE_SUFFIX].iter().any(|suffix| name.ends_with(suffix));
    name.strip_prefix(PREFIX).is_some_and(|rest| !rest.is_empty()) && !is_beside && !OWN.contains(&name.as_str())
}

/// Whether the system would start `file` as a program, or the file it links to.
#[cfg(unix)]
fn is_program(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    /// The right to execute, of the owner, the group or others.
    const EXECUTE: u32 = 0o111;

    std::fs::metadata(file).is_ok_and(|about| about.is_file() && about.permissions().mode() & EXECUTE != 0)
}

/// Whether the system would start `file` as a program, or the file it links to.
#[cfg(not(unix))]
fn is_program(file: &Path) -> bool {
    file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")) && file.is_file()
}

/// The bytes of programs that may still be read.
struct Room(Bytes<u64>);

impl Room {
    /// What the files of `program`, which is no link, say, or why they do not read. It is never started.
    fn read(&mut self, program: &Path) -> Result<ModuleFile, String> {
        let about = |file: &Path| std::fs::symlink_metadata(file).ok();
        if about(&beside(program, SHAPE_FILE_SUFFIX)).is_none() {
            return Err(NO_SHAPE.to_owned());
        }
        let len = about(program).map_or(0, |about| about.len());
        let left = self.0.get().checked_sub(len).ok_or(TOO_MUCH)?;
        self.0 = Bytes::new(left);
        read_module(program).map_err(|error| with_causes(&error))
    }
}

#[cfg(test)]
#[path = "tests/on_path.rs"]
mod tests;
