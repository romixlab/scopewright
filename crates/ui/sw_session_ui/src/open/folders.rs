//! The folder each kind of file was last picked from, so the next dialog of that kind opens there (FILE-8). One
//! [Folders] serves every window of the app; the app saves it with its settings.

use super::PickKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The folder of the last pick of each kind, shared by the windows. A holder that panicked leaves two paths, each
/// whole: the next lock takes them as they are.
#[derive(Clone, Default)]
pub struct Folders(Arc<Mutex<Last>>);

/// The folders themselves.
#[derive(Default)]
struct Last {
    /// Where the last project was opened from.
    project: Option<PathBuf>,
    /// Where the last sound file was imported from.
    audio: Option<PathBuf>,
    /// Where the last file for a project's data was imported from.
    data: Option<PathBuf>,
    /// Where the last files of any kind were imported from; not saved.
    any: Option<PathBuf>,
}

impl Folders {
    /// The folders as saved: of the last project, of the last sound file, and of the last file for a project's data.
    pub fn new(project: Option<PathBuf>, audio: Option<PathBuf>, data: Option<PathBuf>) -> Self {
        Self(Arc::new(Mutex::new(Last { project, audio, data, any: None })))
    }

    /// The folder a dialog of `kind` opens in; `None` before the first pick of that kind.
    pub fn of(&self, kind: PickKind) -> Option<PathBuf> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match kind {
            PickKind::Project => last.project.clone(),
            PickKind::Audio => last.audio.clone(),
            PickKind::Data | PickKind::File => last.data.clone(),
            PickKind::Any | PickKind::Packets | PickKind::Importer | PickKind::Model => {
                last.any.as_ref().or(last.audio.as_ref()).or(last.data.as_ref()).cloned()
            }
        }
    }

    /// Takes `file`, picked in a dialog of `kind`: its folder is where the next one opens.
    pub(super) fn picked(&self, kind: PickKind, file: &Path) {
        let Some(folder) = file.parent().filter(|folder| !folder.as_os_str().is_empty()) else {
            return;
        };
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = match kind {
            PickKind::Project => &mut last.project,
            PickKind::Audio => &mut last.audio,
            PickKind::Data | PickKind::File => &mut last.data,
            PickKind::Any | PickKind::Packets | PickKind::Importer | PickKind::Model => &mut last.any,
        };
        *slot = Some(folder.to_path_buf());
    }
}

#[cfg(test)]
mod tests {
    use super::{Folders, PickKind};
    use std::path::{Path, PathBuf};

    #[test]
    fn each_kind_keeps_the_folder_of_its_own_last_pick() {
        let folders = Folders::new(Some(PathBuf::from("/saved")), None, None);
        assert_eq!(folders.of(PickKind::Project), Some(PathBuf::from("/saved")));
        assert_eq!(folders.of(PickKind::Audio), None);
        folders.picked(PickKind::Audio, Path::new("/sounds/a.wav"));
        folders.picked(PickKind::Audio, Path::new("b.wav"));
        assert_eq!(folders.of(PickKind::Audio), Some(PathBuf::from("/sounds")), "a bare name names no folder");
        assert_eq!(folders.of(PickKind::Data), None);
        assert_eq!(folders.of(PickKind::Any), Some(PathBuf::from("/sounds")), "without one of its own");
        assert_eq!(folders.of(PickKind::Project), Some(PathBuf::from("/saved")));
    }
}
