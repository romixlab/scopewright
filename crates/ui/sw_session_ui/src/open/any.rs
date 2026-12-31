//! Any file an import reads, asked for in one dialog (FILE-3): the sounds go where File, Import, Audio… puts them, a project
//! or a bug report opens, and the rest goes to the import window of the project's data. The importers that have no action of
//! their own (FILE-26) are asked for here too.

use super::importers::{Chosen, Endings, Importers, is_menu};
use super::model::{self, Done, How, Origin, Pick};
use super::{Ask, Files, Folders, PickKind, PickedData, Picker};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_data_api::ImporterEntryOwned;
use sw_api::sw_session_api::Spill;
use ve_basics::actions::Actions;
use ve_theme::Tone;
use ve_theme::command_palette::Item as PaletteItem;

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

/// Asks for files of any kind, then sorts them by their `endings`.
async fn pick_any(api: Caller, (asked, endings): (Ask, Endings), (picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    let files = match model::ask(Arc::clone(&picker), asked, &folders).await {
        Ok(files) => files,
        Err(why) => return Done::Cancelled(why),
    };
    let (mut sounds, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| endings.is_sound(file));
    let (opened, data): (Vec<_>, Vec<_>) = others.into_iter().partition(|file| opens(&endings, file));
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

/// Whether the session opens `file` by itself: by its name, or where that may be a table's too, by its first lines.
fn opens(endings: &Endings, file: &Path) -> bool {
    endings.opens(file) || (endings.is_either(file) && model::is_can_log(file))
}

/// Asks for a file for the importer `chosen`. The session opens it by itself where it can; else the import window has it.
async fn pick_for(chosen: Chosen, endings: Endings, (picker, folders): (Arc<dyn Picker>, Folders)) -> Done {
    let files = match model::ask(picker, chosen.ask, &folders).await {
        Ok(files) => files,
        Err(why) => return Done::Cancelled(why),
    };
    if chosen.opens_at_once && files.iter().all(|file| opens(&endings, file)) {
        return Done::Sorted(Sorted { sounds: None, opened: files, data: Vec::new(), refused: None });
    }
    Done::Data(PickedData { files, is_kept: chosen.is_kept, importer: Some(chosen.importer) })
}

impl Files {
    /// Goes by the importers `list` from now on.
    pub fn use_importers(&mut self, list: Vec<ImporterEntryOwned>) {
        self.importers = Importers::new(list);
    }

    /// Puts the importers that have no action of their own into the Import menu of `actions`.
    pub fn show_importers(&self, actions: &mut Actions) {
        self.importers.show_in(actions, self.blocked(PickKind::Importer));
    }

    /// The same importers for the command palette; a pick of one goes to [Self::ask_importer].
    pub fn importer_items(&self) -> impl Iterator<Item = PaletteItem<'_>> {
        self.importers.palette(self.blocked(PickKind::Importer))
    }

    /// Follows a pick of `key` in the menu `id`; returns whether that is a menu of importers.
    pub fn fire_importer(&mut self, id: &str, key: &str) -> bool {
        let is_ours = is_menu(id);
        if is_ours {
            self.ask_importer(key);
        }
        is_ours
    }

    /// Whether a drop of `file` opens it, by its name: a project, a bug report, or what the session reads by itself.
    pub fn opens(&self, file: &Path) -> bool {
        self.importers.endings().opens(file)
    }

    /// Asks the person for a file for the importer that a pick of `key` in the menu or the command palette chose.
    pub fn ask_importer(&mut self, key: &str) {
        let chosen = match self.importers.chosen(key) {
            Some(Ok(chosen)) => chosen,
            Some(Err(why)) => return self.notice(Tone::Warn, why.to_owned()),
            None => return self.notice(Tone::Warn, "This importer is there no more: its module was turned off".to_owned()),
        };
        let Some(picker) = self.asking(PickKind::Importer) else { return };
        let endings = self.importers.endings().clone();
        self.start("data.import", pick_for(chosen, endings, (picker, self.folders.clone())));
    }

    /// Asks the person for files of any kind an import reads: sounds go into the session as [Self::ask_audio] has them, and
    /// tables come out of [Self::take_data].
    pub fn ask_any(&mut self) {
        let Some(picker) = self.asking(PickKind::Any) else { return };
        let by = (self.importers.ask(PickKind::Any), self.importers.endings().clone());
        self.start("session.tapes.onto_tracks", pick_any(self.caller(), by, (picker, self.folders.clone())));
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
            self.data.push(PickedData { files: data, is_kept: false, importer: None });
        }
    }
}

/// Whether the name of `file` ends in one of `endings`.
pub(super) fn ends_in<E: AsRef<str>>(file: &Path, endings: &[E]) -> bool {
    file.extension()
        .is_some_and(|extension| endings.iter().any(|known| extension.eq_ignore_ascii_case(known.as_ref())))
}
