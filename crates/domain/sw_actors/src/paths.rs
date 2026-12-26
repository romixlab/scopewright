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
    /// An agent, a tool or a script named a file to write with a part that begins with a dot.
    Hidden,
    /// An agent, a tool or a script named a file to write whose extension is not the one of what it writes, this one.
    Extension(String),
}

impl PathRefused {
    /// Whether the name of the file is at fault, not the place it is in.
    #[must_use]
    pub const fn is_name(&self) -> bool {
        matches!(self, Self::Hidden | Self::Extension(_))
    }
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
            Self::Hidden => f.write_str("no part of an agent's or a script's path begins with a dot"),
            Self::Extension(extension) => write!(f, "an agent's or a script's file ends in `.{extension}` here"),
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

/// The path a command of `kind` may use to `access` a file of the format `extension` names: what [confine] gives. A
/// file written by any but a person has that extension, put on a name without one, and no part of its path begins with
/// a dot. So it is only ever a file of its format, however far `reach` goes.
///
/// # Errors
///
/// [PathRefused], [PathRefused::is_name] when the name is at fault.
pub fn confine_file(
    kind: ActorKind,
    (reach, access): (Reach, Access),
    folder: &Path,
    (path, extension): (&str, &str),
) -> Result<PathBuf, PathRefused> {
    let access = (reach, access);
    if kind == ActorKind::Person || matches!(access.1, Access::Read) {
        return confine(kind, access, folder, path);
    }
    let named = Path::new(path);
    let named = if named.extension().is_none() {
        named.with_extension(extension)
    } else {
        named.to_owned()
    };
    let file = confine(kind, access, folder, named.to_str().expect("a path made of text and the extension is text"))?;
    check_written(&named, &file, folder, extension)?;
    Ok(file)
}

/// The path a command of `kind` may use to `access` a file of any format: what [confine] gives. Of one written by any but a
/// person no part begins with a dot, nor of what its links lead to: programs run such files unasked, however far `reach`
/// goes.
///
/// # Errors
///
/// [PathRefused], [PathRefused::is_name] when the name is at fault.
pub fn confine_unhidden(kind: ActorKind, (reach, access): (Reach, Access), folder: &Path, path: &str) -> Result<PathBuf, PathRefused> {
    let file = confine(kind, (reach, access), folder, path)?;
    if kind != ActorKind::Person && matches!(access, Access::Write) {
        unhidden(Path::new(path), &file, folder)?;
    }
    Ok(file)
}

#[cfg(target_arch = "wasm32")]
fn unhidden(_named: &Path, _file: &Path, _folder: &Path) -> Result<PathBuf, PathRefused> {
    Err(PathRefused::NoFiles)
}

/// What the links of `file` lead to; refused where a part of that or of `named`, as an agent or a script gave it, is
/// hidden. The folders `folder` itself lies in may be.
#[cfg(not(target_arch = "wasm32"))]
fn unhidden(named: &Path, file: &Path, folder: &Path) -> Result<PathBuf, PathRefused> {
    let (real, real_folder) = (resolved(file)?, resolved(folder)?);
    let inside = [(named, folder), (&real, &real_folder)].map(|(path, folder)| path.strip_prefix(folder).unwrap_or(path));
    if inside.into_iter().any(is_hidden) {
        return Err(PathRefused::Hidden);
    }
    Ok(real)
}

#[cfg(target_arch = "wasm32")]
fn check_written(_named: &Path, _file: &Path, _folder: &Path, _extension: &str) -> Result<(), PathRefused> {
    Err(PathRefused::NoFiles)
}

/// Refuses `file`, which a path of an agent or a script `named`, unless both it and what its links lead to end in
/// `extension` and are hidden nowhere. The folders `folder` itself lies in may be hidden.
#[cfg(not(target_arch = "wasm32"))]
fn check_written(named: &Path, file: &Path, folder: &Path, extension: &str) -> Result<(), PathRefused> {
    let real = unhidden(named, file, folder)?;
    let is_of_format = |file: &Path| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(extension));
    if is_of_format(named) && is_of_format(&real) {
        Ok(())
    } else {
        Err(PathRefused::Extension(extension.to_owned()))
    }
}

/// Whether a part of `path` begins with a dot; `.` and `..` are no names.
#[cfg(not(target_arch = "wasm32"))]
fn is_hidden(path: &Path) -> bool {
    use std::path::Component;
    path.components()
        .any(|part| matches!(part, Component::Normal(name) if name.as_encoded_bytes().starts_with(b".")))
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

/// Where a path leads, its links resolved.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// To this file in one of the folders.
    Inside(PathBuf),
    /// Out of them, to this file; to the path as named where it cannot be resolved.
    Outside(PathBuf),
}

/// Where `path`, whole and without `..`, leads: inside one of `folders` only where both the path as named and what its links
/// lead to are.
#[cfg(not(target_arch = "wasm32"))]
pub fn leads_to(folders: &[PathBuf], path: &Path) -> Place {
    let Ok(file) = resolved(path) else {
        return Place::Outside(path.to_owned());
    };
    let real: Vec<PathBuf> = folders.iter().filter_map(|folder| resolved(folder).ok()).collect();
    let is_named_inside = folders.iter().chain(&real).any(|folder| path.starts_with(folder));
    if is_named_inside && real.iter().any(|folder| file.starts_with(folder)) {
        Place::Inside(file)
    } else {
        Place::Outside(file)
    }
}

/// `path` with the longest part of it that exists resolved, links included, and the rest joined to it as named. A
/// rest that holds `..` cannot be resolved, and leads out of any folder.
///
/// # Errors
///
/// [PathRefused] when a part of it cannot be resolved.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolved(path: &Path) -> Result<PathBuf, PathRefused> {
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
    use super::{Access, PathRefused, Reach, confine, confine_file, confine_unhidden, lies_in};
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
    fn only_a_person_names_a_file_of_another_kind_than_its_format() {
        let dir = tempfile::tempdir().expect("scratch");
        let folder = dir.path().canonicalize().expect("exists");
        let anywhere = Reach { read_anywhere: true, write_anywhere: true };
        for (kind, reach) in [
            (ActorKind::Agent, Reach::NONE),
            (ActorKind::Tool, Reach::NONE),
            (ActorKind::Tool, anywhere),
        ] {
            let written = |path| confine_file(kind, (reach, Access::Write), &folder, (path, "csv"));
            for (path, file) in [("run", "run.csv"), ("run.csv", "run.csv"), ("./a/run.CSV", "a/run.CSV")] {
                assert_eq!(written(path).expect("a file of its format"), folder.join(file), "{path}");
            }
            for path in ["notes.md", "run.v2", "run.csv.txt"] {
                assert!(matches!(written(path), Err(PathRefused::Extension(_))), "{path}");
            }
            for path in [".run.csv", ".a/run.csv", "a/.b/run", ".csv"] {
                assert!(matches!(written(path), Err(PathRefused::Hidden)), "{path}");
            }
        }
        for path in ["notes.md", ".a/run.csv", "run"] {
            let given = confine_file(ActorKind::Person, (Reach::NONE, Access::Write), &folder, (path, "csv")).expect("a person's path");
            assert_eq!(given, PathBuf::from(path));
        }
    }

    #[test]
    fn only_a_person_writes_a_hidden_file() {
        let dir = tempfile::tempdir().expect("scratch");
        let folder = dir.path().canonicalize().expect("exists");
        for reach in [Reach::NONE, Reach { read_anywhere: true, write_anywhere: true }] {
            let written = |path| confine_unhidden(ActorKind::Agent, (reach, Access::Write), &folder, path);
            assert_eq!(written("notes/run.py").expect("a file of any kind"), folder.join("notes").join("run.py"));
            for path in [".mcp.json", ".git/hooks/pre-commit", "a/.b/run.csv"] {
                assert!(matches!(written(path), Err(PathRefused::Hidden)), "{path}");
            }
        }
        let persons = confine_unhidden(ActorKind::Person, (Reach::NONE, Access::Write), &folder, ".mcp.json");
        assert_eq!(persons.expect("a person's path"), PathBuf::from(".mcp.json"));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_hidden_folder_is_not_written_through() {
        let dir = tempfile::tempdir().expect("scratch");
        std::fs::create_dir(dir.path().join(".git")).expect("a folder");
        std::os::unix::fs::symlink(".git", dir.path().join("out")).expect("a link");
        let written = confine_unhidden(ActorKind::Agent, (Reach::NONE, Access::Write), dir.path(), "out/config");
        assert!(matches!(written, Err(PathRefused::Hidden)), "{written:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_file_of_another_kind_is_not_written_through() {
        let dir = tempfile::tempdir().expect("scratch");
        std::fs::write(dir.path().join("notes.md"), "mine").expect("a file");
        std::os::unix::fs::symlink("notes.md", dir.path().join("run.csv")).expect("a link");
        for reach in [Reach::NONE, Reach { read_anywhere: true, write_anywhere: true }] {
            let written = confine_file(ActorKind::Tool, (reach, Access::Write), dir.path(), ("run.csv", "csv"));
            assert!(matches!(written, Err(PathRefused::Extension(_))), "{written:?}");
        }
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
    fn a_path_leads_inside_only_by_its_name_and_its_links() {
        use super::{Place, leads_to};
        let dir = tempfile::tempdir().expect("scratch");
        let root = dir.path().canonicalize().expect("exists");
        let (projects, other) = (root.join("projects"), root.join("other"));
        std::fs::create_dir_all(&projects).expect("folder");
        std::fs::create_dir_all(&other).expect("folder");
        std::os::unix::fs::symlink(&other, projects.join("out")).expect("link");
        std::os::unix::fs::symlink(&projects, root.join("in")).expect("link");
        std::os::unix::fs::symlink(other.join("none"), projects.join("nowhere")).expect("link");
        let folders = [projects.clone()];
        let leads = |path: PathBuf| leads_to(&folders, &path);
        assert_eq!(leads(projects.join("a.wwt")), Place::Inside(projects.join("a.wwt")));
        assert_eq!(leads(projects.join("out/key")), Place::Outside(other.join("key")), "through a link");
        assert_eq!(leads(root.join("in/a.wwt")), Place::Outside(projects.join("a.wwt")), "named from outside");
        assert_eq!(leads(projects.join("nowhere")), Place::Outside(projects.join("nowhere")), "a link to nothing");
        assert_eq!(leads(root.join("projects2/a")), Place::Outside(root.join("projects2/a")));
        assert_eq!(
            leads_to(&[root.join("in")], &root.join("in/a")),
            Place::Inside(projects.join("a")),
            "a folder by its link"
        );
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
