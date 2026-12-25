//! The list of entries by group: Tables, Pictures, Files, Scripts, Settings.

use egui::{RichText, Ui};
use sw_api::sw_api_types::DataRoot;
use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryStateOwned};

/// A group of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Tables,
    Pictures,
    Files,
    Scripts,
    Settings,
}

impl Group {
    /// The groups, in the list's order.
    const ALL: [Self; 5] = [Self::Tables, Self::Pictures, Self::Files, Self::Scripts, Self::Settings];

    const fn title(self) -> &'static str {
        match self {
            Self::Tables => "Tables",
            Self::Pictures => "Pictures",
            Self::Files => "Files",
            Self::Scripts => "Scripts",
            Self::Settings => "Settings",
        }
    }

    /// The group of an entry; one of a kind this build does not know stands with the files.
    fn of(kind: &EntryKindOwned) -> Self {
        match kind {
            EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } => Self::Tables,
            EntryKindOwned::File { media_type } if media_type.as_str().starts_with("image/") => Self::Pictures,
            EntryKindOwned::Script { .. } => Self::Scripts,
            EntryKindOwned::Setting => Self::Settings,
            EntryKindOwned::File { .. } | EntryKindOwned::Unknown(_) => Self::Files,
        }
    }
}

/// The path of `entry` below its root, as a line shows it: characters that do not show are written out.
fn name(entry: &EntryInfoOwned) -> String {
    let path = entry.path.0.as_str();
    sw_panels::shown(DataRoot::split(path).map_or(path, |(_, rest)| rest))
}

/// What a line says of its entry beside the name: the rows of a table, else the size, then each mark in a word.
fn fact(entry: &EntryInfoOwned) -> String {
    let mut fact = match &entry.kind {
        EntryKindOwned::Table { rows, .. } => format!("{} rows", rows.get()),
        EntryKindOwned::Grid { cells, .. } => format!("{} cells", cells.get()),
        _ => format!("{} bytes", entry.size.get()),
    };
    match &entry.state {
        EntryStateOwned::Whole => {}
        EntryStateOwned::Growing => fact.push_str(", being written"),
        EntryStateOwned::EndedEarly => fact.push_str(", ended early"),
        EntryStateOwned::Damaged { .. } | EntryStateOwned::Unknown(_) => fact.push_str(", damaged"),
    }
    if entry.is_stale {
        fact.push_str(", stale");
    }
    if entry.is_from_outside {
        fact.push_str(", from outside");
    }
    fact
}

/// Draws `entries` by group, a group without any left out.
pub(crate) fn ui(ui: &mut Ui, entries: &[EntryInfoOwned]) {
    for group in Group::ALL {
        let mut lines = entries.iter().filter(|entry| Group::of(&entry.kind) == group).peekable();
        if lines.peek().is_none() {
            continue;
        }
        ui.label(RichText::new(group.title()).strong());
        for entry in lines {
            ui.horizontal(|ui| {
                ui.label(name(entry));
                ui.weak(fact(entry));
            });
        }
    }
}
