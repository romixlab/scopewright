//! What the page offers to do, in words, and why an action is off.
//!
//! [Act::unbuilt] names the actions whose part is still missing, each with the reason its control shows. Whoever
//! builds a part takes its line out there.

use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned};
use ve_theme::ActionButton;
use ve_theme::icons::ph;

/// Something the page offers to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    /// An empty table with columns of one's own.
    NewTable,
    /// A text beside the data.
    NewNote,
    /// A script tile that offers a new program, analysis or decoder.
    NewScript,
    /// A folder.
    NewFolder,
    /// A file read into a table.
    Import,
    /// What the clipboard holds.
    Paste,
    /// A file as it is.
    KeepFile,
    /// A table from the timeline's selection.
    FromSelection,
    /// The example table, plot and note.
    Example,
    /// A setting of the project.
    SetSetting,
    /// A folder or a project elsewhere, read as one more place.
    Attach,
    /// The text inside the files.
    SearchFiles,
    /// The entry in a tile.
    Open,
    /// A step on the entry.
    Step,
    /// The entry as a file outside the project.
    TakeOut,
    /// The entry in the program the PC opens it with.
    OpenOutside,
    /// A copy for every project of this PC.
    KeepOnPc,
    /// The entry gone from the project.
    Remove,
}

impl Act {
    /// The kinds of the menu New.
    pub(crate) const NEW: [Self; 4] = [Self::NewTable, Self::NewNote, Self::NewScript, Self::NewFolder];
    /// The bar, after its menu New.
    pub(crate) const BAR: [Self; 4] = [Self::Import, Self::Paste, Self::KeepFile, Self::FromSelection];
    /// The starts of an empty project.
    pub(crate) const STARTS: [Self; 4] = [Self::Import, Self::KeepFile, Self::FromSelection, Self::Example];
    /// What the Inspector's place offers for the entry picked.
    pub(crate) const ENTRY: [Self; 6] = [
        Self::Open,
        Self::Step,
        Self::TakeOut,
        Self::OpenOutside,
        Self::KeepOnPc,
        Self::Remove,
    ];

    /// The label of its control in the bar, in a menu and at an entry.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::NewTable => "Table",
            Self::NewNote => "Note",
            Self::NewScript => "Script",
            Self::NewFolder => "Folder",
            Self::Import => "Import",
            Self::Paste => "Paste",
            Self::KeepFile => "Keep a file",
            Self::FromSelection => "From selection",
            Self::Example => "Put in example data",
            Self::SetSetting => "Set for this project",
            Self::Attach => "Attach a place",
            Self::SearchFiles => "In files",
            Self::Open => "Open",
            Self::Step => "Run a step",
            Self::TakeOut => "Take out",
            Self::OpenOutside => "Open outside",
            Self::KeepOnPc => "Keep on this PC",
            Self::Remove => "Remove",
        }
    }

    /// The label among the starts, where it stands without the bar's context.
    pub(crate) const fn start(self) -> &'static str {
        match self {
            Self::Import => "Import a table",
            Self::FromSelection => "Make a table from a selection",
            _ => self.label(),
        }
    }

    /// What a click does.
    pub(crate) const fn help(self) -> &'static str {
        match self {
            Self::NewTable => "Makes an empty table with columns and units of your own",
            Self::NewNote => "Writes a text that stays with the project",
            Self::NewScript => "Opens a script tile beside the list, to write a program, an analysis or a decoder",
            Self::NewFolder => "Makes a folder to sort entries into",
            Self::Import => "Reads a CSV or another file into a table, with a preview first",
            Self::Paste => "Takes in a table, a picture or a text from the clipboard",
            Self::KeepFile => "Takes a photo, a PDF or any other file in as it is",
            Self::FromSelection => "Turns the span selected on the timeline into a table",
            Self::Example => "A small table with a plot and a note, to look around in; one undo takes it out again",
            Self::SetSetting => "Sets a setting for everyone who opens this project",
            Self::Attach => "Shows a folder on another drive or the data of another project here, to read",
            Self::SearchFiles => "Searches the text inside the files too, with progress",
            Self::Open => "Opens the entry in a tile beside the list",
            Self::Step => "Runs a step on the entry, such as a fit or a filter, and keeps its result",
            Self::TakeOut => "Writes the entry to a file outside the project",
            Self::OpenOutside => "Opens a copy in the program this PC has for such a file",
            Self::KeepOnPc => "Copies the entry to this PC, for every project",
            Self::Remove => "Takes the entry out of the project; undo brings it back",
        }
    }

    /// Its icon in the bar and among the starts.
    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::NewTable => ph::TABLE,
            Self::NewNote => ph::NOTE,
            Self::NewScript => ph::FILE_CODE,
            Self::NewFolder => ph::FOLDER_PLUS,
            Self::Import => ph::DOWNLOAD_SIMPLE,
            Self::Paste => ph::CLIPBOARD_TEXT,
            Self::KeepFile => ph::FILE_PLUS,
            Self::FromSelection => ph::SELECTION_PLUS,
            Self::Example => ph::SPARKLE,
            _ => ph::PLUS,
        }
    }

    /// Why no control of this version can do it, and what will turn it on.
    // TODO(DATA-1): take out the line of each part once it is built.
    const fn unbuilt(self) -> Option<&'static str> {
        Some(match self {
            Self::NewScript | Self::Open => return None,
            Self::NewTable => "Not built yet: scripts and agents can make a table, but this page does not list it in this version",
            Self::NewNote => "Not built yet: a project cannot keep a note in this version",
            Self::NewFolder => "Not built yet: folders come with the first entries a project can keep",
            Self::Import => "Not built yet: files can be read, but the import cannot keep the table in this version",
            Self::Paste => "Not built yet: this page cannot keep what the clipboard holds in this version",
            Self::KeepFile => "Not built yet: a project cannot keep a file in this version",
            Self::FromSelection => "Not built yet. Once it is, select a span on the timeline first",
            Self::Example => "Not built yet: this page cannot keep the example's table and note in this version",
            Self::SetSetting => "Not built yet: a project cannot hold settings in this version",
            Self::Attach => "Not built yet: only this project and this PC are shown in this version",
            Self::SearchFiles => "Not built yet: names are searched, the text inside files is not",
            Self::Step => "Not built yet: a step needs a table, and this page does not list tables in this version",
            Self::TakeOut => "Not built yet: entries cannot be written to a file in this version",
            Self::OpenOutside => "Not built yet: entries cannot be opened in another program in this version",
            Self::KeepOnPc => "Not built yet: this PC cannot keep entries in this version",
            Self::Remove => "Not built yet here. A script is removed in its own tile",
        })
    }

    /// Why it is off for `entry`, the one picked; an action that needs none asks [Self::off].
    pub(crate) fn off_for(self, entry: Option<&EntryInfoOwned>) -> Option<&'static str> {
        let Some(entry) = entry else {
            return Some("Pick an entry in the list first");
        };
        if self == Self::Open && !matches!(entry.kind, EntryKindOwned::Script { .. }) {
            return Some("Not built yet: only scripts open in a tile in this version");
        }
        self.unbuilt()
    }

    /// Why it is off now, for an action that needs no entry.
    pub(crate) fn off(self) -> Option<&'static str> {
        self.unbuilt()
    }

    /// Its button, labelled `label` with its icon before it.
    pub(crate) fn button(self, label: &str) -> ActionButton {
        ActionButton::icon(format!("{} {label}", self.icon()), label, self.help()).disabled_because(self.off())
    }
}

#[cfg(test)]
mod tests {
    use super::Act;

    /// What a control says while it is off is a sentence for a person, without an ID of a feature.
    #[test]
    fn each_reason_is_in_plain_words() {
        let all = [
            Act::NEW.as_slice(),
            &Act::BAR,
            &Act::STARTS,
            &Act::ENTRY,
            &[Act::SetSetting, Act::Attach, Act::SearchFiles],
        ];
        for act in all.into_iter().flatten() {
            assert!(!act.help().is_empty(), "{act:?}");
            if let Some(why) = act.off() {
                assert!(why.contains(' ') && !why.contains("DATA-") && !why.contains("data."), "{act:?}: {why}");
            }
        }
    }
}
