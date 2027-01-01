//! Settings of a project.

use eventfull_core::{Actor, ActorId as StoreActor, PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned, TypedItemOwned};
use eventfull_store::{Store, StoreOptions};
use std::path::Path;
use sw_data::edit;
use sw_data::settings::{Stored, is_set, put, remove, values};
use sw_data_api::{DataError, EntryChangeOwned, PathError, SettingError, TableError};
use sw_items::project_setting::STORED_SETTING_MAX;

const FOLD: &str = "timeline.fold_lanes";

fn by(n: u64) -> Actor {
    Actor { id: StoreActor(n), session: 0 }
}

fn store(root: &Path) -> Store {
    Store::open(&root.join("p.wwt"), StoreOptions::deterministic()).expect("a project")
}

fn stored(key: &str, value: &str) -> Stored {
    Stored { key: key.to_owned(), value: Some(value.to_owned()) }
}

#[test]
fn a_setting_stays_with_the_project_and_is_undone_in_one_step() {
    let root = tempfile::tempdir().expect("scratch");
    let project = store(root.path());
    assert_eq!(values(&project), []);
    put(&project, by(1), (FOLD, None), "true").expect("set");
    put(&project, by(1), ("bursts.presets", None), "[]").expect("set");
    put(&project, by(1), (FOLD, None), "false").expect("set again");
    let all = [stored("bursts.presets", "[]"), stored(FOLD, "false")];
    assert_eq!(values(&project), all, "by key");
    drop(project);

    let project = store(root.path());
    assert_eq!(values(&project), all, "they come back with the file");
    project.undo_as(by(1)).expect("taken back");
    assert_eq!(values(&project), [stored("bursts.presets", "[]"), stored(FOLD, "true")]);
    project.redo_as(by(1)).expect("done again");
    assert_eq!(values(&project), all);
}

#[test]
fn a_setting_taken_out_is_gone_until_an_undo() {
    let root = tempfile::tempdir().expect("scratch");
    let project = store(root.path());
    let nothing = Err(DataError::Path { why: PathError::NothingThere });
    assert_eq!(remove(&project, by(1), (FOLD, None)), nothing);
    put(&project, by(1), (FOLD, None), "true").expect("set");
    assert!(is_set(&project, FOLD));
    remove(&project, by(1), (FOLD, None)).expect("taken out");
    assert!(!is_set(&project, FOLD));
    project.undo_as(by(1)).expect("taken back");
    assert_eq!(values(&project), [stored(FOLD, "true")]);
}

#[test]
fn what_is_no_value_of_a_setting_is_told_as_such() {
    let root = tempfile::tempdir().expect("scratch");
    let project = store(root.path());
    let item = TypedItemOwned { ty: sw_items::type_ref_owned("Tape"), value: vec![1, 2, 3] };
    let value = PathValueOwned {
        content: PathContentOwned::Typed(item),
        runs: Vec::new(),
        blobs: Vec::new(),
    };
    let edit = PathEditOwned::Put(PutPathOwned { path: format!("settings/{FOLD}"), value, moved_from: None });
    project.edit_paths_as(by(1), vec![edit]).expect("put by hand");
    assert_eq!(values(&project), [Stored { key: FOLD.to_owned(), value: None }]);
}

#[test]
fn how_a_track_says_an_orientation_is_no_setting_of_the_app() {
    let root = tempfile::tempdir().expect("scratch");
    let project = store(root.path());
    put(&project, by(1), (FOLD, None), "true").expect("set");
    put(&project, by(1), ("orientation/00000000000004d2", None), "1").expect("put for a track");
    assert_eq!(values(&project), [stored(FOLD, "true")], "its lane tells it");
    assert!(is_set(&project, "orientation/00000000000004d2"));
}

#[test]
fn a_value_that_does_not_fit_and_a_change_of_the_key_are_refused() {
    let root = tempfile::tempdir().expect("scratch");
    let project = store(root.path());
    let long = "1".repeat(STORED_SETTING_MAX + 1);
    assert_eq!(put(&project, by(1), (FOLD, None), &long), Err(DataError::Setting { why: SettingError::WrongValue }));
    put(&project, by(1), (FOLD, None), "true").expect("set");
    let moved = EntryChangeOwned {
        path: Some(sw_api_types::DataPathOwned(
            ww_api::prelude::MaxLen::new("settings/agents.write_anywhere".to_owned()).expect("short"),
        )),
        note: None,
        conditions: None,
        limits: None,
    };
    let refused = edit::set(&project, by(1), ("settings/timeline.fold_lanes", None), &moved);
    assert_eq!(refused, Err(DataError::Table { why: TableError::OtherKind }), "a key is no name to change");
    assert_eq!(values(&project), [stored(FOLD, "true")]);
}
