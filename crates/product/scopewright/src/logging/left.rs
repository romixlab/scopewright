//! The log projects beside the one a run writes: those of an earlier file format, and those of a window that has closed
//! since (PLAT-15). The writer's keep rule trims its own project alone, so a start holds these to the same rule: one whose
//! last record is older than the rule keeps goes whole, and the oldest go first where all take more than it lets them.
//!
//! How old and how large they are is told by the names, times and sizes of their files. Only what a log is made of is ever
//! deleted: a folder of a log's name that holds piece files and nothing else. A link is never followed, a project that a
//! process writes stays, and so does one that is damaged, as nobody can tell what would be lost.

use eventfull_store::{ProjectFile, Refused, StoreError};
use exact_units::{Bytes, Secs};
use logweaver::{PassedOver, PassedWhy};
use logweaver_marks::{info, warn};
use std::fs::{DirEntry, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Most log projects a start looks at; the rest wait for the next one.
const PROJECTS_MAX: usize = 256;

/// Most piece files of a project that is deleted: one with more is no log of this app.
const PIECES_MAX: usize = 4_096;

/// What the logs are held to.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rule {
    /// How long a log is kept after its last record.
    pub(super) age_max: Secs<u64>,
    /// Most bytes all logs take together.
    pub(super) bytes_max: Bytes<u64>,
}

/// One log project, known by its files alone.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Project {
    path: PathBuf,
    /// Its piece files, the oldest first: never none.
    pieces: Vec<PathBuf>,
    bytes: Bytes<u64>,
    /// When its newest file was last written.
    written: SystemTime,
}

/// Holds the log projects beside `own`, the one this run writes, to `rule` at the time `now`. `passed` are those the start
/// passed over. What cannot be deleted stays, and the log says so.
pub(super) fn clear(own: &Path, passed: &[PassedOver], rule: Rule, now: SystemTime) {
    let (Some(logs), Some(first)) = (own.parent(), own.file_name().and_then(|name| name.to_str())) else {
        return;
    };
    let beside = match beside(logs, first) {
        Ok(beside) => beside,
        Err(error) => return not_deleted(&error),
    };
    let written_now = Project::at(own).ok().flatten().map_or(Bytes::new(0), |own| own.bytes);
    for project in going(beside, written_now, rule, now) {
        if !is_readable(&project.path, passed) {
            continue;
        }
        match project.delete() {
            Ok(true) => {
                let name = project.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                info!("an old log was deleted: {name}", name = name.as_str());
            }
            Ok(false) => {}
            Err(error) => not_deleted(&error),
        }
    }
}

fn not_deleted(error: &io::Error) {
    let error = error.to_string();
    warn!("an old log was not deleted: {error}", error = error.as_str());
}

/// The log projects in the folder `logs` but the one named `own`.
fn beside(logs: &Path, own: &str) -> io::Result<Vec<Project>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(logs)? {
        let entry = entry?;
        let is_log = entry.file_name().to_str().is_some_and(|name| name != own && is_log_name(name));
        // the type of the entry itself: a link is no folder here
        if is_log && entry.file_type()?.is_dir() {
            found.extend(Project::at(&entry.path())?);
        }
        if found.len() >= PROJECTS_MAX {
            break;
        }
    }
    Ok(found)
}

/// Whether the app names a log project so: `scopewright`, `scopewright_1` and on.
fn is_log_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(crate::names::APP_ID) else {
        return false;
    };
    let number = rest.strip_prefix('_').and_then(|digits| Some((digits, digits.parse::<u16>().ok()?)));
    rest.is_empty() || number.is_some_and(|(digits, number)| number > 0 && number.to_string() == digits)
}

/// The number of the piece file `name`, as `00000042-2026-12-12.wwt`; `None` for any other file.
fn piece_number(name: &str) -> Option<u64> {
    let stem = name.strip_suffix(".wwt")?;
    let (digits, label) = stem.split_once('-').map_or((stem, None), |(digits, label)| (digits, Some(label)));
    let number: u64 = digits.parse().ok()?;
    let is_label = |label: &str| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    (format!("{number:08}") == digits && label.is_none_or(is_label)).then_some(number)
}

/// Those of `projects` that `rule` lets go at `now`, where the run's own log takes `own`.
fn going(mut projects: Vec<Project>, own: Bytes<u64>, rule: Rule, now: SystemTime) -> Vec<Project> {
    projects.sort_by(|a, b| b.written.cmp(&a.written));
    let age_max = Duration::from(rule.age_max);
    let mut all = own;
    projects.retain(|project| {
        // counted also where it goes: the older ones go with it
        all = all.saturating_add(project.bytes);
        // one written later than now, by a clock set back since, is not old
        let is_old = now.duration_since(project.written).is_ok_and(|age| age > age_max);
        is_old || all > rule.bytes_max
    });
    projects
}

/// Whether the project at `path` reads, here or by the release whose format it has; one that is damaged does neither.
fn is_readable(path: &Path, passed: &[PassedOver]) -> bool {
    match passed.iter().find(|passed| passed.path == path).map(|passed| &passed.why) {
        Some(PassedWhy::OtherFormat { .. }) => true,
        Some(PassedWhy::Unreadable(error)) => is_of_format(error),
        None => ProjectFile::read_state(path).map_or_else(|error| is_of_format(&error), |_| true),
    }
}

/// Whether `error` says that a project is of another format, not that it is damaged.
const fn is_of_format(error: &StoreError) -> bool {
    matches!(
        error,
        StoreError::Refused(Refused::WireLine { .. } | Refused::OtherFormat { .. } | Refused::OtherLayout { .. })
    )
}

impl Project {
    /// The project at `path`; `None` for a folder that holds anything but piece files, or none of them.
    fn at(path: &Path) -> io::Result<Option<Self>> {
        let mut numbered = Vec::new();
        let (mut bytes, mut written) = (Bytes::new(0), SystemTime::UNIX_EPOCH);
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let Some((number, size, at)) = piece(&entry)?.filter(|_| numbered.len() < PIECES_MAX) else {
                return Ok(None);
            };
            bytes = bytes.saturating_add(size);
            written = written.max(at);
            numbered.push((number, entry.path()));
        }
        numbered.sort();
        let pieces: Vec<PathBuf> = numbered.into_iter().map(|(_, path)| path).collect();
        Ok((!pieces.is_empty()).then(|| Self { path: path.to_owned(), pieces, bytes, written }))
    }

    /// Deletes it, unless a process writes it or wrote it since it was looked at; whether it went.
    ///
    /// The oldest piece goes first, so a deletion cut short leaves the newest. The lock of that one is held until all is gone:
    /// a start meanwhile takes another project.
    fn delete(&self) -> io::Result<bool> {
        let Some(newest) = self.pieces.last() else {
            return Ok(false);
        };
        let Some(lock) = lock(newest)? else {
            return Ok(false);
        };
        if Self::at(&self.path)?.as_ref() != Some(self) {
            return Ok(false);
        }
        self.pieces.iter().try_for_each(std::fs::remove_file)?;
        // an empty folder alone: what came into it meanwhile stays
        std::fs::remove_dir(&self.path)?;
        drop(lock);
        Ok(true)
    }
}

/// The number, the size and the time of the piece file `entry`; `None` for a link, a folder or a file of another name.
fn piece(entry: &DirEntry) -> io::Result<Option<(u64, Bytes<u64>, SystemTime)>> {
    let Some(number) = entry.file_name().to_str().and_then(piece_number) else {
        return Ok(None);
    };
    // of the entry itself, not of what a link points to
    let told = entry.metadata()?;
    if !told.is_file() {
        return Ok(None);
    }
    Ok(Some((number, Bytes::new(told.len()), told.modified()?)))
}

/// The lock a writer of the piece file at `path` holds; `None` while one does.
fn lock(path: &Path) -> io::Result<Option<File>> {
    /// What Windows answers where a writer has the file open: `ERROR_SHARING_VIOLATION`.
    const SHARED_OUT: i32 = 32;
    let file = match File::options().read(true).append(true).open(path) {
        Ok(file) => file,
        Err(error) if cfg!(windows) && error.raw_os_error() == Some(SHARED_OUT) => return Ok(None),
        Err(error) => return Err(error),
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{Project, Rule, going, is_log_name, piece_number};
    use exact_units::{Bytes, Secs};
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    const RULE: Rule = Rule { age_max: Secs::new(100), bytes_max: Bytes::new(1_000) };

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000)
    }

    /// A project of `bytes` whose last record is `age` old.
    fn project(name: &str, bytes: u64, age: Duration) -> Project {
        Project {
            path: PathBuf::from(name),
            pieces: vec![PathBuf::from("00000000.wwt")],
            bytes: Bytes::new(bytes),
            written: now() - age,
        }
    }

    fn gone(projects: Vec<Project>, own: u64) -> Vec<String> {
        let gone = going(projects, Bytes::new(own), RULE, now());
        gone.into_iter().map(|project| project.path.display().to_string()).collect()
    }

    #[test]
    fn a_log_goes_once_it_is_older_than_the_rule_keeps() {
        let at = project("at", 1, Duration::from_secs(100));
        let past = project("past", 1, Duration::from_secs(101));
        let mut later = project("later", 1, Duration::ZERO);
        later.written = now() + Duration::from_secs(500);
        assert_eq!(gone(vec![at, past, later], 0), ["past"]);
    }

    #[test]
    fn the_oldest_go_first_where_all_take_too_much() {
        let logs = || {
            vec![
                project("oldest", 300, Duration::from_secs(30)),
                project("newest", 300, Duration::from_secs(10)),
                project("middle", 300, Duration::from_secs(20)),
            ]
        };
        assert!(gone(logs(), 100).is_empty(), "1000 bytes in all");
        assert_eq!(gone(logs(), 101), ["oldest"]);
        assert_eq!(gone(logs(), 1_000), ["newest", "middle", "oldest"], "the run's own stays");
    }

    #[test]
    fn only_names_the_app_gives_are_logs() {
        for log in ["scopewright", "scopewright_1", "scopewright_64"] {
            assert!(is_log_name(log), "{log}");
        }
        for other in [
            "scopewright_",
            "scopewright_0",
            "scopewright_01",
            "scopewright_old",
            "scopewright-1",
            "scopewrights",
            "notes",
        ] {
            assert!(!is_log_name(other), "{other}");
        }
    }

    #[test]
    fn only_names_the_log_gives_are_pieces() {
        assert_eq!(piece_number("00000000.wwt"), Some(0));
        assert_eq!(piece_number("00000042-2026-12-12.wwt"), Some(42));
        for other in ["42.wwt", "00000042-.wwt", "00000042-a b.wwt", "00000042.txt", "notes.wwt", ".wwt"] {
            assert_eq!(piece_number(other), None, "{other}");
        }
    }
}
