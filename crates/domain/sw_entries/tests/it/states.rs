//! What an entry says of itself: its rows, its size, and whether it is whole, being written, ended early, stale or damaged.

use crate::made::{ANNE, Project, all};
use eventfull_core::{PathContentOwned, PathEditOwned, PutPathOwned, RemovePathOwned};
use sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryStateOwned};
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
