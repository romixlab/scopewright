//! The session's items on the bottom bar: its size and where it lies, and once it moved to the untitled folder, a
//! quiet item that says where, when and why, and offers Save as.

use super::Keeper;
use super::model::{Command, Shown};
use crate::saves::Saves;
use egui::{TextEdit, Ui};
use sw_api::sw_session_api::{AtLimit, KeptOwned, PROJECT_PATH_MAX, SpillNote, SpillWhy, StorageOwned};
use ve_basics::trim::bytes_text;
use ve_dash::{Item, Jobs};
use ve_theme::{ActionButton, Tip, Tone};

/// The readout of the session's size and where it lies; its id in the bar's settings.
pub const STORAGE: &str = "session.project.storage";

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
        SpillWhy::Asked => format!("session.project.spill moved its {held} in RAM"),
        SpillWhy::Opened => format!("a file opened into it moved its {held} in RAM first"),
        SpillWhy::Compared => format!("a comparison attached it and moved its {held} in RAM"),
        SpillWhy::Copied => format!("a span saved from it did not fit its RAM limit and moved its {held} in RAM first"),
        SpillWhy::Unknown(_) => format!("its {held} in RAM moved for a reason this build does not know"),
    };
    let at = ve_basics::countdown(0, note.at.raw() / 1_000_000_000);
    format!("At {at} on the session's clock {why}.")
}

impl Keeper {
    /// The readout of the session's size and where it lies, once read.
    pub fn storage_item(&self) -> Option<Item> {
        let shown = self.shown.as_ref()?;
        let storage = &shown.storage;
        let size = bytes_text(storage.bytes.get());
        let near = storage.full_in.is_some() || storage.dropped.get() > 0;
        let (label, tone) = match (&storage.kept, storage.full) {
            (_, true) => ("RAM full".to_owned(), Some(Tone::Crit)),
            (KeptOwned::Memory, false) => (format!("RAM {}", super::ram::share_text(storage)), near.then_some(Tone::Warn)),
            (KeptOwned::Spilled { .. }, false) => ("Untitled".to_owned(), Some(Tone::Warn)),
            (KeptOwned::Saved, false) => ("Saved".to_owned(), None),
            (KeptOwned::Unknown(_), false) => ("Kept".to_owned(), Some(Tone::Off)),
        };
        let item = Item::readout(STORAGE, label, size, SIZE_CHARS).hover(storage_hover(shown, self.way()));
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

    /// The item of where the session lies, and its id: [Self::memory_item](super::Keeper) while it is in RAM,
    /// [SPILLED] while in the untitled folder, none once saved. A click opens [Self::place_ui].
    pub fn place_item(&self) -> Option<(&'static str, Item)> {
        let spilled = self.spilled_item().map(|item| (SPILLED, item));
        spilled.or_else(|| self.memory_item().map(|item| (super::ram::MEMORY, item)))
    }

    /// The popover of [Self::place_item].
    pub fn place_ui(&mut self, ui: &mut Ui) {
        if self.shown.as_ref().and_then(Shown::spilled).is_some() {
            self.spilled_ui(ui);
        } else {
            self.memory_ui(ui);
        }
    }

    /// The quiet item while the session lies in the untitled folder: a click opens [Self::spilled_ui].
    fn spilled_item(&self) -> Option<Item> {
        let (folder, note) = self.shown.as_ref()?.spilled()?;
        let name = folder.rsplit(['/', '\\']).next().unwrap_or(folder);
        let when = note.map(|note| format!(" {}", spill_text(note))).unwrap_or_default();
        Some(Item::popover(SPILLED, format!("On disk in untitled/{name}")).hover(format!(
            "The session's data moved from RAM to {folder}; it is not saved under a name.{when} Click to save it as a \
             project."
        )))
    }

    /// The popover of [Self::spilled_item]: where the data lies, the path to save to, and Save as.
    fn spilled_ui(&mut self, ui: &mut Ui) {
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
        let busy = self.feed.commands_waiting() > 0;
        let why = blocked.or_else(|| busy.then(|| "A command of the session still runs".to_owned()));
        let tooltip = "Save the session to this path and go on there; a recording goes on into it";
        if ui.add(ActionButton::new("Save as", tooltip).disabled_because(why)).clicked() {
            let path = self.path_to_save().unwrap_or_default();
            self.send(Command::SaveAs(path));
        }
    }

    /// The path Save as writes: the one typed, else the suggested free one.
    pub(super) fn path_to_save(&self) -> Option<String> {
        self.path.clone().or_else(|| self.shown.as_ref()?.suggested.clone().ok())
    }

    /// The Save as button of a page, which has no path to type: the window's Save as asks. `why` says why it is off.
    pub(super) fn page_save_as_ui(&mut self, ui: &mut Ui, why: Option<String>) {
        let why = why.or_else(|| self.save_blocked());
        if ui.add(ActionButton::new("Save as…", self.way().save_as_help()).disabled_because(why)).clicked() {
            self.asks_save_as = true;
        }
    }

    /// The field of the path Save as writes, filled with the suggested free one; returns why Save as cannot run.
    pub(super) fn path_ui(&mut self, ui: &mut Ui) -> Option<String> {
        let suggested = self.shown.as_ref().map(|shown| shown.suggested.clone());
        if let Some(Err(why)) = &suggested {
            return Some(super::nowhere(why));
        }
        let mut path = self.path_to_save().unwrap_or_default();
        let field = TextEdit::singleline(&mut path).char_limit(PROJECT_PATH_MAX).desired_width(f32::INFINITY);
        let edited = Tip::new("Project file")
            .text("The project file to save to: a free name in the projects folder, or a path of your own")
            .show(ui.add(field))
            .changed();
        if edited {
            self.path = Some(path.clone());
        }
        path.trim().is_empty().then(|| "Give the path to save to".to_owned())
    }
}

/// The readout's tooltip: how much data there is, where it lies, and the limits that move it.
fn storage_hover(shown: &Shown, saves: Saves) -> String {
    let storage = &shown.storage;
    let (bytes, in_memory, max) = (storage.bytes.get(), storage.in_memory.get(), storage.memory_max.get());
    let held = format!("The session's data: {}, {} of it in RAM.", bytes_text(bytes), bytes_text(in_memory));
    let place = match (&storage.kept, &shown.suggested) {
        (KeptOwned::Memory, Ok(name)) if saves.in_page() => {
            let save = match (&shown.info.path, saves) {
                (Some(path), _) => format!("Save writes it to {}", path.0.as_str()),
                (None, Saves::Download(_)) => format!("Save downloads it as {name}"),
                (None, Saves::Disk | Saves::PageFile) => "Save asks for its file".to_owned(),
            };
            format!(
                "It lies in the memory of this page, up to {} (setting session.memory_max), and closing the tab drops \
                 it. {save}. {}",
                bytes_text(max),
                at_limit_text(storage.at_limit)
            )
        }
        (KeptOwned::Memory, Ok(_)) => format!(
            "Nothing of it is on disk: it stays in RAM, up to {} (setting session.memory_max), until it is saved or \
             spilled to the untitled folder, or the settings session.spill_bytes or session.spill_idle spill it. {}",
            bytes_text(max),
            at_limit_text(storage.at_limit)
        ),
        (KeptOwned::Memory, Err(_)) => format!(
            "There is no disk: it stays in RAM up to {} (setting session.memory_max). {}",
            bytes_text(max),
            at_limit_text(storage.at_limit)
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
    format!("{held} {place}{unsaved} A click opens the page Storage of the Settings.")
}

/// What happens at the RAM limit, as a sentence of the readout's tooltip.
fn at_limit_text(at_limit: AtLimit) -> &'static str {
    match at_limit {
        AtLimit::Stop => "There a recording stops; nothing is dropped.",
        AtLimit::DropOldest => "There a recording goes on and its oldest data leaves RAM, read as holes.",
        AtLimit::Unknown(_) => "What happens there is a kind this build does not know.",
    }
}
