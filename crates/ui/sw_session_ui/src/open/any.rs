//! Any file an import reads, asked for in one dialog (FILE-3): the sounds go where File, Import, Audio… puts them, a project
//! or a bug report opens, and the rest goes to the import window of the project's data. A DBC file is handed
//! to the app with the files picked beside it: a log among them may be what it names the signals of (CAN-6).

use super::model::{self, Done, How, Origin, Pick};
use super::{Files, Folders, PickKind, PickedData, PickedDbc, Picker};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_session_api::Spill;
use ve_theme::Tone;

/// The files of one dialog, by what takes them.
#[derive(Debug)]
pub(crate) struct Sorted {
    /// The sounds, as [Done::Picked] has them.
    sounds: Option<Box<Done>>,
    /// Projects and bug reports.
    opened: Vec<PathBuf>,
    /// The rest: a reader says whether it takes one.
    data: Vec<PathBuf>,
    /// The DBC files.
    signals: Vec<PathBuf>,
    /// Why no sound is read here, where one was picked.
    refused: Option<&'static str>,
}

/// Asks for files of any kind, then sorts them.
async fn pick_any(api: Caller, (picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    let files = match model::ask(Arc::clone(&picker), PickKind::Any, &folders).await {
        Ok(files) => files,
        Err(why) => return Done::Cancelled(why),
    };
    let (signals, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| is_dbc(file));
    let (mut sounds, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| model::is_sound(file));
    let (opened, data): (Vec<_>, Vec<_>) = others.into_iter().partition(|file| model::opens(file) || model::is_can_log(file));
    let keep = |kind: PickKind, files: &[PathBuf]| files.first().map(|file| folders.picked(kind, file));
    keep(PickKind::Audio, &sounds);
    keep(PickKind::Data, &data);
    let refused = picker.blocked(PickKind::Audio).filter(|_| !sounds.is_empty());
    if refused.is_some() {
        sounds.clear();
    }
    let sounds = if sounds.is_empty() {
        None
    } else {
        Some(Box::new(model::read_picked(&api, sounds).await))
    };
    Done::Sorted(Sorted { sounds, opened, data, signals, refused })
}

/// Asks for captures and logs, and DBC files beside them; each file but those opens.
async fn pick_captures((picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    let files = match model::ask(picker, PickKind::Packets, &folders).await {
        Ok(files) => files,
        Err(why) => return Done::Cancelled(why),
    };
    let (signals, opened) = files.into_iter().partition(|file| is_dbc(file));
    Done::Sorted(Sorted { sounds: None, opened, data: Vec::new(), signals, refused: None })
}

/// Whether `file` is a DBC file by its name.
fn is_dbc(file: &Path) -> bool {
    ends_in(file, &["dbc"])
}

impl Files {
    /// Asks the person for files of any kind an import reads: sounds go into the session as [Self::ask_audio] has them, and
    /// tables come out of [Self::take_data].
    pub fn ask_any(&mut self) {
        let Some(picker) = self.asking(PickKind::Any) else { return };
        self.start("session.tapes.onto_tracks", pick_any(self.caller(), (picker, self.folders.clone())));
    }

    /// Asks the person for captures and logs, and opens them.
    pub(super) fn ask_captures(&mut self) {
        let Some(picker) = self.asking(PickKind::Packets) else { return };
        self.start("session.tapes.open_file", pick_captures((picker, self.folders.clone())));
    }

    /// Has each of the files `sorted` go to what takes it.
    pub(super) fn sorted(&mut self, sorted: Sorted) {
        let Sorted { sounds, opened, data, signals, refused } = sorted;
        if !signals.is_empty() {
            self.signals.push(PickedDbc { files: signals, beside: opened.clone() });
        }
        if let Some(why) = refused {
            self.notice(Tone::Warn, why.to_owned());
        }
        if let Some(Done::Picked { picked, left, placing }) = sounds.map(|sounds| *sounds) {
            self.picked(picked, left, placing);
        }
        for file in opened {
            let how = (How::New(None), Spill::Ask);
            self.open_as(file, how, Origin::Plain);
        }
        if !data.is_empty() {
            self.data.push(PickedData { files: data, is_kept: false });
        }
    }
}

/// Whether the name of `file` ends in one of `endings`.
pub(super) fn ends_in(file: &Path, endings: &[&str]) -> bool {
    file.extension()
        .is_some_and(|extension| endings.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}
