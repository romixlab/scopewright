//! Where an actor may read and write files: a person anywhere, an agent or a tool inside the app's folders.

use std::path::{Path, PathBuf};
use sw_api_types::ActorKind;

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

/// The path a file command of `kind` may use for `path`: a person's as given; an agent's or a tool's joined to
/// `folder` and proved to stay inside it.
///
/// The longest part of the path that exists is resolved, links included, and must lie inside the resolved folder.
/// The rest does not exist yet, holds no `..` and so cannot leave it. A link created between this check and the
/// open is not seen.
pub fn confine(kind: ActorKind, folder: &Path, path: &str) -> Result<PathBuf, PathRefused> {
    if kind == ActorKind::Person {
        return Ok(PathBuf::from(path));
    }
    confine_agent(folder, Path::new(path))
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
    let joined = root.join(path);
    let mut existing = joined.as_path();
    let mut rest = Vec::new();
    while !present(existing)? {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            return Err(PathRefused::Escapes);
        };
        rest.push(name.to_owned());
        existing = parent;
    }
    let resolved = existing.canonicalize().map_err(PathRefused::Resolve)?;
    if !resolved.starts_with(&root) {
        return Err(PathRefused::Escapes);
    }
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
    use super::{PathRefused, confine};
    use sw_api_types::ActorKind;

    #[test]
    fn a_person_names_any_path() {
        let path = confine(ActorKind::Person, std::path::Path::new("/nowhere"), "/etc/hosts").expect("a person's path");
        assert_eq!(path, std::path::PathBuf::from("/etc/hosts"));
    }

    #[test]
    fn an_agents_path_stays_in_its_folder() {
        let dir = tempfile::tempdir().expect("scratch");
        let projects = dir.path().join("projects");
        std::fs::create_dir_all(projects.join("bench")).expect("folder");
        let inside = confine(ActorKind::Agent, &projects, "bench/new/run.swp").expect("inside");
        let root = projects.canonicalize().expect("exists");
        assert_eq!(inside, root.join("bench").join("new").join("run.swp"));
        assert!(matches!(confine(ActorKind::Agent, &projects, "../x"), Err(PathRefused::ParentDir)));
        assert!(matches!(confine(ActorKind::Tool, &projects, "/etc/hosts"), Err(PathRefused::Absolute)));
        assert!(matches!(confine(ActorKind::Agent, &dir.path().join("none"), "a"), Err(PathRefused::Folder(_))));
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
        assert!(matches!(confine(ActorKind::Agent, &projects, "link/file"), Err(PathRefused::Escapes)));
        std::os::unix::fs::symlink(outside.join("file"), projects.join("file")).expect("link");
        let dangling = confine(ActorKind::Agent, &projects, "file");
        assert!(matches!(dangling, Err(PathRefused::Resolve(_))), "a link to nothing outside: {dangling:?}");
    }
}
