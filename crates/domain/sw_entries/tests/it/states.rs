//! What an entry says of itself: its rows, its size, and whether it is whole, being written, ended early, stale or damaged.

use crate::made::{ANNE, Project, all, len};
use eventfull_core::{PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned, RemovePathOwned, TypedItemOwned};
use sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryQueryOwned, EntryStateOwned, KindFilter};
use sw_items::recipe::{RECIPE_PATH, RecipeOwned, RecipeStepOwned};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::Count;

fn rows(entry: &EntryInfoOwned) -> u64 {
    match entry.kind {
        EntryKindOwned::Table { rows, columns } => {
            assert_eq!(columns, Count::new(1));
            rows.get()
        }
        ref other => panic!("a table: {other:?}"),
    }
}

fn remove(project: &Project, at: &str) {
    let removed = PathEditOwned::Remove(RemovePathOwned { path: at.to_owned() });
    project.store.edit_paths(vec![removed]).expect("removed");
}

#[test]
fn a_table_is_listed_live_from_its_first_row_to_its_last() {
    let project = Project::new();
    assert!(project.found(&all()).is_empty());
    project.begin("data/gain", 2);
    let first = project.entry("data/gain");
    assert_eq!((rows(&first), &first.state), (2, &EntryStateOwned::Growing));
    project.add("data/gain", 3);
    assert_eq!(rows(&project.entry("data/gain")), 5);
    project.tables.finish(ANNE, "data/gain").expect("whole");
    let whole = project.entry("data/gain");
    assert_eq!((rows(&whole), &whole.state), (5, &EntryStateOwned::Whole));
    assert!(whole.size.get() > 0, "its rows take room");
    assert!(!whole.is_stale);
    remove(&project, "data/gain");
    assert!(project.found(&all()).is_empty());
}

#[test]
fn a_table_whose_writer_went_ended_early_with_the_rows_it_had() {
    let project = Project::new();
    project.begin("data/gain", 4);
    assert_eq!(project.entry("data/gain").state, EntryStateOwned::Growing);
    drop(project.tables.take_gone(|_| false));
    let left = project.entry("data/gain");
    assert_eq!((rows(&left), left.state), (4, EntryStateOwned::EndedEarly));
}

#[test]
fn a_table_is_stale_once_what_it_was_made_from_is_replaced_or_gone() {
    let project = Project::new();
    for source in ["data/replaced", "data/removed", "data/kept"] {
        project.whole(source, 2);
        project.whole_from(&format!("{source} mean"), 1, &[project.run(source)]);
        assert!(!project.entry(&format!("{source} mean")).is_stale);
    }
    project.whole("data/replaced", 3);
    remove(&project, "data/removed");
    let is_stale = |at| project.entry(at).is_stale;
    assert!(is_stale("data/replaced mean"));
    assert!(is_stale("data/removed mean"));
    assert!(!is_stale("data/kept mean"));
    assert!(!is_stale("data/replaced"), "the new table was made from nothing");
}

/// A description that does not read spoils its own line and no other.
#[test]
fn a_damaged_entry_is_listed_with_why_beside_the_others() {
    let project = Project::new();
    project.whole("data/good", 2);
    let mut value = project.store.path_value("data/good").expect("there");
    let PathContentOwned::Typed(item) = &mut value.content else {
        panic!("a description")
    };
    item.value.truncate(3);
    let put = PutPathOwned { path: "data/bad".to_owned(), value, moved_from: None };
    project.store.edit_paths(vec![PathEditOwned::Put(put)]).expect("put");
    assert_eq!(project.found(&all()), ["data/bad", "data/good"]);
    let EntryStateOwned::Damaged { why } = project.entry("data/bad").state else {
        panic!("damaged")
    };
    assert!(!why.is_empty());
    assert_eq!(project.entry("data/good").state, EntryStateOwned::Whole);
}

/// A recipe with one step, or the bytes `damaged` for one, at `at`.
fn put_recipe(project: &Project, at: &str, damaged: Option<Vec<u8>>) {
    let step = RecipeStepOwned {
        module: len("tech.vhrd.scopewright-steps"),
        step: len("baseline"),
        says_version: len(""),
        is_on: false,
        settings: len("{}"),
        inputs: MaxLen::default(),
    };
    let recipe = RecipeOwned {
        note: len("Raman of the wafer"),
        steps: MaxLen::new(vec![step]).expect("one"),
    };
    let value = damaged.unwrap_or_else(|| recipe.to_ww_bytes_owned().expect("short"));
    let item = TypedItemOwned { ty: sw_items::type_ref_owned(RECIPE_PATH), value };
    let value = PathValueOwned {
        content: PathContentOwned::Typed(item),
        runs: Vec::new(),
        blobs: Vec::new(),
    };
    let put = PutPathOwned { path: at.to_owned(), value, moved_from: None };
    project.store.edit_paths(vec![PathEditOwned::Put(put)]).expect("put");
}

/// The Edit menu and Undo name it so (DATA-12).
#[test]
fn a_change_of_a_recipe_is_told_as_one() {
    let project = Project::new();
    put_recipe(&project, "data/bench/clean", None);
    let page = sw_entries::versions(&project.store, "data/bench/clean", None).expect("a page");
    let told = sw_entries::told(&project.store, page.versions[0].version);
    assert_eq!(told.did, "write the recipe clean");
}

#[test]
fn a_recipe_is_listed_as_one_with_its_steps() {
    let project = Project::new();
    project.whole("data/gain", 2);
    put_recipe(&project, "data/clean", None);
    put_recipe(&project, "data/torn", Some(vec![0xff]));
    let of = |kind| EntryQueryOwned { kind: Some(kind), ..all() };
    assert_eq!(project.found(&of(KindFilter::Recipes)), ["data/clean", "data/torn"]);
    assert_eq!(project.found(&of(KindFilter::Datasets)), ["data/gain"]);
    assert_eq!(project.found(&EntryQueryOwned { text: Some(len("wafer")), ..all() }), ["data/clean"]);
    let clean = project.entry("data/clean");
    assert_eq!((clean.kind, clean.state), (EntryKindOwned::Recipe { steps: Count::new(1) }, EntryStateOwned::Whole));
    assert!(clean.size.get() > 0, "it takes room");
    let versions = sw_entries::versions(&project.store, "data/clean", None).expect("versions").versions;
    assert_eq!(versions[0].size, clean.size);
    let torn = project.entry("data/torn");
    assert_eq!(torn.kind, EntryKindOwned::Recipe { steps: Count::new(0) });
    assert!(matches!(torn.state, EntryStateOwned::Damaged { .. }), "{:?}", torn.state);
}
