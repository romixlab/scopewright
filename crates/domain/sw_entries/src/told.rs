//! What an edit of the project did, in words a person knows it by (DATA-12): `remove efficiency-85C`.
//!
//! It is told from the entry alone, without its older versions, so it is cheap enough for a frame.

use eventfull_core::{
    CallOwned, EntryRef, ItemEditOwned, PathEditOwned, PathRoot, ShowPutsOwned, UserItemOwned, is_clip, is_comment, type_ref_owned,
};
use eventfull_store::Store;
use std::collections::BTreeSet;
use sw_data_api::WallTime;
use sw_items::script::MADE_DIMENSION;
use sw_session_clock::FILE_SEGMENT_FROM;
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
            Some(call) if is_back => return format!("take back: {}", of_entry(store, &call)),
            Some(call) => return of_entry(store, &call),
            None => break,
        };
        is_back = true;
        at = of;
    }
    "an earlier change".to_owned()
}

fn of_entry(store: &Store, call: &CallOwned) -> String {
    match call {
        CallOwned::ShowPuts(puts) if shows_made(store, puts) => "add tracks".to_owned(),
        call => of_call(call),
    }
}

/// Whether `puts` show tracks that a script or an agent made, not a file.
fn shows_made(store: &Store, puts: &ShowPutsOwned) -> bool {
    let described = puts.show.first().and_then(|put| store.described(put.run).ok());
    described.is_some_and(|run| {
        run.tracks
            .values()
            .any(|def| def.dimensions.iter().any(|dimension| dimension.name == MADE_DIMENSION))
    })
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
        other => of_attached(other).or_else(|| of_run(other)).unwrap_or_else(|| of_timeline(other)).to_owned(),
    }
}

/// What `call` did to the files and projects attached; `None` for one on anything else.
fn of_attached(call: &CallOwned) -> Option<&'static str> {
    match call {
        CallOwned::Attach(_) | CallOwned::Relink(_) => Some("attach a file"),
        CallOwned::Detach(_) => Some("detach a file"),
        CallOwned::Reference(_) => Some("attach a project"),
        CallOwned::Dereference(_) => Some("detach a project"),
        _ => None,
    }
}

/// What `call` did to a run as a whole; `None` for one on anything else.
fn of_run(call: &CallOwned) -> Option<&'static str> {
    match call {
        CallOwned::Put(_) => Some("show a run"),
        CallOwned::Withdraw(_) => Some("hide a run"),
        CallOwned::DeleteRun(_) => Some("remove a run"),
        CallOwned::RestoreRun(_) => Some("bring back a run"),
        _ => None,
    }
}

/// What `call` did to the stretches, files and clocks of the timeline.
fn of_timeline(call: &CallOwned) -> &'static str {
    match call {
        CallOwned::Cut(_) => "cut a stretch",
        CallOwned::Keep(_) => "bring back a part of a cut",
        CallOwned::ShowPuts(puts) => of_shown(puts),
        CallOwned::KeptStretch(_) => "keep a stretch of a recording",
        CallOwned::HoldKept(hold) => of_hold(hold.held),
        CallOwned::PutMapSegment(put) if put.segment.a0() == FILE_SEGMENT_FROM => "move a file",
        CallOwned::PutMapSegment(_) | CallOwned::DropMapSegment(_) => "align two clocks",
        CallOwned::Compact(_) | CallOwned::Prune(_) | CallOwned::PruneTrack(_) => "delete removed data for good",
        _ => "change the timeline",
    }
}

/// What a change of a kept stretch did, which `is_held` after it.
fn of_hold(is_held: bool) -> &'static str {
    if is_held {
        "hold a kept stretch again"
    } else {
        "let a kept stretch go"
    }
}

/// What `puts` did to the files on the timeline.
fn of_shown(puts: &ShowPutsOwned) -> &'static str {
    match (&puts.show[..], &puts.hide[..]) {
        ([_, ..], []) => "add a file to the timeline",
        // the runs of the lane were written anew for it
        ([_, ..], [_, ..]) => "add a file to a lane",
        ([], _) => "remove a file from the timeline",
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
            None if is_setting(&put.path) => format!("set {}", of_setting(&put.path)),
            None if sw_recipes::is_recipe(&put.value) => format!("write the recipe {}", name(&put.path)),
            None => format!("write {}", name(&put.path)),
        },
        PathEditOwned::Remove(removed) if is_setting(&removed.path) => format!("remove {}", of_setting(&removed.path)),
        PathEditOwned::Remove(removed) => format!("remove {}", name(&removed.path)),
        PathEditOwned::Unknown(_) => "make a change of a later version".to_owned(),
    }
}

fn is_setting(path: &str) -> bool {
    PathRoot::of(path).is_ok_and(|root| root == PathRoot::Settings)
}

/// What the setting at `path` is called: its key, or what it says of a track.
fn of_setting(path: &str) -> &str {
    let key = path.strip_prefix(sw_api_types::DataRoot::Settings.prefix()).unwrap_or(path);
    if folder(path) == eventfull_orientation::folder() {
        "the orientation of a track"
    } else if sw_data::track_settings::of_model(key).is_some() {
        "the model of a track"
    } else if sw_data::track_settings::of_band(key).is_some() {
        "the uncertainty band of a track"
    } else {
        name(path)
    }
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

/// What an item is by the path of its type, for the types that a path tells.
const BY_PATH: [(&str, &str); 8] = [
    (sw_items::project_script::PROJECT_SCRIPT_PATH, "a script"),
    (sw_items::track_look::TRACK_LOOK_PATH, "the look of a track"),
    (sw_items::row_name::ROW_NAME_PATH, "the name of a row"),
    (sw_items::field_view::FIELD_LANE_PATH, "a lane of fields"),
    (sw_items::field_view::FIELD_ON_AXIS_PATH, "the field of an axis"),
    (sw_items::track_filter::TRACK_FILTER_PATH, "the filter of a lane"),
    (sw_items::keep_rule::TRACK_KEEP_RULE_PATH, "the keep rule of a track"),
    (sw_items::attached_decoder::ATTACHED_DECODER_PATH, "an attached decoder"),
];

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
    } else if let Some((_, told)) = BY_PATH.iter().find(|(path, _)| ty.path == *path) {
        told
    } else if is_marker() {
        "a marker"
    } else {
        "an item of the timeline"
    }
}

#[cfg(test)]
mod tests {
    use super::{of_item, of_items, of_paths, of_timeline};
    use eventfull_core::{
        CallOwned, DeleteItem, EntryRef, FactRef, ItemEditOwned, PathEditOwned, ProjectId, ProjectRef, RemovePathOwned, RunId,
        ShowPutsOwned, TypedItemOwned, UserItemOwned,
    };

    fn removed(path: &str) -> PathEditOwned {
        PathEditOwned::Remove(RemovePathOwned { path: path.to_owned() })
    }

    #[test]
    fn a_choice_of_a_look_a_filter_a_row_and_fields_are_named() {
        let named = |path: &str| {
            let id = EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 7 });
            let item = UserItemOwned {
                id,
                anchors: Vec::new(),
                parent: None,
                payload: TypedItemOwned { ty: sw_items::type_ref_owned(path), value: Vec::new() },
                based_on: None,
                attachments: Vec::new(),
            };
            of_item(&item)
        };
        assert_eq!(named(sw_items::track_look::TRACK_LOOK_PATH), "the look of a track");
        assert_eq!(named(sw_items::track_filter::TRACK_FILTER_PATH), "the filter of a lane");
        assert_eq!(named(sw_items::keep_rule::TRACK_KEEP_RULE_PATH), "the keep rule of a track");
        assert_eq!(named(sw_items::row_name::ROW_NAME_PATH), "the name of a row");
        assert_eq!(named(sw_items::field_view::FIELD_LANE_PATH), "a lane of fields");
        assert_eq!(named(sw_items::field_view::FIELD_ON_AXIS_PATH), "the field of an axis");
        assert_eq!(named(sw_items::attached_decoder::ATTACHED_DECODER_PATH), "an attached decoder");
    }

    #[test]
    fn one_change_has_its_name_and_several_have_their_number() {
        assert_eq!(of_paths(&[removed("data/bench/efficiency-85C")]), "remove efficiency-85C");
        assert_eq!(of_paths(&[removed("data/a"), removed("files/b.pdf")]), "remove 2 entries");
        assert_eq!(of_paths(&[]), "change nothing");
        assert_eq!(of_paths(&[removed("settings/timeline.fold_lanes")]), "remove timeline.fold_lanes");
        let track = eventfull_orientation::path_of(eventfull_core::TrackId(1234));
        assert_eq!(of_paths(&[removed(&track)]), "remove the orientation of a track");
        let band = format!("settings/{}", sw_data::track_settings::band_key(eventfull_core::TrackId(1234)));
        assert_eq!(of_paths(&[removed(&band)]), "remove the uncertainty band of a track");
        let id = EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 7 });
        let gone = || ItemEditOwned::Delete(DeleteItem { id });
        assert_eq!(of_items(&[gone()]), "remove a note");
        assert_eq!(of_items(&[gone(), gone()]), "remove 2 notes");
    }
    #[test]
    fn a_file_that_came_or_went_is_named() {
        let put = |ordinal| FactRef { run: RunId { record: [1; 16], nonce: 3 }, ordinal };
        let puts = |show: &[u64], hide: &[u64]| {
            let refs = |ordinals: &[u64]| ordinals.iter().map(|ordinal| put(*ordinal)).collect();
            of_timeline(&CallOwned::ShowPuts(ShowPutsOwned {
                show: refs(show),
                hide: refs(hide),
                items: vec![],
                paths: vec![],
            }))
        };
        assert_eq!(puts(&[1], &[]), "add a file to the timeline");
        assert_eq!(puts(&[2, 3], &[1]), "add a file to a lane");
        assert_eq!(puts(&[], &[1]), "remove a file from the timeline");
    }

    #[test]
    fn a_kept_stretch_let_go_is_named() {
        let of = FactRef { run: RunId { record: [1; 16], nonce: 3 }, ordinal: 1 };
        let hold = |held| of_timeline(&CallOwned::HoldKept(eventfull_core::HoldKept { of, held }));
        assert_eq!((hold(false), hold(true)), ("let a kept stretch go", "hold a kept stretch again"));
    }
}
