//! The session's items on the bottom bar: its size and where it lies, and once it moved to the untitled folder, a
//! quiet item that says where, when and why, and offers Save as.

use super::Keeper;
use super::model::{Command, Shown};
use egui::{TextEdit, Ui};
use sw_api::sw_session_api::{KeptOwned, PROJECT_PATH_MAX, SpillNote, SpillWhy, StorageOwned};
use ve_basics::trim::bytes_text;
use ve_dash::{Item, Jobs};
use ve_theme::{ActionButton, Tone};

/// The readout of the session's size and where it lies; its id in the bar's settings.
pub const STORAGE: &str = "session.storage";

/// The item that says the session lies in the untitled folder and offers Save as.
pub const SPILLED: &str = "session.spilled";

/// Why the save's job has no Cancel.
const UNCANCELLABLE: &str = "A save runs to its end: stopping it would leave the project half written";

/// The readout's value width: "1023.9 MiB".
const SIZE_CHARS: usize = 10;

/// What the notice says when a recording stopped at the RAM limit.
pub(super) fn full_text(storage: &StorageOwned) -> String {
    format!(
        "Recording stopped: the session holds its RAM limit of {} (setting session.memory_max). Nothing more is \
         recorded until it is closed.",
        bytes_text(storage.memory_max.get())
    )
}

/// When and why the session moved to the untitled folder: "At 0:47 on the session's clock its 830 MiB in RAM passed
/// the setting `session.spill_bytes`, 512 MiB."
pub(super) fn spill_text(note: &SpillNote) -> String {
    let held = bytes_text(note.in_memory.get());
    let why = match note.why {
        SpillWhy::Size { spill_bytes } => {
            format!("its {held} in RAM passed the setting session.spill_bytes, {}", bytes_text(spill_bytes.get()))
        }
        SpillWhy::Idle { spill_idle } => {
            format!("its {held} in RAM sat unsaved for the setting session.spill_idle, {} s", spill_idle.get())
        }
        SpillWhy::Asked => format!("session.spill moved its {held} in RAM"),
        SpillWhy::Opened => format!("a file opened into it moved its {held} in RAM first"),
        SpillWhy::Compared => format!("a comparison attached it and moved its {held} in RAM"),
        SpillWhy::Unknown(_) => format!("its {held} in RAM moved for a reason this build does not know"),
    };
    let at = ve_basics::countdown(0, note.at.raw() / 1_000_000_000);
    format!("At {at} on the session's clock {why}.")
}

impl Keeper {
    /// The readout of the session's size and where it lies, once read.
    pub fn storage_item(&self) -> Option<Item> {
        let shown = self.shown.as_ref()?;
        let storage = &shown.info.storage;
        let size = bytes_text(storage.bytes.get());
        let (label, tone) = match (&storage.kept, storage.full) {
            (_, true) => ("RAM full", Some(Tone::Crit)),
            (KeptOwned::Memory, false) => ("RAM", None),
            (KeptOwned::Spilled { .. }, false) => ("Untitled", Some(Tone::Warn)),
            (KeptOwned::Saved, false) => ("Saved", None),
            (KeptOwned::Unknown(_), false) => ("Kept", Some(Tone::Off)),
        };
        let item = Item::readout(STORAGE, label, size, SIZE_CHARS).hover(storage_hover(shown));
        Some(match tone {
            Some(tone) => item.tone(tone),
            None => item,
        })
    }

    /// Keeps the save's entry in `jobs` while a save runs: its progress moves, no Cancel is offered.
    pub(super) fn show_save(&mut self, jobs: &Jobs) {
        if !self.saving() {
            self.job = None;
            return;
        }
        let job = self.job.get_or_insert_with(|| jobs.start("Saving the session").uncancellable(UNCANCELLABLE));
        let listed = self.shown.as_ref().and_then(|shown| shown.saving.as_ref());
        job.set(listed.map_or(0.0, |info| f32::from(info.done.get()) / 1000.0));
    }

    /// The quiet item while the session lies in the untitled folder: a click opens [Self::spilled_ui].
    pub fn spilled_item(&self) -> Option<Item> {
        let (folder, note) = self.shown.as_ref()?.spilled()?;
        let name = folder.rsplit(['/', '\\']).next().unwrap_or(folder);
        let when = note.map(|note| format!(" {}", spill_text(note))).unwrap_or_default();
        Some(Item::popover(SPILLED, format!("On disk in untitled/{name}")).hover(format!(
            "The session's data moved from RAM to {folder}; it is not saved under a name.{when} Click to save it as a \
             project."
        )))
    }

    /// The popover of [Self::spilled_item]: where the data lies, the path to save to, and Save as.
    pub fn spilled_ui(&mut self, ui: &mut Ui) {
        let Some((folder, note)) = self
            .shown
            .as_ref()
            .and_then(Shown::spilled)
            .map(|(folder, note)| (folder.to_owned(), note.copied()))
        else {
            ui.weak("The session lies in RAM or in its project again.");
            return;
        };
        ui.label(format!("The session's data lies in {folder}, not saved under a name."));
        if let Some(note) = note {
            ui.label(spill_text(&note));
        }
        let blocked = self.path_ui(ui);
        let busy = !self.feed.commands().is_empty();
        let why = blocked.or_else(|| busy.then(|| "A command of the session still runs".to_owned()));
        let tooltip = "Save the session to this path and go on there; a recording goes on into it";
        if ui.add(ActionButton::new("Save as", tooltip).primary().disabled_because(why)).clicked() {
            let path = self.path_to_save().unwrap_or_default();
            self.send(Command::SaveAs(path));
        }
    }

    /// The path Save as writes: the one typed, else the suggested free one.
    pub(super) fn path_to_save(&self) -> Option<String> {
        self.path.clone().or_else(|| self.shown.as_ref()?.suggested.clone().ok())
    }

    /// The field of the path Save as writes, filled with the suggested free one; returns why Save as cannot run.
    pub(super) fn path_ui(&mut self, ui: &mut Ui) -> Option<String> {
        let suggested = self.shown.as_ref().map(|shown| shown.suggested.clone());
        if let Some(Err(why)) = &suggested {
            return Some(super::nowhere(why));
        }
        let mut path = self.path_to_save().unwrap_or_default();
        let field = TextEdit::singleline(&mut path).char_limit(PROJECT_PATH_MAX).desired_width(f32::INFINITY);
        let edited = ui
            .add(field)
            .on_hover_text("The project file to save to: a free name in the projects folder, or a path of your own")
            .changed();
        if edited {
            self.path = Some(path.clone());
        }
        path.trim().is_empty().then(|| "Give the path to save to".to_owned())
    }
}

/// The readout's tooltip: how much data there is, where it lies, and the limits that move it.
fn storage_hover(shown: &Shown) -> String {
    let storage = &shown.info.storage;
    let (bytes, in_memory, max) = (storage.bytes.get(), storage.in_memory.get(), storage.memory_max.get());
    let held = format!("The session's data: {}, {} of it in RAM.", bytes_text(bytes), bytes_text(in_memory));
    let place = match (&storage.kept, &shown.suggested) {
        (KeptOwned::Memory, Ok(_)) => "Nothing of it is on disk yet: it moves to the untitled folder past the setting \
                                       session.spill_bytes, or once it sat unsaved for session.spill_idle."
            .to_owned(),
        (KeptOwned::Memory, Err(_)) => format!(
            "There is no disk: it stays in RAM up to {} (setting session.memory_max), and a recording stops there.",
            bytes_text(max)
        ),
        (KeptOwned::Spilled { path, spill }, _) => {
            let when = spill.as_ref().map(|note| format!(" {}", spill_text(note))).unwrap_or_default();
            format!("It lies in {}, not saved under a name.{when}", path.0.as_str())
        }
        (KeptOwned::Saved, _) => {
            let path = shown.info.path.as_ref().map_or("its project", |path| path.0.as_str());
            format!("It is saved in {path}.")
        }
        (KeptOwned::Unknown(_), _) => "Where it lies is a kind this build does not know.".to_owned(),
    };
    let unsaved = if shown.info.unsaved { " It has changes not saved." } else { "" };
    format!("{held} {place}{unsaved}")
}
