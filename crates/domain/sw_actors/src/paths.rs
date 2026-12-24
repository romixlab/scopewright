//! Where an actor may read and write files: a person anywhere; an agent or a tool inside the app's folders, unless
//! its [Reach] lets it read or write anywhere the user can.

use std::path::{Path, PathBuf};
use sw_api_types::ActorKind;

/// What a file command does at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Reads the file: open a project or a sound file, import a layout.
    Read,
    /// Writes the file: save a project as, export a layout.
    Write,
}

/// How far an agent's or a tool's paths reach, as the app's settings `agents.*` say. No command changes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// An agent or a tool reads any file the user can read; else only inside the app's folders.
    pub read_anywhere: bool,
    /// An agent or a tool writes any file the user can write; else only inside the app's folders.
    pub write_anywhere: bool,
}

impl Default for Reach {
    /// Reads anywhere, writes inside the app's folders.
    fn default() -> Self {
        Self { read_anywhere: true, write_anywhere: false }
    }
}

impl Reach {
    /// Only inside the app's folders.
    pub const NONE: Self = Self { read_anywhere: false, write_anywhere: false };

    /// Whether `access` reaches past the app's folders.
    #[must_use]
    pub const fn anywhere(self, access: Access) -> bool {
        match access {
            Access::Read => self.read_anywhere,
            Access::Write => self.write_anywhere,
        }
    }
}

/// Why a path was refused to an actor.
#[derive(Debug)]
pub enum PathRefused {
    /// An agent or a tool named an absolute path.
    Absolute,
    /// An agent or a tool named a path with `..` in it.
    ParentDir,
    /// The path leads out of the folder, through a link.
    Escapes,
    /// The folder itself could not be resolved.
    Folder(std::io::Error),
    /// A part of the path that exists could not be resolved.
    Resolve(std::io::Error),
    /// In the browser an agent or a tool reaches no files.
    NoFiles,
    /// A project opened refers to a project outside the folder.
    Reference,
}

impl core::fmt::Display for PathRefused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Absolute => f.write_str("an agent's path is relative to its folder"),
            Self::ParentDir => f.write_str("an agent's path may not contain `..`"),
            Self::Escapes => f.write_str("the path leads out of the folder"),
            Self::Folder(e) => write!(f, "the folder cannot be resolved: {e}"),
            Self::Resolve(e) => write!(f, "the path cannot be resolved: {e}"),
            Self::NoFiles => f.write_str("in the browser an agent reaches no files"),
            Self::Reference => f.write_str("the project refers to a project outside the folder"),
        }
    }
}

impl core::error::Error for PathRefused {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(e) | Self::Resolve(e) => Some(e),
            _ => None,
        }
    }
}

/// The path a file command of `kind` may use to `access` `path`: a person's as given. An agent's or a tool's is
/// relative to `folder`; one that `reach` lets reach anywhere for `access` may also be absolute, and is used as given.
/// Any other is joined to `folder` and proved to stay inside it.
///
/// The longest part of the path that exists is resolved, links included, and must lie inside the resolved folder.
/// The rest does not exist yet, holds no `..` and so cannot leave it. A link created between this check and the
/// open is not seen. In the browser an agent or a tool reaches no files, however far its reach.
pub fn confine(kind: ActorKind, (reach, access): (Reach, Access), folder: &Path, path: &str) -> Result<PathBuf, PathRefused> {
    if kind == ActorKind::Person {
        return Ok(PathBuf::from(path));
    }
    if reach.anywhere(access) {
        return anywhere(folder, Path::new(path));
    }
    confine_agent(folder, Path::new(path))
}

#[cfg(target_arch = "wasm32")]
fn anywhere(_folder: &Path, _path: &Path) -> Result<PathBuf, PathRefused> {
    Err(PathRefused::NoFiles)
}

/// `path` relative to `folder`, or as given when absolute; a `..` takes a step back along the path as written, so a
/// path through a folder not made yet still names a file.
#[cfg(not(target_arch = "wasm32"))]
fn anywhere(folder: &Path, path: &Path) -> Result<PathBuf, PathRefused> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in folder.join(path).components() {
        match component {
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component);
                }
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
fn confine_agent(_folder: &Path, _path: &Path) -> Result<PathBuf, PathRefused> {
    Err(PathRefused::NoFiles)
}

#[cfg(not(target_arch = "wasm32"))]
fn confine_agent(folder: &Path, path: &Path) -> Result<PathBuf, PathRefused> {
    use std::path::Component;
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => return Err(PathRefused::Absolute),
            Component::ParentDir => return Err(PathRefused::ParentDir),
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    let root = folder.canonicalize().map_err(PathRefused::Folder)?;
    let resolved = resolved(&root.join(path))?;
    if !resolved.starts_with(&root) {
        return Err(PathRefused::Escapes);
    }
    Ok(resolved)
}

/// Whether `path` lies inside `folder`, both resolved as far as they exist, the rest as named. Where an agent's reach takes its path as given, this keeps it out of a folder no agent may use.
///
/// # Errors
///
/// [PathRefused] when either cannot be resolved.
#[cfg(not(target_arch = "wasm32"))]
pub fn lies_in(folder: &Path, path: &Path) -> Result<bool, PathRefused> {
    Ok(resolved(path)?.starts_with(resolved(folder)?))
}

/// `path` with the longest part of it that exists resolved, links included, and the rest joined to it as named. A
/// rest that holds `..` cannot be resolved, and leads out of any folder.
#[cfg(not(target_arch = "wasm32"))]
fn resolved(path: &Path) -> Result<PathBuf, PathRefused> {
    let mut existing = path;
    let mut rest = Vec::new();
    while !present(existing)? {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            return Err(PathRefused::Escapes);
        };
        rest.push(name.to_owned());
        existing = parent;
    }
    let resolved = existing.canonicalize().map_err(PathRefused::Resolve)?;
    Ok(rest.into_iter().rev().fold(resolved, |acc, name| acc.join(name)))
}

/// Whether `path` names an entry, a link counted as one even when it leads nowhere: a write through a link that
/// leads nowhere would create its target, wherever that lies.
#[cfg(not(target_arch = "wasm32"))]
fn present(path: &Path) -> Result<bool, PathRefused> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(PathRefused::Resolve(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::{Access, PathRefused, Reach, confine, lies_in};
    use std::path::{Path, PathBuf};
    use sw_api_types::ActorKind;

    /// A write under the default reach: inside the folder.
    const WRITE: (Reach, Access) = (Reach { read_anywhere: true, write_anywhere: false }, Access::Write);
    /// A read with every reach off: inside the folder.
    const READ_CONFINED: (Reach, Access) = (Reach { read_anywhere: false, write_anywhere: false }, Access::Read);

    #[test]
    fn a_person_names_any_path() {
        let none = Reach { read_anywhere: false, write_anywhere: false };
        let path = confine(ActorKind::Person, (none, Access::Write), Path::new("/nowhere"), "/etc/hosts").expect("a person's path");
        assert_eq!(path, PathBuf::from("/etc/hosts"));
    }

    #[test]
    fn an_agents_path_stays_in_its_folder() {
        let dir = tempfile::tempdir().expect("scratch");
        let projects = dir.path().join("projects");
        std::fs::create_dir_all(projects.join("bench")).expect("folder");
        let root = projects.canonicalize().expect("exists");
        for confined in [WRITE, READ_CONFINED] {
            let inside = confine(ActorKind::Agent, confined, &projects, "bench/new/run.swp").expect("inside");
            assert_eq!(inside, root.join("bench").join("new").join("run.swp"));
            assert!(matches!(confine(ActorKind::Agent, confined, &projects, "../x"), Err(PathRefused::ParentDir)));
            assert!(matches!(
                confine(ActorKind::Agent, confined, &projects, "bench/../../x"),
                Err(PathRefused::ParentDir)
            ));
            assert!(matches!(confine(ActorKind::Tool, confined, &projects, "/etc/hosts"), Err(PathRefused::Absolute)));
            let none = dir.path().join("none");
            assert!(matches!(confine(ActorKind::Agent, confined, &none, "a"), Err(PathRefused::Folder(_))));
        }
    }

    #[test]
    fn a_reach_anywhere_takes_an_agents_path_as_given() {
        let folder = Path::new("/nowhere");
        let read = (Reach::default(), Access::Read);
        assert_eq!(
            confine(ActorKind::Agent, read, folder, "/etc/hosts").expect("reads anywhere"),
            PathBuf::from("/etc/hosts")
        );
        assert_eq!(
            confine(ActorKind::Tool, read, folder, "a/../../x").expect("reads anywhere"),
            PathBuf::from("/x"),
            "`..` as written"
        );
        let write = (Reach { read_anywhere: false, write_anywhere: true }, Access::Write);
        assert_eq!(
            confine(ActorKind::Agent, write, folder, "/tmp/out").expect("writes anywhere"),
            PathBuf::from("/tmp/out")
        );
        let read = (write.0, Access::Read);
        assert!(
            matches!(confine(ActorKind::Agent, read, folder, "/etc/hosts"), Err(PathRefused::Absolute)),
            "reads stay in"
        );
    }

    #[test]
    fn a_path_lies_in_a_folder_through_links_and_dots() {
        let dir = tempfile::tempdir().expect("scratch");
        let untitled = dir.path().join("untitled");
        std::fs::create_dir_all(untitled.join("a")).expect("folder");
        assert!(lies_in(&untitled, &untitled.join("a/new")).expect("resolves"));
        assert!(lies_in(&untitled, &dir.path().join("projects/../untitled/a")).is_err(), "`..` past what exists");
        assert!(lies_in(&untitled, &untitled.join("a/../a")).expect("resolves"), "`..` in what exists");
        assert!(!lies_in(&untitled, &dir.path().join("projects/a")).expect("resolves"));
        assert!(!lies_in(&dir.path().join("none"), &untitled).expect("resolves"), "beside a folder not made yet");
        assert!(lies_in(&dir.path().join("none"), &dir.path().join("none/a")).expect("resolves"), "in it");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&untitled, dir.path().join("link")).expect("link");
            assert!(lies_in(&untitled, &dir.path().join("link/a")).expect("resolves"), "through a link");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_refused() {
        let dir = tempfile::tempdir().expect("scratch");
        let projects = dir.path().join("projects");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&projects).expect("folder");
        std::fs::create_dir_all(&outside).expect("folder");
        std::os::unix::fs::symlink(&outside, projects.join("link")).expect("link");
        std::os::unix::fs::symlink(outside.join("file"), projects.join("file")).expect("link");
        for confined in [WRITE, READ_CONFINED] {
            assert!(matches!(confine(ActorKind::Agent, confined, &projects, "link/file"), Err(PathRefused::Escapes)));
            assert!(matches!(confine(ActorKind::Agent, confined, &projects, "link"), Err(PathRefused::Escapes)));
            let dangling = confine(ActorKind::Agent, confined, &projects, "file");
            assert!(matches!(dangling, Err(PathRefused::Resolve(_))), "a link to nothing outside: {dangling:?}");
        }
    }
}
