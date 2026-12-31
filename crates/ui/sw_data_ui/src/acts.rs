//! What the page offers to do, in words, and why an action is off.
//!
//! [WORDS] says it all in one place, also why an action whose part is still missing is off.

use crate::finder::Place;
use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryStateOwned, RECIPE_SERIES_MAX};
use sw_api::sw_items::recipe::RECIPE_INPUTS_MAX;
use sw_data::outside;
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
    /// The place shown, no longer attached.
    Detach,
    /// The text inside the files.
    SearchFiles,
    /// The entry in a tile.
    Open,
    /// A step on the entry.
    Step,
    /// A recipe on each of the entries.
    EachRecipe,
    /// The export window on the table.
    Export,
    /// The entry as a file outside the project.
    TakeOut,
    /// The entry in the program the PC opens it with.
    OpenOutside,
    /// A copy for every project of this PC.
    KeepOnPc,
    /// A copy in the project of an entry of another place.
    TakeIn,
    /// The entry gone from the project.
    Remove,
    /// Another name or folder for the entry.
    Rename,
    /// The note of the entry.
    Note,
    /// What an older version kept, to where it holds.
    BringInOld,
    /// What is known of the entry, in the Inspector or in its place at the page.
    Details,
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

/// Why nothing is done with an entry of a kind that this version does not know.
const ONLY_LISTED: &str = "Not built yet: this version only lists such an entry";
/// Why an entry that is no file stays in the project.
const ONLY_FILES_LEAVE: &str = "Not built yet: in this version only a file leaves the project so";

/// Why no step runs on more tables than a result can name.
const TOO_MANY: &str = "A step takes 16 tables at most here. Pick fewer";
const _: () = assert!(RECIPE_INPUTS_MAX == 16, "the text above says how many");
/// Why no recipe runs on more tables than one call takes.
const TOO_MANY_FOR_EACH: &str = "A recipe runs on 256 tables at most in one go. Pick fewer";
const _: () = assert!(RECIPE_SERIES_MAX == 256, "the text above says how many");

/// The words of every action, in the order of [Act].
// TODO(DATA-1): an action's `off` becomes `None` once its part is built.
const WORDS: [Words; 26] = [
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
        off: None,
    },
    Words {
        act: Act::KeepFile,
        label: "Keep a file",
        icon: ph::FILE_PLUS,
        help: "Takes a photo, a PDF or any other file in as it is, byte for byte",
        off: None,
    },
    Words {
        act: Act::FromSelection,
        label: "From selection",
        icon: ph::SELECTION_PLUS,
        help: "Shows the timeline: right-click a selected span there to make a table of it",
        off: None,
    },
    Words {
        act: Act::Example,
        label: "Put in example data",
        icon: ph::SPARKLE,
        help: "Two small tables to look around in. A script makes them, which stays under Scripts",
        off: None,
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
        off: None,
    },
    Words {
        act: Act::Detach,
        label: "Let go",
        icon: ph::X,
        help: "Takes this place off the list; what lies there stays as it is",
        off: None,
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
        help: "Tries a step on the tables picked, such as a fit, or one curve out of several scans, and keeps its result beside them",
        off: None,
    },
    Words {
        act: Act::EachRecipe,
        label: "Run a recipe on each",
        icon: ph::PLUS,
        help: "Runs a recipe on each table picked, by itself, and makes one table with a row for each: its bands with their errors",
        off: None,
    },
    Words {
        act: Act::Export,
        label: "Export…",
        icon: ph::PLUS,
        help: "Writes the table, what was found in it, or a picture of its plot to a file: CSV, Excel, JSON and more",
        off: None,
    },
    Words {
        act: Act::TakeOut,
        label: "Take out",
        icon: ph::PLUS,
        help: "Writes the entry to a file outside the project",
        off: None,
    },
    Words {
        act: Act::OpenOutside,
        label: "Open outside",
        icon: ph::PLUS,
        help: "Opens a copy in the program this PC has for such a file. What is changed there does not come back",
        off: None,
    },
    Words {
        act: Act::KeepOnPc,
        label: "Keep on this PC",
        icon: ph::PLUS,
        help: "Copies the entry to this PC, for every project",
        off: None,
    },
    Words {
        act: Act::TakeIn,
        label: "Put into the project",
        icon: ph::PLUS,
        help: "Copies the entry from here into the project, under the same name; undo takes it out again",
        off: None,
    },
    Words {
        act: Act::Remove,
        label: "Remove",
        icon: ph::PLUS,
        help: "Takes the entry out of the project, and undo brings it back; one of this PC goes for good, after a question",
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
    Words {
        act: Act::Details,
        label: "Show the details",
        icon: ph::PLUS,
        help: "Shows where the entry came from, its versions and its note, and puts the keyboard there",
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

/// Whether `entry` of this PC is a saved list of I2C transactions.
fn is_i2c_list(entry: &EntryInfoOwned) -> bool {
    const LISTS: &str = "files/i2c/";
    entry.path.0.get(..LISTS.len()).is_some_and(|start| start.eq_ignore_ascii_case(LISTS))
}

impl Act {
    /// The kinds of the menu New.
    pub(crate) const NEW: [Self; 4] = [Self::NewTable, Self::NewNote, Self::NewScript, Self::NewFolder];
    /// The bar, after its menu New.
    pub(crate) const BAR: [Self; 4] = [Self::Import, Self::Paste, Self::KeepFile, Self::FromSelection];
    /// The starts of an empty project.
    pub(crate) const STARTS: [Self; 4] = [Self::Import, Self::KeepFile, Self::FromSelection, Self::Example];
    /// What the Inspector and the menu of a line offer for the entry picked.
    pub(crate) const ENTRY: [Self; 11] = [
        Self::Open,
        Self::Rename,
        Self::Note,
        Self::Step,
        Self::EachRecipe,
        Self::Export,
        Self::TakeOut,
        Self::OpenOutside,
        Self::KeepOnPc,
        Self::TakeIn,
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

    /// Why it is off for `entries`, all those picked in `place`: several go into a step together or have a
    /// recipe run on each, and nothing else takes them.
    pub(crate) fn off_for_all(self, entries: &[&EntryInfoOwned], place: &Place) -> Option<&'static str> {
        if self == Self::Details && !entries.is_empty() {
            return None;
        }
        match entries {
            [] => self.off_for(None, place),
            [entry] => self.off_for(Some(entry), place),
            _ if !matches!(self, Self::Step | Self::EachRecipe) => {
                Some("Several entries are picked, and this is done to one at a time: click one first")
            }
            several if self == Self::Step && several.len() > RECIPE_INPUTS_MAX => Some(TOO_MANY),
            several if several.len() > RECIPE_SERIES_MAX => Some(TOO_MANY_FOR_EACH),
            several => several.iter().find_map(|entry| self.off_for(Some(entry), place)),
        }
    }

    /// Why it is off for `entry`, the one picked in `place`; an action that needs none asks [Self::off].
    pub(crate) fn off_for(self, entry: Option<&EntryInfoOwned>, place: &Place) -> Option<&'static str> {
        let Some(entry) = entry else {
            return Some("Pick an entry in the list first");
        };
        if *place != Place::Project {
            return self.off_outside(entry, place);
        }
        if self == Self::Open {
            return off_to_open(entry);
        }
        if self == Self::Step {
            return off_to_run(entry, "A step runs on a table, and this entry is none");
        }
        if self == Self::EachRecipe {
            return off_to_run(entry, "A recipe runs on tables, and this entry is none");
        }
        if self == Self::Export {
            return off_to_export(entry).or(self.off());
        }
        self.off_here(&entry.kind).or(self.off()).or_else(|| self.off_for_program(entry))
    }

    /// Why it is off for an entry of the project of this `kind`, but for opening it.
    fn off_here(self, kind: &EntryKindOwned) -> Option<&'static str> {
        if self == Self::TakeIn {
            return Some("It is in the project already");
        }
        match kind {
            EntryKindOwned::Script { is_old, .. } => self.off_for_script(*is_old),
            EntryKindOwned::Setting => self.off_for_setting(),
            EntryKindOwned::File { .. } if self == Self::Note => {
                Some("Only a table or a grid has one: New, then Note, writes a note of its own")
            }
            EntryKindOwned::File { .. } => None,
            EntryKindOwned::Unknown(_) if matches!(self, Self::Rename | Self::Note | Self::Remove | Self::KeepOnPc) => Some(ONLY_LISTED),
            EntryKindOwned::Table { .. } if self == Self::TakeOut => {
                Some("Only a file goes out as it is: Export… writes a table to a file")
            }
            _ if matches!(self, Self::TakeOut | Self::OpenOutside) => Some(ONLY_FILES_LEAVE),
            _ => None,
        }
    }

    /// Why a file of the project is not handed to another program: what may hold a program, a script or a shortcut never is.
    fn off_for_program(self, entry: &EntryInfoOwned) -> Option<&'static str> {
        let EntryKindOwned::File { media_type } = &entry.kind else {
            return None;
        };
        let path = entry.path.0.as_str();
        let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
        let is_opened = self == Self::OpenOutside;
        is_opened.then(|| outside::why_not(name, media_type.as_str(), entry.size)).flatten()
    }

    const fn off_for_script(self, is_old: bool) -> Option<&'static str> {
        match self {
            Self::Rename | Self::Note | Self::Remove | Self::KeepOnPc if is_old => {
                Some("It is from an older version: press Bring them in, above the list, first")
            }
            Self::Note => Some("A script has no note: it says all in its own text"),
            Self::OpenOutside => Some("Another program could run it: open it in its tile"),
            Self::TakeOut => Some(ONLY_FILES_LEAVE),
            _ => None,
        }
    }

    const fn off_for_setting(self) -> Option<&'static str> {
        match self {
            Self::Rename => Some("Its name is the setting: open it to change its value"),
            Self::Note => Some("A setting has no note. New, then Note, writes a note of its own"),
            Self::KeepOnPc => Some("A setting holds for one project"),
            Self::TakeOut | Self::OpenOutside => Some(ONLY_FILES_LEAVE),
            _ => None,
        }
    }

    /// Why it is off for `entry` of `place`, another than the project.
    fn off_outside(self, entry: &EntryInfoOwned, place: &Place) -> Option<&'static str> {
        match (self, place) {
            (Self::TakeIn, _) => matches!(entry.state, EntryStateOwned::Damaged { .. }).then_some("It is damaged and does not read"),
            (Self::Open, _) => off_to_open_outside(entry),
            (Self::KeepOnPc, Place::Pc) => Some("This PC keeps it already"),
            (Self::Remove | Self::Rename, Place::Pc) => is_i2c_list(entry).then_some("The I2C panel keeps this list: change it there"),
            (Self::Note, Place::Pc) => Some("Not built yet: the note of what this PC keeps is written in the project it came from"),
            (Self::Remove | Self::Rename | Self::Note, _) => Some("What is attached is only read"),
            _ => Some("Put it into the project first"),
        }
    }

    /// Why it is off now, for an action that needs no entry.
    pub(crate) fn off(self) -> Option<&'static str> {
        self.words().off.or(self.off_on_web())
    }

    /// Why the web page has it off: a browser gives a page no folder and no program of this PC.
    const fn off_on_web(self) -> Option<&'static str> {
        match self {
            Self::Attach | Self::Detach | Self::KeepOnPc | Self::TakeOut | Self::OpenOutside if cfg!(target_arch = "wasm32") => {
                Some("A browser gives a page no folder of this PC. The app on this PC does it")
            }
            Self::FromSelection if cfg!(target_arch = "wasm32") => {
                Some("The timeline of a web page makes no tables. The app on this PC does it")
            }
            Self::Example if cfg!(target_arch = "wasm32") => {
                Some("A script makes it, and a web page runs none. The app on this PC does it")
            }
            Self::Export => crate::table::NO_EXPORT,
            Self::Paste if cfg!(target_arch = "wasm32") => Some("A browser gives a page the clipboard on Ctrl+V alone: press it here"),
            _ => None,
        }
    }

    /// Its button, labelled `label` with its icon before it.
    pub(crate) fn button(self, label: &str) -> ActionButton {
        ActionButton::icon(format!("{} {label}", self.icon()), label, self.help()).disabled_because(self.off())
    }
}

/// Why an entry of the project does not open.
const fn off_to_open(entry: &EntryInfoOwned) -> Option<&'static str> {
    match (&entry.kind, &entry.state) {
        (EntryKindOwned::Script { .. } | EntryKindOwned::Setting, _) => None,
        (_, EntryStateOwned::Damaged { .. }) => Some("It is damaged and does not read. An older version may be whole"),
        (EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } | EntryKindOwned::File { .. } | EntryKindOwned::Recipe { .. }, _) => {
            None
        }
        _ => Some(ONLY_LISTED),
    }
}

/// Why nothing runs on an entry of the project: `no_table` where it is none.
const fn off_to_run(entry: &EntryInfoOwned, no_table: &'static str) -> Option<&'static str> {
    match (&entry.kind, &entry.state) {
        (EntryKindOwned::Table { .. }, EntryStateOwned::Damaged { .. }) => Some("It is damaged and does not read"),
        (EntryKindOwned::Table { .. }, _) => None,
        _ => Some(no_table),
    }
}

/// Why an entry of the project is not exported.
const fn off_to_export(entry: &EntryInfoOwned) -> Option<&'static str> {
    match (&entry.kind, &entry.state) {
        (EntryKindOwned::Table { .. }, EntryStateOwned::Damaged { .. }) => Some("It is damaged and does not read"),
        (EntryKindOwned::Table { .. }, _) => None,
        (EntryKindOwned::File { .. }, _) => Some("A file goes out as it is, with Take out"),
        _ => Some("The export window takes a table, and this entry is none"),
    }
}

/// Why an entry of another place does not open.
const fn off_to_open_outside(entry: &EntryInfoOwned) -> Option<&'static str> {
    match (&entry.kind, &entry.state) {
        (_, EntryStateOwned::Damaged { .. }) => Some("It is damaged and does not read"),
        (EntryKindOwned::Recipe { .. } | EntryKindOwned::Unknown(_), _) => Some(ONLY_LISTED),
        (EntryKindOwned::Setting, _) => Some("A setting is shown for the project in front alone"),
        _ => None,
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
            &[
                Act::SetSetting,
                Act::Attach,
                Act::Detach,
                Act::SearchFiles,
                Act::BringInOld,
                Act::Details,
            ],
        ];
        for act in all.into_iter().flatten() {
            assert!(!act.help().is_empty(), "{act:?}");
            if let Some(why) = act.off() {
                assert!(why.contains(' ') && !why.contains("DATA-") && !why.contains("data."), "{act:?}: {why}");
            }
        }
    }
}
