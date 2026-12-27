//! What an edit of the project did, in words a person knows it by (DATA-12): `remove efficiency-85C`.
//!
//! It is told from the entry alone, without its older versions, so it is cheap enough for a frame.

use eventfull_core::{CallOwned, EntryRef, ItemEditOwned, PathEditOwned, PathRoot, UserItemOwned, is_clip, is_comment, type_ref_owned};
use eventfull_store::Store;
use std::collections::BTreeSet;
use sw_data_api::WallTime;
use ww_si::Nanos;

/// Most undos and reverts followed to the edit they lead to.
const FOLLOWED_MAX: usize = 32;

/// An edit of the project, as a person knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditTold {
    /// What it did, as an order: `remove efficiency-85C`. It may hold names from outside, so it is not safe to show as it is.
    pub did: String,
    /// When; `None` for an entry the project does not hold any more.
    pub at: Option<WallTime>,
    /// The name of whoever made it; `None` when the project does not know it.
    pub by: Option<String>,
}

/// What the entry `at` of `store` did, when, and whose it is.
pub fn told(store: &Store, at: EntryRef) -> EditTold {
    let project = store.project();
    EditTold {
        did: did(store, at),
        at: project.wall_of(at).map(|wall| WallTime::new(Nanos::new(wall.0))),
        by: project.actor_of(at).and_then(|actor| store.actor_name(actor)),
    }
}

/// What the entry `at` did, or the edit that it took or brought back.
fn did(store: &Store, at: EntryRef) -> String {
    let mut at = at;
    let mut is_back = false;
    for _ in 0..FOLLOWED_MAX {
        let of = match store.project().call_of(at) {
            Some(CallOwned::Undo(undo)) => undo.of,
            Some(CallOwned::Redo(redo)) => redo.of,
            Some(CallOwned::Revert(revert)) => revert.of,
            Some(call) if is_back => return format!("take back: {}", of_call(&call)),
            Some(call) => return of_call(&call),
            None => break,
        };
        is_back = true;
        at = of;
    }
    "an earlier change".to_owned()
}

fn of_call(call: &CallOwned) -> String {
    match call {
        CallOwned::EditPaths(paths) => of_paths(&paths.edits),
        CallOwned::PutItem(item) => format!("write {}", of_item(item)),
        CallOwned::PutItems(put) => match &put.items[..] {
            // the first is what was put, and the rest lies under it
            [first, ..] => format!("add {}", of_item(&first.item)),
            [] => "change nothing".to_owned(),
        },
        CallOwned::EditItems(edits) => of_items(&edits.edits),
        CallOwned::DeleteItem(_) => "remove a note".to_owned(),
        CallOwned::Put(_) => "show a run".to_owned(),
        CallOwned::Withdraw(_) => "hide a run".to_owned(),
        CallOwned::Cut(_) => "cut a stretch".to_owned(),
        CallOwned::Keep(_) => "bring back a part of a cut".to_owned(),
        CallOwned::DeleteRun(_) => "remove a run".to_owned(),
        CallOwned::RestoreRun(_) => "bring back a run".to_owned(),
        CallOwned::Attach(_) | CallOwned::Relink(_) => "attach a file".to_owned(),
        CallOwned::Detach(_) => "detach a file".to_owned(),
        CallOwned::Reference(_) => "attach a project".to_owned(),
        CallOwned::Dereference(_) => "detach a project".to_owned(),
        CallOwned::PutMapSegment(_) | CallOwned::DropMapSegment(_) => "align two clocks".to_owned(),
        _ => "change the timeline".to_owned(),
    }
}

/// `edits`, all of one entry: the one thing it did, or how many.
fn of_paths(edits: &[PathEditOwned]) -> String {
    // the old place of what moved is removed in the same entry, and says nothing of its own
    let moved: BTreeSet<&str> = edits.iter().filter_map(moved_from).collect();
    let is_told = |edit: &&PathEditOwned| !matches!(edit, PathEditOwned::Remove(removed) if moved.contains(removed.path.as_str()));
    let told: Vec<&PathEditOwned> = edits.iter().filter(is_told).collect();
    match told[..] {
        [] => "change nothing".to_owned(),
        [one] => of_path(one),
        _ => {
            let verb = if told.iter().all(|edit| matches!(edit, PathEditOwned::Remove(_))) {
                "remove"
            } else if told.iter().all(|edit| moved_from(edit).is_some()) {
                "move"
            } else {
                "write"
            };
            format!("{verb} {} entries", told.len())
        }
    }
}

/// Where what `edit` puts lay before, if it moves something.
fn moved_from(edit: &PathEditOwned) -> Option<&str> {
    match edit {
        PathEditOwned::Put(put) => put.moved_from.as_deref(),
        PathEditOwned::Remove(_) | PathEditOwned::Unknown(_) => None,
    }
}

fn of_path(edit: &PathEditOwned) -> String {
    match edit {
        PathEditOwned::Put(put) => match &put.moved_from {
            Some(from) if folder(from) == folder(&put.path) => format!("rename {} to {}", name(from), name(&put.path)),
            Some(_) => format!("move {} to {}", name(&put.path), folder(&put.path)),
            None if is_setting(&put.path) => format!("set {}", name(&put.path)),
            None if sw_recipes::is_recipe(&put.value) => format!("write the recipe {}", name(&put.path)),
            None => format!("write {}", name(&put.path)),
        },
        PathEditOwned::Remove(removed) => format!("remove {}", name(&removed.path)),
        PathEditOwned::Unknown(_) => "make a change of a later version".to_owned(),
    }
}

fn is_setting(path: &str) -> bool {
    PathRoot::of(path).is_ok_and(|root| root == PathRoot::Settings)
}

/// The last part of `path`: the name of what lies there.
fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// `path` without its name.
fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn of_items(edits: &[ItemEditOwned]) -> String {
    let put = edits.iter().find_map(|edit| match edit {
        ItemEditOwned::Put(item) => Some(item),
        ItemEditOwned::Delete(_) | ItemEditOwned::Unknown(_) => None,
    });
    match (put, edits.len()) {
        // what a delete took away is not in its entry
        (None, 0..=1) => "remove a note".to_owned(),
        (None, count) => format!("remove {count} notes"),
        (Some(item), 1) => format!("change {}", of_item(item)),
        (Some(_), count) => format!("change {count} notes"),
    }
}

/// What an item is, by its type alone.
fn of_item(item: &UserItemOwned) -> &'static str {
    let ty = &item.payload.ty;
    let is_marker = || {
        let marker = type_ref_owned("Marker");
        ty.path == marker.path && ty.krate.crate_id == marker.krate.crate_id
    };
    if is_comment(ty) {
        "a comment"
    } else if is_clip(ty) {
        "a clip"
    } else if ty.path == sw_items::project_script::PROJECT_SCRIPT_PATH {
        "a script"
    } else if ty.path == sw_items::track_look::TRACK_LOOK_PATH {
        "the look of a track"
    } else if is_marker() {
        "a marker"
    } else {
        "an item of the timeline"
    }
}

#[cfg(test)]
mod tests {
    use super::{of_item, of_items, of_paths};
    use eventfull_core::{
        DeleteItem, EntryRef, ItemEditOwned, PathEditOwned, ProjectId, ProjectRef, RemovePathOwned, TypedItemOwned, UserItemOwned,
    };

    fn removed(path: &str) -> PathEditOwned {
        PathEditOwned::Remove(RemovePathOwned { path: path.to_owned() })
    }

    #[test]
    fn a_choice_of_a_look_is_named() {
        let id = EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 7 });
        let ty = sw_items::type_ref_owned(sw_items::track_look::TRACK_LOOK_PATH);
        let item = UserItemOwned {
            id,
            anchors: Vec::new(),
            parent: None,
            payload: TypedItemOwned { ty, value: Vec::new() },
            based_on: None,
            attachments: Vec::new(),
        };
        assert_eq!(of_item(&item), "the look of a track");
    }

    #[test]
    fn one_change_has_its_name_and_several_have_their_number() {
        assert_eq!(of_paths(&[removed("data/bench/efficiency-85C")]), "remove efficiency-85C");
        assert_eq!(of_paths(&[removed("data/a"), removed("files/b.pdf")]), "remove 2 entries");
        assert_eq!(of_paths(&[]), "change nothing");
        let id = EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 7 });
        let gone = || ItemEditOwned::Delete(DeleteItem { id });
        assert_eq!(of_items(&[gone()]), "remove a note");
        assert_eq!(of_items(&[gone(), gone()]), "remove 2 notes");
    }
}
