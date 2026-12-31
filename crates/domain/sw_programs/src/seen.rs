//! What the last look for programs saw of the folders, so that another one soon after need not read every program again.

use crate::on_path::Listing;
use crate::places::Places;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use sw_api_types::{SessionSpan, SessionTime};

/// How long a look answers for the next ones. A file changed without another size or time is told after it; the start of a
/// program reads its files whole each time.
const KEPT: SessionSpan = SessionSpan::new(5_000_000_000);
/// The most entries of one folder that are marked.
const ENTRIES_MAX: usize = 1024;
/// The most entries marked together.
const MARKS_MAX: usize = 16_384;

/// A file or folder as a look finds it, without reading what is in it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Mark {
    path: PathBuf,
    /// Its size and the time of its last change; `None` where the system does not tell.
    is: Option<(u64, Option<SystemTime>)>,
}

/// The folders as a look finds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marks(Vec<Mark>);

impl Marks {
    /// Of the folders of `places`, the list of what the person allowed, what they turned off, what was withdrawn and what
    /// `on_path` lists; `None` where there is too much to mark.
    pub(crate) fn of(places: &Places, on_path: &Listing) -> Option<Self> {
        let own = [places.list(), places.switched(), places.withdrawn(), places.known()];
        let mut marks: Vec<Mark> = own.into_iter().chain(on_path.files()).map(mark).collect();
        for folder in places.modules() {
            marks.push(mark(folder.path.clone()));
            for module in entries(&folder.path)? {
                let files = if module.is_dir() { entries(&module)? } else { Vec::new() };
                marks.push(mark(module));
                marks.extend(files.into_iter().map(mark));
                if marks.len() > MARKS_MAX {
                    return None;
                }
            }
        }
        // a folder tells its entries in any order
        marks.sort_unstable();
        Some(Self(marks))
    }
}

/// The paths in `folder`, none where it does not read; `None` past [ENTRIES_MAX].
fn entries(folder: &Path) -> Option<Vec<PathBuf>> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Some(Vec::new());
    };
    let some: io::Result<Vec<_>> = read.take(ENTRIES_MAX + 1).map(|entry| entry.map(|entry| entry.path())).collect();
    some.ok().filter(|some| some.len() <= ENTRIES_MAX)
}

/// The mark of what is at `path` now.
pub(crate) fn mark(path: PathBuf) -> Mark {
    // through a link, as the program behind it is what is read
    let is = std::fs::metadata(&path).ok().map(|about| (about.len(), about.modified().ok()));
    Mark { path, is }
}

/// What a look saw, and when it ended.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub(crate) marks: Marks,
    pub(crate) at: SessionTime,
}

impl Seen {
    /// Whether the look still answers at `now`, where the folders are as `marks` say.
    pub(crate) fn holds(&self, marks: &Marks, now: SessionTime) -> bool {
        let age = now.raw().saturating_sub(self.at.raw());
        (0..KEPT.get()).contains(&age) && self.marks == *marks
    }
}

#[cfg(test)]
mod tests {
    use super::{KEPT, Listing, Marks, Places, Seen};
    use std::time::{Duration, SystemTime};
    use sw_api_types::{SessionSpan, SessionTime};
    use sw_paths::Folders;

    #[test]
    fn a_look_answers_until_a_file_changes_or_it_is_old() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = Folders::under(root.path().to_owned());
        let module = folders.home().join("modules").join("a");
        std::fs::create_dir_all(&module).expect("a folder of the scratch folder");
        let program = module.join("export_a");
        std::fs::write(&program, "one").expect("written");
        let places = Places::of(&folders);
        let marks = || Marks::of(&places, &Listing::default()).expect("few files");
        let at = |nanos: i64| SessionTime::new(SessionSpan::new(nanos));
        let seen = Seen { marks: marks(), at: at(7) };

        assert!(seen.holds(&marks(), at(7)));
        assert!(seen.holds(&marks(), at(6 + KEPT.get())));
        assert!(!seen.holds(&marks(), at(7 + KEPT.get())), "too old");

        let file = std::fs::File::options().write(true).open(&program).expect("there");
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)).expect("another time");
        assert!(!seen.holds(&marks(), at(7)), "changed");

        let seen = Seen { marks: marks(), at: at(7) };
        std::fs::create_dir_all(places.list().parent().expect("in a folder")).expect("a folder");
        std::fs::write(places.list(), "").expect("written");
        assert!(!seen.holds(&marks(), at(7)), "another list");
    }
}
