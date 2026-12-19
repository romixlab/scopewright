//! The one-time move of projects and untitled spills from the data folder to the user's folder (`~/Scopewright`).

use crate::Folders;
use std::path::{Path, PathBuf};

/// What [migrate_projects] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// The names of the projects and untitled spills that moved to the user's folder.
    pub moved: Vec<String>,
    /// Names left in the data folder because the same name lies in the user's folder, or the move failed.
    pub left: Vec<String>,
}

impl Moved {
    /// The notice to show the person, `None` when nothing was there to move.
    pub fn notice(&self, home: &Path) -> Option<String> {
        if self.moved.is_empty() && self.left.is_empty() {
            return None;
        }
        let mut text = format!("Projects now live in {}: {} moved there from the data folder.", home.display(), self.moved.len());
        if !self.left.is_empty() {
            text.push_str(&format!(
                " Left in the data folder, as the name is taken or the move failed: {}.",
                self.left.join(", ")
            ));
        }
        Some(text)
    }
}

/// Moves what lies in `old`'s projects and untitled folders into `folders`'. A name already there is never
/// overwritten: the old one stays where it is and is listed in [Moved::left]. Without a change of folders nothing
/// moves, and a second call finds nothing to move.
pub fn migrate_projects(old: &Folders, folders: &Folders) -> Moved {
    let mut moved = Moved::default();
    for (from, to) in [(old.projects(), folders.projects()), (old.untitled(), folders.untitled())] {
        if from == to {
            continue;
        }
        move_entries(&from, &to, &mut moved);
    }
    moved
}

/// The extension of a project file.
const PROJECT_EXTENSION: &str = "wwt";
/// The extension of the folder of files beside a project file `<name>.wwt`: `<name>.files`, as eventfull names it.
const FILES_EXTENSION: &str = "files";

fn move_entries(from: &Path, to: &Path, moved: &mut Moved) {
    let Ok(entries) = std::fs::read_dir(from) else {
        return;
    };
    let mut names: Vec<PathBuf> = entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect();
    names.sort();
    for source in &names {
        // a project's folder of files moves with its project file
        let files_of = source.with_extension(PROJECT_EXTENSION);
        if source.extension().is_some_and(|ext| ext == FILES_EXTENSION) && names.contains(&files_of) {
            continue;
        }
        let name = source.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let target = to.join(&name);
        if move_project(source, &target) {
            moved.moved.push(name);
        } else {
            moved.left.push(name);
        }
    }
}

/// Moves `source` to `target`, and a project file's folder of files with it, when neither name is taken there.
/// Whether it moved: a folder of files that does not move takes its project file back.
fn move_project(source: &Path, target: &Path) -> bool {
    let files = source.extension().is_some_and(|ext| ext == PROJECT_EXTENSION).then(|| {
        let with = |path: &Path| path.with_extension(FILES_EXTENSION);
        (with(source), with(target))
    });
    let files = files.filter(|(from, _)| from.exists());
    let free = |path: &Path| std::fs::symlink_metadata(path).is_err();
    let all_free = free(target) && files.as_ref().is_none_or(|(_, to)| free(to));
    let made = target.parent().is_some_and(|to| std::fs::create_dir_all(to).is_ok());
    if !(all_free && made && std::fs::rename(source, target).is_ok()) {
        return false;
    }
    let Some((from, to)) = files else { return true };
    if std::fs::rename(&from, &to).is_ok() {
        return true;
    }
    // the project goes back to its folder of files
    _ = std::fs::rename(target, source);
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench() -> (tempfile::TempDir, Folders, Folders) {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let data = dir.path().join("data");
        let home = dir.path().join("Scopewright");
        (dir, Folders::under(data.clone()), Folders::split(data, home))
    }

    fn put(path: &Path) {
        std::fs::create_dir_all(path).expect("a folder");
        std::fs::write(path.join("store"), b"x").expect("a file");
    }

    #[test]
    fn projects_and_spills_move_once() {
        let (_dir, old, new) = bench();
        put(&old.projects().join("a.wwt"));
        put(&old.untitled().join("r-1"));
        let first = migrate_projects(&old, &new);
        assert_eq!(first, Moved { moved: vec!["a.wwt".to_owned(), "r-1".to_owned()], left: vec![] });
        assert!(new.projects().join("a.wwt").join("store").is_file(), "the project moved with its content");
        assert!(new.untitled().join("r-1").is_dir(), "the spill moved");
        assert!(!old.projects().join("a.wwt").exists(), "gone from the data folder");
        assert!(first.notice(new.home()).is_some_and(|text| text.contains("2 moved")), "the person is told");
        let second = migrate_projects(&old, &new);
        assert_eq!(second, Moved::default(), "a second start moves nothing");
        assert_eq!(second.notice(new.home()), None, "and says nothing");
    }

    #[test]
    fn a_name_already_there_is_kept_apart() {
        let (_dir, old, new) = bench();
        put(&old.projects().join("a.wwt"));
        std::fs::create_dir_all(new.projects().join("a.wwt")).expect("a clash");
        std::fs::write(new.projects().join("a.wwt").join("mine"), b"y").expect("a file");
        let moved = migrate_projects(&old, &new);
        assert_eq!(moved, Moved { moved: vec![], left: vec!["a.wwt".to_owned()] });
        assert!(new.projects().join("a.wwt").join("mine").is_file(), "the one there is untouched");
        assert!(!new.projects().join("a.wwt").join("store").exists(), "nothing merged into it");
        assert!(old.projects().join("a.wwt").join("store").is_file(), "the old one stays");
    }

    #[test]
    fn a_project_file_moves_with_its_folder_of_files() {
        let (_dir, old, new) = bench();
        std::fs::create_dir_all(old.projects()).expect("projects");
        std::fs::write(old.projects().join("a.wwt"), b"x").expect("a project file");
        put(&old.projects().join("a.files"));
        put(&old.projects().join("b.files"));
        let moved = migrate_projects(&old, &new);
        assert_eq!(
            moved,
            Moved {
                moved: vec!["a.wwt".to_owned(), "b.files".to_owned()],
                left: vec![]
            }
        );
        assert!(new.projects().join("a.wwt").is_file(), "the file moved");
        assert!(new.projects().join("a.files").join("store").is_file(), "its folder of files with it");
    }

    #[test]
    fn a_project_whose_folder_of_files_is_taken_stays_whole() {
        let (_dir, old, new) = bench();
        std::fs::create_dir_all(old.projects()).expect("projects");
        std::fs::write(old.projects().join("a.wwt"), b"x").expect("a project file");
        put(&old.projects().join("a.files"));
        put(&new.projects().join("a.files"));
        let moved = migrate_projects(&old, &new);
        assert_eq!(moved, Moved { moved: vec![], left: vec!["a.wwt".to_owned()] });
        assert!(old.projects().join("a.wwt").is_file(), "the file stays");
        assert!(old.projects().join("a.files").join("store").is_file(), "with its folder of files");
    }

    #[test]
    fn the_same_folders_move_nothing() {
        let (_dir, old, _) = bench();
        put(&old.projects().join("a.wwt"));
        assert_eq!(migrate_projects(&old, &old), Moved::default());
        assert!(old.projects().join("a.wwt").is_dir());
    }
}
