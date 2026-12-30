//! What an undo takes back and steps over, in words (DATA-12). What an edit did comes with names from outside; the words here
//! are safe to show.

use crate::inspect::when;
use sw_api::sw_data_api::WallTime;
use sw_panels::{shown, shown_name};

/// Which way through the changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoWay {
    /// It takes back the last change.
    Undo,
    /// It does again the last change taken back.
    Redo,
}

impl UndoWay {
    /// Its name on a menu.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Undo => "Undo",
            Self::Redo => "Redo",
        }
    }

    /// Why it cannot be used while there is nothing for it, where `steps_over` says that some kinds are left alone.
    pub fn nothing(self, steps_over: bool) -> String {
        let none = match self {
            Self::Undo => "You have changed nothing in this project that can be undone",
            Self::Redo => "You have undone nothing since your last change that can be done again",
        };
        if steps_over {
            format!("{none}. Settings, Editing says which kinds of changes are stepped over")
        } else {
            none.to_owned()
        }
    }
}

/// An edit of the project, as the words name it.
#[derive(Debug, Clone, Copy)]
pub struct UndoEdit<'a> {
    /// What it did: `remove efficiency-85C`.
    pub did: &'a str,
    /// When, where that is known.
    pub at: Option<WallTime>,
    /// The name of whoever made it, where the project knows it.
    pub by: Option<&'a str>,
}

/// The entry of the menu: `Undo: remove efficiency-85C`.
pub fn undo_title(way: UndoWay, edit: UndoEdit<'_>) -> String {
    format!("{}: {}", way.title(), shown_name(edit.did))
}

/// The tooltip of that entry: when the change was made, and the newest of those stepped over with how many older ones.
pub fn undo_help<'a>(way: UndoWay, edit: UndoEdit<'_>, over: impl IntoIterator<Item = UndoEdit<'a>>, older: u64) -> String {
    let what = match way {
        UndoWay::Undo => "Takes back your last change",
        UndoWay::Redo => "Does again what you undid last",
    };
    let mut text = edit.at.map_or_else(|| format!("{what}."), |at| format!("{what}, made at {}.", when(at)));
    let mut is_first = true;
    for edit in over {
        if is_first {
            text.push_str("\nSteps over, as Settings, Editing says so or its file was deleted for good:");
            is_first = false;
        }
        text.push('\n');
        text.push_str(&shown_name(edit.did));
        if let Some(at) = edit.at {
            text.push_str(&format!(", {}", when(at)));
        }
    }
    if older > 0 {
        text.push_str(&format!("\nand {older} older changes"));
    }
    text
}

/// Why nothing was undone or done again: the later change `edit` of the same stands in the way.
pub fn undo_refused(way: UndoWay, edit: Option<UndoEdit<'_>>) -> String {
    let not = match way {
        UndoWay::Undo => "Not undone",
        UndoWay::Redo => "Not done again",
    };
    let Some(edit) = edit else {
        return format!("{not}: a later change of the same stands in the way");
    };
    let by = edit.by.map(|name| format!(" of {}", shown_name(name))).unwrap_or_default();
    let at = edit.at.map(|at| format!(" at {}", when(at))).unwrap_or_default();
    format!("{not}: \"{}\"{by} changed this{at}. Take that change back first", shown(edit.did))
}

#[cfg(test)]
mod tests {
    use super::{UndoEdit, UndoWay, undo_help, undo_refused, undo_title};
    use sw_api::sw_data_api::WallTime;
    use ww_si::Nanos;

    fn edit(did: &str) -> UndoEdit<'_> {
        UndoEdit {
            did,
            at: Some(WallTime::new(Nanos::new(43_380_000_000_000))),
            by: Some("Anna"),
        }
    }

    #[test]
    fn the_menu_names_the_change_and_what_is_stepped_over() {
        let remove = edit("remove efficiency-85C");
        assert_eq!(undo_title(UndoWay::Undo, remove), "Undo: remove efficiency-85C");
        assert_eq!(undo_title(UndoWay::Redo, remove), "Redo: remove efficiency-85C");
        let plain = undo_help(UndoWay::Undo, remove, [], 0);
        assert_eq!(plain, "Takes back your last change, made at 1970-01-01 12:03:00 UTC.");
        let over = undo_help(UndoWay::Undo, remove, [edit("set timeline.fold_lanes")], 3);
        assert!(over.contains("\nset timeline.fold_lanes, 1970-01-01 12:03:00 UTC\n"), "{over}");
        assert!(over.ends_with("and 3 older changes"), "{over}");
    }

    #[test]
    fn a_refusal_names_the_change_that_stands_in_the_way() {
        assert_eq!(
            undo_refused(UndoWay::Undo, Some(edit("set timeline.fold_lanes"))),
            "Not undone: \"set timeline.fold_lanes\" of Anna changed this at 1970-01-01 12:03:00 UTC. Take that change back first"
        );
        assert_eq!(undo_refused(UndoWay::Redo, None), "Not done again: a later change of the same stands in the way");
    }
}
