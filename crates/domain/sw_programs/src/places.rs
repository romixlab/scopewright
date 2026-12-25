//! Where the programs of modules lie, and the file of what the person allowed.

use core::time::Duration;
use eventfull_module_host::{AllowList, KeptList, ModuleFolder, Place, path_text};
use std::fs::{File, TryLockError};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;
use sw_paths::Folders;

/// The folder of modules, beside the app and in the person's folder.
const MODULES: &str = "modules";
/// The app's own folder for what is kept of them. Its name is from when they wrote exports alone: what was allowed then is
/// in it, and older versions still use it.
const OWN: &str = "export_modules";
/// The file of what the person allowed, in [OWN].
const LIST: &str = "allowed.txt";
/// The file that is locked while the list changes, in [OWN].
const LOCK: &str = "allowed.lock";
/// The folder the started programs work in, in [OWN].
const WORK: &str = "running";
/// The most bytes of the list's file that are read.
const LIST_BYTES_MAX: u64 = 4 << 20;
/// Time between two tries to get the turn to change the list.
const TURN_EVERY: Duration = Duration::from_millis(20);

/// The folders of the programs, and of what is kept of them.
#[derive(Clone)]
pub(crate) struct Places {
    /// `modules` beside the app; `None` where the system does not say where the app is.
    app: Option<PathBuf>,
    /// `modules` in the person's folder.
    person: PathBuf,
    /// The app's own folder for the list and the running programs.
    pub(crate) own: PathBuf,
}

impl Places {
    pub(crate) fn of(folders: &Folders) -> Self {
        let app = std::env::current_exe().ok();
        Self {
            app: app.as_deref().and_then(Path::parent).map(|beside| beside.join(MODULES)),
            person: folders.home().join(MODULES),
            own: folders.root().join(OWN),
        }
    }

    pub(crate) fn list(&self) -> PathBuf {
        self.own.join(LIST)
    }

    pub(crate) fn work(&self) -> PathBuf {
        self.own.join(WORK)
    }

    /// The module folders, the app's first.
    pub(crate) fn modules(&self) -> Vec<ModuleFolder> {
        let app = self.app.iter().map(|path| ModuleFolder { path: path.clone(), place: Place::App });
        app.chain([ModuleFolder { path: self.person.clone(), place: Place::Person }]).collect()
    }
}

/// Whether `path` lies in a folder of module programs or of what the person allowed, which no agent, tool or script
/// reads or writes over the API, whatever its reach. A path that does not resolve counts as inside.
pub fn closed(folders: &Folders, path: &Path) -> bool {
    let places = Places::of(folders);
    let mut all = places.app.iter().chain([&places.person, &places.own]);
    all.any(|folder| sw_actors::lies_in(folder, path).unwrap_or(true) || is_same_by_case(folder, path))
}

/// Whether `path` leads through a name that a system which ignores the case of names takes for `folder`, also while
/// neither is there.
fn is_same_by_case(folder: &Path, path: &Path) -> bool {
    let (Some(name), Some(parent)) = (folder.file_name(), folder.parent()) else {
        return false;
    };
    let is_in = |a: &Path, b: &Path| sw_actors::lies_in(a, b).unwrap_or(true);
    path.ancestors()
        .filter(|part| part.file_name().is_some_and(|found| found.eq_ignore_ascii_case(name)))
        .filter_map(Path::parent)
        .any(|beside| is_in(parent, beside) && is_in(beside, parent))
}

/// The list of what the person allowed, from its file. None allows nothing.
pub(crate) fn read_list(places: &Places) -> Result<KeptList, String> {
    let file = places.list();
    let shown = path_text(&file);
    let not_read = |why: String| format!("What you allowed is not read, so no program of a module is used: {why}. The file is {shown}.");
    let mut text = String::new();
    match File::open(&file) {
        Ok(open) => open.take(LIST_BYTES_MAX + 1).read_to_string(&mut text).map_err(|e| not_read(e.to_string()))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(KeptList::default()),
        Err(e) => return Err(not_read(e.to_string())),
    };
    if u64::try_from(text.len()).is_ok_and(|len| len > LIST_BYTES_MAX) {
        return Err(not_read("it is too long".to_owned()));
    }
    AllowList::parse(&text).map_err(|e| not_read(e.to_string()))
}

/// Waits up to `wait_max` for the turn to change the list, which ends when the answer is dropped: another Scopewright of
/// this person takes turns too, so none writes over what the other just changed. An error where the turn does not come, or
/// the disk gives none.
pub(crate) fn lock_list(places: &Places, wait_max: Duration) -> io::Result<File> {
    make_private(&places.own)?;
    let mut options = File::options();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(places.own.join(LOCK))?;
    let begun = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if begun.elapsed() < wait_max => std::thread::sleep(TURN_EVERY),
            Err(TryLockError::WouldBlock) => {
                let why = "another Scopewright holds the list of allowed programs, close it";
                return Err(io::Error::new(io::ErrorKind::TimedOut, why));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

/// Writes `list` whole or not at all, in a file only this person opens.
pub(crate) fn write_list(places: &Places, list: &AllowList) -> io::Result<()> {
    make_private(&places.own)?;
    let new = places.own.join(format!(".{LIST}.{}.new", std::process::id()));
    let written = write_new(&new, &list.to_text()).and_then(|()| std::fs::rename(&new, places.list()));
    if written.is_err() {
        // the error of the write is the one to tell
        std::fs::remove_file(&new).ok();
    }
    written
}

/// Writes `text` to `file`, on the disk when this returns.
fn write_new(file: &Path, text: &str) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut open = options.open(file)?;
    open.write_all(text.as_bytes())?;
    open.sync_all()
}

/// Makes `folder`, and lets no other person into it.
pub(crate) fn make_private(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Places, closed, lock_list, read_list, write_list};
    use core::time::Duration;
    use eventfull_module_host::AllowList;
    use sw_paths::Folders;

    #[test]
    fn a_list_not_there_allows_nothing_and_one_that_does_not_read_says_so() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let places = Places::of(&Folders::under(root.path().to_owned()));
        assert_eq!(read_list(&places).expect("none yet").list.to_text(), AllowList::default().to_text());
        write_list(&places, &AllowList::default()).expect("written");
        assert!(read_list(&places).is_ok());
        std::fs::write(places.list(), "not a hash\n").expect("written over");
        assert!(read_list(&places).is_err_and(|why| why.contains("line 1")), "names the line");
    }

    #[test]
    fn one_at_a_time_changes_the_list() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let places = Places::of(&Folders::under(root.path().to_owned()));
        let turn = lock_list(&places, Duration::ZERO).expect("the first");
        let late = lock_list(&places, Duration::ZERO).expect_err("taken");
        assert_eq!(late.kind(), std::io::ErrorKind::TimedOut, "it does not wait for ever");
        drop(turn);
        lock_list(&places, Duration::ZERO).expect("free again");
    }

    #[cfg(unix)]
    #[test]
    fn the_list_is_for_this_person_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("a scratch folder");
        let places = Places::of(&Folders::under(root.path().to_owned()));
        write_list(&places, &AllowList::default()).expect("written");
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode(&places.own), mode(&places.list())), (0o700, 0o600));
    }

    #[test]
    fn the_folders_are_closed_by_any_spelling_before_they_are_there() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = Folders::under(root.path().to_owned());
        for inside in [
            "modules/a/export_a",
            "MODULES/a",
            "export_modules/allowed.txt",
            "Export_Modules/new",
        ] {
            assert!(closed(&folders, &root.path().join(inside)), "{inside}");
        }
        for outside in ["projects/modules/a.csv", "modules.csv", "out.csv"] {
            assert!(!closed(&folders, &root.path().join(outside)), "{outside}");
        }
    }
}
