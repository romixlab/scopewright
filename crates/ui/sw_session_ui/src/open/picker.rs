//! What asks the person for a file: the app's dialog, a page's, or a test's answer.

use super::{Folders, ReaderChoices};
use crate::saves::Saves;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::sw_data_api::StepRefOwned;
use wire_weaver::call::BoxFuture;

/// What a dialog is asked to pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    /// A project (.wwt).
    Project,
    /// A sound file.
    Audio,
    /// Network captures and CAN logs, with DBC files beside them.
    Packets,
    /// A file with tables, of any format.
    Data,
    /// A robot file or a mesh (FILE-32).
    Model,
    /// Any file, for the project to keep as it is.
    File,
    /// Files of any kind an import takes, several kinds at once.
    Any,
    /// A file for one importer that the person chose.
    Importer,
}

/// What a dialog asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// What it picks.
    pub kind: PickKind,
    /// Its title.
    pub title: String,
    /// Which files it shows, the filter it opens with first.
    pub filters: Vec<Filter>,
}

/// The files a dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// What they are called.
    pub label: String,
    /// How their names end, without the dot and each once; `*` is any file.
    pub endings: Vec<String>,
}

impl Filter {
    /// The files called `label`, whose names end in `endings`.
    pub(super) fn new<'e>(label: impl Into<String>, endings: impl IntoIterator<Item = &'e str>) -> Self {
        let mut once: Vec<String> = Vec::new();
        for ending in endings {
            if !once.iter().any(|known| known == ending) {
                once.push(ending.to_owned());
            }
        }
        Self { label: label.into(), endings: once }
    }

    /// Whether any file is shown with it.
    pub(super) const fn has_endings(&self) -> bool {
        !self.endings.is_empty()
    }
}

/// What the person picked at once for the project's data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedData {
    /// Where the files are, at least one.
    pub files: Vec<PathBuf>,
    /// The person wants the one file kept as it is; else the app looks for tables in them first.
    pub is_kept: bool,
    /// The importer they were picked for in the menu, which reads one file unless it says no.
    pub importer: Option<StepRefOwned>,
}

/// The DBC files picked in one dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedDbc {
    /// Where they are, at least one.
    pub files: Vec<PathBuf>,
    /// The files picked beside them that open now, logs among them; [super::Files::take_ended] says when each is read.
    pub beside: Vec<PathBuf>,
}

/// What asks the person for a path: the system's file dialog, or a test's answer.
pub trait Picker: Send + Sync {
    /// Asks for what `ask` says in a dialog that opens in `from`, else where the system says: one project, one
    /// file to keep or for one importer, or any number of the other kinds; none when the person closed the dialog without a pick.
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn pick(&self, ask: Ask, from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>>;

    /// Asks for the file to save a project to in a save dialog that opens in `suggested`'s folder with its name
    /// filled in; the person may change both. `None` when the person closed the dialog without a pick.
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>>;

    /// Asks for the file to save a bug report to, as [Self::save] does for a project (PLAT-80).
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn save_report(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        self.save(suggested)
    }

    /// How a save reaches the person's files: where it is a download there is no dialog, and [Self::save] is not asked.
    fn saves(&self) -> Saves {
        Saves::Disk
    }

    /// Why files of `kind` cannot be asked for here; `None` when they can.
    fn blocked(&self, _kind: PickKind) -> Option<&'static str> {
        None
    }
}

/// How a window asks for files: the dialog, none on the web, and the folder each kind was last picked from.
#[derive(Clone, Default)]
pub struct Dialogs {
    /// What asks; with none, only a drop opens.
    pub picker: Option<Arc<dyn Picker>>,
    /// Where each kind's dialog opens, shared by the windows.
    pub folders: Folders,
    /// What readers of data files start with, shared by the windows.
    pub choices: ReaderChoices,
}
