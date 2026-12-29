//! Any file an import reads, asked for in one dialog (FILE-3): the sounds go where File, Import, Audio… puts them, a project
//! or a bug report opens, and the rest goes to the import window of the project's data.

use super::model::{self, Done, How, Origin, Pick};
use super::{Files, Folders, PickKind, PickedData, Picker};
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
    /// Why no sound is read here, where one was picked.
    refused: Option<&'static str>,
}

/// Asks for files of any kind, then sorts them.
async fn pick_any(api: Caller, (picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    let files = picker.pick(PickKind::Any, folders.of(PickKind::Any)).await;
    let Some(first) = files.first() else {
        return Done::Cancelled;
    };
    folders.picked(PickKind::Any, first);
    let (mut sounds, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| model::is_sound(file));
    let (opened, data): (Vec<_>, Vec<_>) = others.into_iter().partition(|file| model::opens(file));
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
    Done::Sorted(Sorted { sounds, opened, data, refused })
}

impl Files {
    /// Asks the person for files of any kind an import reads: sounds go into the session as [Self::ask_audio] has them, and
    /// tables come out of [Self::take_data].
    pub fn ask_any(&mut self) {
        let Some(picker) = self.asking(PickKind::Any) else { return };
        self.start("session.tapes.onto_tracks", pick_any(self.caller(), (picker, self.folders.clone())));
    }

    /// Has each of the files `sorted` go to what takes it.
    pub(super) fn sorted(&mut self, sorted: Sorted) {
        let Sorted { sounds, opened, data, refused } = sorted;
        if let Some(why) = refused {
            self.notice(Tone::Warn, why.to_owned());
        }
        if let Some(Done::Picked { picked, left, placing }) = sounds.map(|sounds| *sounds) {
            self.picked(picked, left, placing);
        }
        for file in opened {
            let how = (How::New(None), Spill::Ask);
            self.start("session.tapes.open_file", model::open(self.caller(), Pick::Path(file), how, Origin::Plain));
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
