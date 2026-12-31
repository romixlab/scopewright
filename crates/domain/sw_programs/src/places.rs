//! Where the programs of modules lie, and the file of what the person allowed.

use crate::known::Known;
use crate::switched::Switched;
use core::time::Duration;
use eventfull_module_host::{AllowList, KeptList, ModuleFolder, Place, path_text};
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use sw_paths::Folders;

/// The folder of modules, beside the app and in the person's folder.
const MODULES: &str = "modules";
/// The app's own folder for what is kept of them. Its name is from when they wrote exports alone: what was allowed then is
/// in it, and older versions still use it.
const OWN: &str = "export_modules";
/// The file of what the person allowed, in [OWN].
const LIST: &str = "allowed.txt";
/// What a list that other users may have written is renamed to.
const ASIDE: &str = "allowed.txt.broken";
/// The file of the signed modules the person turned off, in [OWN].
const SWITCHED: &str = "signed.txt";
/// What one that other users may have written is renamed to.
const SWITCHED_ASIDE: &str = "signed.txt.broken";
/// The file of the last good list of withdrawn programs, in [OWN].
const WITHDRAWN: &str = "withdrawn.txt";
/// The file of what the person knows of the withdrawn programs, in [OWN].
const KNOWN: &str = "withdrawn-known.txt";
/// What one that other users may have written is renamed to.
const KNOWN_ASIDE: &str = "withdrawn-known.txt.broken";
/// The file that is locked while the list or [SWITCHED] changes, in [OWN].
const LOCK: &str = "allowed.lock";
/// The folder the started programs work in, in [OWN].
const WORK: &str = "running";
/// The most bytes of a file in [OWN] that are read.
const LIST_BYTES_MAX: u64 = 4 << 20;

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

    pub(crate) fn switched(&self) -> PathBuf {
        self.own.join(SWITCHED)
    }

    pub(crate) fn withdrawn(&self) -> PathBuf {
        self.own.join(WITHDRAWN)
    }

    pub(crate) fn known(&self) -> PathBuf {
        self.own.join(KNOWN)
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

/// Whether `path` lies in a folder of module programs or of what the person allowed them or agents.
///
/// No agent, tool or script reads or writes there over the API, whatever its reach. A path that does not resolve counts as inside.
pub fn closed(folders: &Folders, path: &Path) -> bool {
    let places = Places::of(folders);
    let agents = folders.allowed_agents();
    let mut all = places.app.iter().chain([&places.person, &places.own, &agents]);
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

/// The text of `file` in the app's own folder; `None` where there is none.
fn read_own(file: &Path) -> io::Result<Option<String>> {
    let Some(open) = sw_paths::open_own(file)? else {
        return Ok(None);
    };
    let mut text = String::new();
    open.take(LIST_BYTES_MAX + 1).read_to_string(&mut text)?;
    if u64::try_from(text.len()).is_ok_and(|len| len > LIST_BYTES_MAX) {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "it is too long"));
    }
    Ok(Some(text))
}

/// The list of what the person allowed, from its file. None allows nothing.
pub(crate) fn read_list(places: &Places) -> Result<KeptList, String> {
    let file = places.list();
    let shown = path_text(&file);
    let not_read = |why: String| format!("What you allowed is not read, so no program of a module is used: {why}. The file is {shown}.");
    let text = read_own(&file).map_err(|e| not_read(e.to_string()))?;
    text.map_or_else(|| Ok(KeptList::default()), |text| AllowList::parse(&text).map_err(|e| not_read(e.to_string())))
}

/// Which signed modules the person turned off, from its file. Without one, none is.
pub(crate) fn read_switched(places: &Places) -> Result<Switched, String> {
    let file = places.switched();
    let not_read = |why: String| {
        let shown = path_text(&file);
        format!("Which signed programs you turned off is not read, so no signature allows one: {why}. The file is {shown}.")
    };
    let text = read_own(&file).map_err(|e| not_read(e.to_string()))?;
    text.map_or_else(|| Ok(Switched::default()), |text| Switched::parse(&text).map_err(not_read))
}

/// The text of the last good list of withdrawn programs, from its file.
pub(crate) fn read_withdrawn(places: &Places) -> io::Result<Option<String>> {
    read_own(&places.withdrawn())
}

/// Writes the last good list of withdrawn programs, as [write_switched].
pub(crate) fn write_withdrawn(places: &Places, text: &str) -> io::Result<()> {
    sw_paths::write_private(&places.withdrawn(), text)
}

/// What the person knows of the withdrawn programs, from its file; nothing where it does not read: then they are asked again.
pub(crate) fn read_known(places: &Places) -> Known {
    let text = read_own(&places.known()).ok().flatten();
    text.map_or_else(Known::default, |text| Known::parse(&text))
}

/// Writes what the person knows of the withdrawn programs, as [write_switched].
pub(crate) fn write_known(places: &Places, known: &Known) -> io::Result<()> {
    sw_paths::write_private(&places.known(), &known.to_text())
}

/// Waits up to `wait_max` for the turn to change the list, which ends when the answer is dropped. An error where the turn
/// does not come, or the disk gives none.
pub(crate) fn lock_list(places: &Places, wait_max: Duration) -> io::Result<File> {
    sw_paths::take_turn(&places.own.join(LOCK), wait_max).map_err(|error| match error.kind() {
        io::ErrorKind::TimedOut => io::Error::new(error.kind(), "another Scopewright holds the list of allowed programs, close it"),
        _ => error,
    })
}

/// Renames a list that other users may have written, so it never counts once its folder is private, and so what the person
/// turned off and what they know of the withdrawn programs. Whether there was one: every signed module is off then, as nobody
/// knows which were. The list of withdrawn programs stays: its signature says whether it counts. Whoever calls holds the turn.
pub(crate) fn put_aside(places: &Places) -> io::Result<bool> {
    // both are judged before one is written, which makes the folder private
    let mut of_others = Vec::new();
    for (file, aside) in [
        (places.list(), ASIDE),
        (places.known(), KNOWN_ASIDE),
        (places.switched(), SWITCHED_ASIDE),
    ] {
        if is_of_others(&file)? {
            of_others.push((file, aside));
        }
    }
    if of_others.is_empty() {
        return Ok(false);
    }
    for (file, aside) in of_others.into_iter().rev() {
        std::fs::rename(file, places.own.join(aside))?;
    }
    write_switched(places, &Switched::every_off())?;
    Ok(true)
}

/// Whether other users may have written `file`, which is there.
fn is_of_others(file: &Path) -> io::Result<bool> {
    match sw_paths::open_own(file) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(true),
        judged => judged.map(|_own| false),
    }
}

/// Makes the app's own folders private, after a list that other users may have written is put aside. Whether there was one.
pub(crate) fn close(places: &Places, wait_max: Duration) -> io::Result<bool> {
    let _turn = lock_list(places, wait_max)?;
    let is_aside = put_aside(places)?;
    sw_paths::make_private(&places.own)?;
    sw_paths::make_private(&places.work())?;
    Ok(is_aside)
}

/// Writes `list` whole or not at all, in a file only this person opens.
pub(crate) fn write_list(places: &Places, list: &AllowList) -> io::Result<()> {
    sw_paths::write_private(&places.list(), &list.to_text())
}

/// Writes which signed modules the person turned off, as [write_list]. Whoever calls holds the turn and had [put_aside] judge
/// the folder.
pub(crate) fn write_switched(places: &Places, switched: &Switched) -> io::Result<()> {
    sw_paths::write_private(&places.switched(), &switched.to_text())
}

#[cfg(test)]
mod tests {
    use super::{Places, close, closed, read_list, read_switched, write_list, write_switched};
    use crate::switched::{Switched, Turn};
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

    #[cfg(unix)]
    #[test]
    fn a_list_from_a_folder_open_to_others_never_counts() {
        use crate::tests::made;
        use core::time::Duration;
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("a scratch folder");
        let places = Places::of(&Folders::under(root.path().to_owned()));
        let mut list = AllowList::default();
        made::allowed(
            &mut list,
            &made::file(root.path(), "program", &made::shape("org.example.made", &[crate::Work::Export])),
        );
        write_list(&places, &list).expect("written");
        assert!(!close(&places, Duration::ZERO).expect("free"), "this person's own stays");
        assert_eq!(read_list(&places).expect("it reads").list.to_text(), list.to_text());

        std::fs::set_permissions(&places.own, std::fs::Permissions::from_mode(0o777)).expect("set");
        assert!(read_list(&places).is_err_and(|why| why.contains("other users")));
        assert!(close(&places, Duration::ZERO).expect("free"), "it is put aside");
        assert_eq!(read_list(&places).expect("none").list.to_text(), AllowList::default().to_text());
        assert!(places.own.join("allowed.txt.broken").is_file());
        let switched = read_switched(&places).expect("it reads");
        assert!(switched.is_off("org.example.made"), "nobody knows what was turned off, so no signature counts");
        let mode = std::fs::metadata(&places.own).expect("there").permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn what_was_turned_off_is_read_back_and_a_text_that_is_not_known_says_so() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let places = Places::of(&Folders::under(root.path().to_owned()));
        assert_eq!(read_switched(&places), Ok(Switched::default()), "none yet");
        let mut switched = Switched::default();
        switched.turn("org.example.made", Turn::Off);
        write_switched(&places, &switched).expect("written");
        assert_eq!(read_switched(&places), Ok(switched));
        std::fs::write(places.switched(), "off\n").expect("written over");
        assert!(read_switched(&places).is_err_and(|why| why.contains("line 1") && why.contains("signed.txt")));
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
            "allowed_agents/grants.json",
            "Allowed_Agents/grants.json",
        ] {
            assert!(closed(&folders, &root.path().join(inside)), "{inside}");
        }
        for outside in ["projects/modules/a.csv", "modules.csv", "out.csv"] {
            assert!(!closed(&folders, &root.path().join(outside)), "{outside}");
        }
    }
}
