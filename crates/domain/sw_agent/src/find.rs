//! Where a program lies on this PC.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// A program that is in none of the folders searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    /// Its name: "claude".
    pub program: String,
    /// The folders searched, in order.
    pub searched: Vec<PathBuf>,
}

impl core::fmt::Display for NotFound {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let folders: Vec<String> = self.searched.iter().map(|folder| folder.display().to_string()).collect();
        write!(f, "{} is in none of the folders searched: {}", self.program, folders.join(", "))
    }
}

impl core::error::Error for NotFound {}

/// The file that runs `program`: `given` when the person named one that may be run, by its whole path or from `~`, else
/// the first in the folders of `path`, the value of `PATH` in the environment the program will get, then in the folders
/// the installers use.
///
/// # Errors
///
/// [NotFound] with the folders searched.
pub fn find(program: &str, path: Option<&OsStr>, given: Option<&Path>) -> Result<PathBuf, NotFound> {
    let home = std::env::home_dir();
    if let Some(given) = given.and_then(|given| named(given, home.as_deref())) {
        return Ok(given);
    }
    let on_path = path.map(|path| std::env::split_paths(path).collect()).unwrap_or_default();
    let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
    find_in(program, in_order(on_path, installers(home.as_deref(), app_data.as_deref())))
}

/// The file the person named as `given`, when it may be run. A relative path is none: it would mean another file in each
/// folder the app is started in.
fn named(given: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let file = given.to_str().map_or_else(|| given.to_owned(), |text| expanded(text, home));
    (file.is_absolute() && may_run(&file)).then_some(file)
}

/// `path` as the person typed it, with a leading `~` as the folder `home`.
pub fn expanded(path: &str, home: Option<&Path>) -> PathBuf {
    let path = path.trim();
    let below = path.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\']));
    match below.zip(home) {
        Some((rest, home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        None => path.into(),
    }
}

/// The first file of `folders` that runs `program`.
///
/// # Errors
///
/// [NotFound] with `folders`.
pub fn find_in(program: &str, folders: Vec<PathBuf>) -> Result<PathBuf, NotFound> {
    let names = names(program, &endings());
    let mut files = folders.iter().flat_map(|folder| names.iter().map(move |name| folder.join(name)));
    let found = files.find(|file| may_run(file));
    found.ok_or_else(|| NotFound { program: program.to_owned(), searched: folders })
}

/// The folders to search: those of `PATH`, then `installers`, each once. A relative one stays out: it would run a file
/// that came with somebody's project.
fn in_order(on_path: Vec<PathBuf>, installers: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    for folder in on_path.into_iter().chain(installers) {
        if folder.is_absolute() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// Where the agents' installers, Homebrew and npm put programs, for the person whose home folder is `home`; `app_data` is
/// the folder of the same name on Windows.
fn installers(home: Option<&Path>, app_data: Option<&Path>) -> Vec<PathBuf> {
    let own = home
        .into_iter()
        .flat_map(|home| [".local/bin", ".claude/local", ".npm-global/bin"].map(|at| home.join(at)));
    let shared: &[&str] = if cfg!(windows) {
        &[]
    } else {
        &["/opt/homebrew/bin", "/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin"]
    };
    let npm = app_data.map(|folder| folder.join("npm"));
    own.chain(shared.iter().map(PathBuf::from)).chain(npm).collect()
}

/// The endings of a program's file on Windows, `PATHEXT`; none elsewhere.
fn endings() -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let endings = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
    endings.split(';').filter(|ending| !ending.is_empty()).map(str::to_owned).collect()
}

/// The names a file of `program` may have. With `endings` one of them is needed: npm puts a script for other systems
/// beside `codex.cmd`, under the name `codex`.
fn names(program: &str, endings: &[String]) -> Vec<String> {
    let lower = program.to_ascii_lowercase();
    if endings.is_empty() || endings.iter().any(|ending| lower.ends_with(&ending.to_ascii_lowercase())) {
        return vec![program.to_owned()];
    }
    endings.iter().map(|ending| format!("{program}{ending}")).collect()
}

/// Whether `file` is a file somebody may run.
#[cfg(unix)]
fn may_run(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    file.metadata().is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

/// Whether `file` is a file; its ending says that it runs.
#[cfg(not(unix))]
fn may_run(file: &Path) -> bool {
    file.is_file()
}

#[cfg(test)]
mod tests {
    use super::{NotFound, expanded, in_order, installers, names};
    use std::path::{Path, PathBuf};

    #[cfg(unix)]
    #[test]
    fn the_first_file_that_may_be_run_is_found() {
        use super::{find, find_in};
        use std::os::unix::fs::PermissionsExt as _;

        let scratch = tempfile::tempdir().expect("a scratch folder");
        let folders = ["folder", "text", "good", "later"].map(|name| scratch.path().join(name));
        let [folder, text, good, later] = &folders;
        std::fs::create_dir_all(folder.join("claude")).expect("a folder of the program's name");
        for (place, mode) in [(text, 0o644), (good, 0o755), (later, 0o755)] {
            std::fs::create_dir_all(place).expect("a folder");
            std::fs::write(place.join("claude"), "").expect("a file");
            std::fs::set_permissions(place.join("claude"), std::fs::Permissions::from_mode(mode)).expect("its mode");
        }
        assert_eq!(find_in("claude", folders.to_vec()), Ok(good.join("claude")));
        let searched = vec![folder.clone(), text.clone()];
        assert_eq!(find_in("claude", searched.clone()), Err(NotFound { program: "claude".to_owned(), searched }));

        let path = std::env::join_paths(&folders).expect("a PATH");
        assert_eq!(find("claude", Some(&path), None), Ok(good.join("claude")));
        assert_eq!(find("claude", Some(&path), Some(&later.join("claude"))), Ok(later.join("claude")), "the person's");
        assert_eq!(find("claude", Some(&path), Some(&text.join("claude"))), Ok(good.join("claude")), "it cannot be run");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_the_person_named_starts_at_the_root_or_at_home() {
        use super::named;
        use std::os::unix::fs::PermissionsExt as _;

        let home = tempfile::tempdir().expect("a scratch folder");
        let file = home.path().join("claude");
        std::fs::write(&file, "").expect("a file");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("it may be run");
        assert_eq!(named(Path::new("~/claude"), Some(home.path())), Some(file.clone()));
        assert_eq!(named(&file, None), Some(file));
        // Tests run in their crate's folder; the way up from there to the root leads to a file that may be run.
        let here = std::env::current_dir().expect("a folder");
        let up: PathBuf = here.components().skip(1).map(|_| "..").collect();
        let relative = up.join("bin/sh");
        assert!(super::may_run(&relative), "{} is there", relative.display());
        assert_eq!(named(&relative, Some(home.path())), None);
    }

    #[test]
    fn a_tilde_is_the_home_folder_and_only_at_the_start() {
        let home = Some(Path::new("/home/me"));
        assert_eq!(expanded(" ~/work ", home), PathBuf::from("/home/me/work"));
        assert_eq!(expanded("~", home), PathBuf::from("/home/me"));
        assert_eq!(expanded("~other/work", home), PathBuf::from("~other/work"));
        assert_eq!(expanded("/data/~x", home), PathBuf::from("/data/~x"));
    }

    #[test]
    fn path_comes_before_the_installers_and_the_current_folder_never() {
        let root = std::env::temp_dir();
        let [first, second] = ["first", "second"].map(|name| root.join(name));
        let on_path = vec![first.clone(), PathBuf::new(), PathBuf::from("node_modules/.bin")];
        assert_eq!(in_order(on_path, vec![second.clone(), first.clone()]), [first, second]);
    }

    #[test]
    fn the_installers_folders_are_the_persons() {
        let folders = installers(Some(Path::new("/home/ann")), Some(Path::new("/data")));
        for wanted in ["/home/ann/.local/bin", "/home/ann/.claude/local", "/data/npm"] {
            assert!(folders.contains(&PathBuf::from(wanted)), "{wanted} in {folders:?}");
        }
        assert!(!installers(None, None).iter().any(|folder| folder.starts_with("/home/ann")));
    }

    #[test]
    fn a_program_of_windows_needs_an_ending() {
        let endings = [".EXE", ".CMD"].map(str::to_owned);
        assert_eq!(names("codex", &endings), ["codex.EXE", "codex.CMD"]);
        assert_eq!(names("codex.cmd", &endings), ["codex.cmd"]);
        assert_eq!(names("codex", &[]), ["codex"]);
    }

    #[test]
    fn what_is_not_found_names_each_folder() {
        let searched = ["/a", "/b c"].map(PathBuf::from).to_vec();
        let error = NotFound { program: "claude".to_owned(), searched };
        assert_eq!(error.to_string(), "claude is in none of the folders searched: /a, /b c");
    }
}
