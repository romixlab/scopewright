//! What the page offers to do, in words, and why an action is off.
//!
//! [WORDS] says it all in one place, also why an action whose part is still missing is off.

use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryStateOwned};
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
    /// Another name or folder for the entry.
    Rename,
    /// The note of the entry.
    Note,
    /// What an older version kept, to where it holds.
    BringInOld,
}

/// All the page says about one action.
struct Words {
    /// The action, for the check of the table's order.
    act: Act,
    /// The label of its control in the bar, in a menu and at an entry.
    label: &'static str,
    /// Its icon in the bar and among the starts.
    icon: &'static str,
    /// What a click does.
    help: &'static str,
    /// Why no control of this version can do it.
    off: Option<&'static str>,
}

/// The words of every action, in the order of [Act].
// TODO(DATA-1): an action's `off` becomes `None` once its part is built.
const WORDS: [Words; 21] = [
    Words {
        act: Act::NewTable,
        label: "Table",
        icon: ph::TABLE,
        help: "A table typed in here, with columns and units of your own",
        off: None,
    },
    Words {
        act: Act::NewNote,
        label: "Note",
        icon: ph::NOTE,
        help: "Writes a text that stays with the project",
        off: None,
    },
    Words {
        act: Act::NewScript,
        label: "Script",
        icon: ph::FILE_CODE,
        help: "Opens a script tile beside the list, to write a program, an analysis or a decoder",
        off: None,
    },
    Words {
        act: Act::NewFolder,
        label: "Folder",
        icon: ph::FOLDER_PLUS,
        help: "Makes a folder to sort entries into",
        off: Some("A folder is there as soon as an entry lies in it: rename one to folder/name"),
    },
    Words {
        act: Act::Import,
        label: "Import",
        icon: ph::DOWNLOAD_SIMPLE,
        help: "Reads a CSV or another file into a table, with a preview first; the list then shows it",
        off: None,
    },
    Words {
        act: Act::Paste,
        label: "Paste",
        icon: ph::CLIPBOARD_TEXT,
        help: "Takes in a table, a picture or a text from the clipboard",
        off: Some("Not built yet: this page cannot keep what the clipboard holds in this version"),
    },
    Words {
        act: Act::KeepFile,
        label: "Keep a file",
        icon: ph::FILE_PLUS,
        help: "Takes a photo, a PDF or any other file in as it is",
        off: Some("Not built yet here: an agent can put a file into the project"),
    },
    Words {
        act: Act::FromSelection,
        label: "From selection",
        icon: ph::SELECTION_PLUS,
        help: "Turns the span selected on the timeline into a table",
        off: Some("Not built yet. Once it is, select a span on the timeline first"),
    },
    Words {
        act: Act::Example,
        label: "Put in example data",
        icon: ph::SPARKLE,
        help: "A small table with a plot and a note, to look around in; one undo takes it out again",
        off: Some("Not built yet: this page cannot keep the example's table and note in this version"),
    },
    Words {
        act: Act::SetSetting,
        label: "Set for this project",
        icon: ph::PLUS,
        help: "Opens the settings of this project, which hold for everyone who opens it",
        off: None,
    },
    Words {
        act: Act::Attach,
        label: "Attach a place",
        icon: ph::PLUS,
        help: "Shows a folder on another drive or the data of another project here, to read",
        off: Some("Not built yet: only this project and this PC are shown in this version"),
    },
    Words {
        act: Act::SearchFiles,
        label: "In files",
        icon: ph::PLUS,
        help: "Searches the text inside the files too, with progress",
        off: Some("Not built yet: names are searched, the text inside files is not"),
    },
    Words {
        act: Act::Open,
        label: "Open",
        icon: ph::PLUS,
        help: "Opens the entry in a tile beside the list",
        off: None,
    },
    Words {
        act: Act::Step,
        label: "Run a step",
        icon: ph::PLUS,
        help: "Tries a step on the table, such as a fit or a filter, and keeps its result beside it",
        off: None,
    },
    Words {
        act: Act::TakeOut,
        label: "Take out",
        icon: ph::PLUS,
        help: "Writes the entry to a file outside the project",
        off: Some("Not built yet here: an agent can write a file of the project to disk"),
    },
    Words {
        act: Act::OpenOutside,
        label: "Open outside",
        icon: ph::PLUS,
        help: "Opens a copy in the program this PC has for such a file",
        off: Some("Not built yet: entries cannot be opened in another program in this version"),
    },
    Words {
        act: Act::KeepOnPc,
        label: "Keep on this PC",
        icon: ph::PLUS,
        help: "Copies the entry to this PC, for every project",
        off: Some("Not built yet: this PC cannot keep entries in this version"),
    },
    Words {
        act: Act::Remove,
        label: "Remove",
        icon: ph::PLUS,
        help: "Takes the entry out of the project; undo brings it back",
        off: None,
    },
    Words {
        act: Act::Rename,
        label: "Rename or move",
        icon: ph::PLUS,
        help: "Gives the entry another name; a / in it puts it into a folder",
        off: None,
    },
    Words {
        act: Act::Note,
        label: "Write a note",
        icon: ph::PLUS,
        help: "Says what the next person should know of the entry",
        off: None,
    },
    Words {
        act: Act::BringInOld,
        label: "Bring them in",
        icon: ph::DOWNLOAD_SIMPLE,
        help: "Puts them where this version keeps them, so that they hold; one undo takes that back",
        off: None,
    },
];

const _: () = {
    let mut at = 0;
    while at < WORDS.len() {
        assert!(WORDS[at].act as usize == at, "the table has the order of the enum");
        at += 1;
    }
};

impl Act {
    /// The kinds of the menu New.
    pub(crate) const NEW: [Self; 4] = [Self::NewTable, Self::NewNote, Self::NewScript, Self::NewFolder];
    /// The bar, after its menu New.
    pub(crate) const BAR: [Self; 4] = [Self::Import, Self::Paste, Self::KeepFile, Self::FromSelection];
    /// The starts of an empty project.
    pub(crate) const STARTS: [Self; 4] = [Self::Import, Self::KeepFile, Self::FromSelection, Self::Example];
    /// What the Inspector's place offers for the entry picked.
    pub(crate) const ENTRY: [Self; 8] = [
        Self::Open,
        Self::Rename,
        Self::Note,
        Self::Step,
        Self::TakeOut,
        Self::OpenOutside,
        Self::KeepOnPc,
        Self::Remove,
    ];

    /// The label of its control in the bar, in a menu and at an entry.
    pub(crate) const fn label(self) -> &'static str {
        self.words().label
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
        self.words().help
    }

    /// Its icon in the bar and among the starts.
    pub(crate) const fn icon(self) -> &'static str {
        self.words().icon
    }

    /// All that is said about it.
    const fn words(self) -> &'static Words {
        &WORDS[self as usize]
    }

    /// Why it is off for `entry`, the one picked; an action that needs none asks [Self::off].
    pub(crate) fn off_for(self, entry: Option<&EntryInfoOwned>) -> Option<&'static str> {
        let Some(entry) = entry else {
            return Some("Pick an entry in the list first");
        };
        if self == Self::Open {
            return match (&entry.kind, &entry.state) {
                (EntryKindOwned::Script { .. } | EntryKindOwned::Setting, _) => None,
                (_, EntryStateOwned::Damaged { .. }) => Some("It is damaged and does not read. An older version may be whole"),
                (EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } | EntryKindOwned::File { .. }, _) => None,
                _ => Some("Not built yet: this version only lists such an entry"),
            };
        }
        if self == Self::Step {
            return match (&entry.kind, &entry.state) {
                (EntryKindOwned::Table { .. }, EntryStateOwned::Damaged { .. }) => Some("It is damaged and does not read"),
                (EntryKindOwned::Table { .. }, _) => None,
                _ => Some("A step runs on a table, and this entry is none"),
            };
        }
        let own = match (self, &entry.kind) {
            (Self::Rename | Self::Note | Self::Remove, EntryKindOwned::Script { .. }) => {
                Some("A script is changed in its own tile: open it")
            }
            (Self::Rename, EntryKindOwned::Setting) => Some("Its name is the setting: open it to change its value"),
            (Self::Note, EntryKindOwned::Setting) => Some("A setting has no note. New, then Note, writes a note of its own"),
            (Self::Rename | Self::Note | Self::Remove, EntryKindOwned::Unknown(_)) => {
                Some("Not built yet: this version only lists such an entry")
            }
            (Self::Note, EntryKindOwned::File { .. }) => Some("Only a table or a grid has one: New, then Note, writes a note of its own"),
            _ => None,
        };
        own.or(self.words().off)
    }

    /// Why it is off now, for an action that needs no entry.
    pub(crate) fn off(self) -> Option<&'static str> {
        self.words().off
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
            &[Act::SetSetting, Act::Attach, Act::SearchFiles, Act::BringInOld],
        ];
        for act in all.into_iter().flatten() {
            assert!(!act.help().is_empty(), "{act:?}");
            if let Some(why) = act.off() {
                assert!(why.contains(' ') && !why.contains("DATA-") && !why.contains("data."), "{act:?}: {why}");
            }
        }
    }
}
