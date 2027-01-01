//! What a query finds, its order, and its pages.

use crate::made::{Project, all, len, path, paths};
use eventfull_core::{Actor, ActorId as StoreActor, TrackId};
use eventfull_orientation::{FormOwned, OrientationOwned, SourceOwned, TrackOrientationsOwned};
use sw_api_types::ActorId;
use sw_data_api::{
    DataError, ENTRIES_PAGE_MAX, EntryInfoOwned, EntryKindOwned, EntryQueryOwned, EntrySort, EntryStateOwned, KindFilter, PathError,
    WallTime,
};
use sw_entries::page_of;
use sw_script_api::{ScriptId, ScriptRevision, ScriptUse};
use ww_si::{Bytes, Nanos};

fn with_text(text: &str) -> EntryQueryOwned {
    EntryQueryOwned { text: Some(len(text)), ..all() }
}

fn sorted(sort: EntrySort) -> EntryQueryOwned {
    EntryQueryOwned { sort, ..all() }
}

fn script(at: &str, size: u64) -> EntryInfoOwned {
    EntryInfoOwned {
        path: path(at),
        kind: EntryKindOwned::Script {
            script: ScriptId(1),
            used_as: ScriptUse::Program,
            revision: ScriptRevision(1),
            is_old: false,
        },
        size: Bytes::new(size),
        state: EntryStateOwned::Whole,
        is_stale: false,
        is_from_outside: Some(false),
        by: ActorId(1),
        by_name: None,
        changed: WallTime::new(Nanos::new(0)),
    }
}

#[test]
fn a_search_finds_a_table_by_all_it_says() {
    let project = Project::new();
    project.told("data/Bench/first", "Rev C", "after the repair");
    project.told("data/second", "rev d", "");
    for text in ["bench", "rev c", "board = rev c", "REPAIR"] {
        assert_eq!(project.found(&with_text(text)), ["data/Bench/first"], "{text}");
    }
    for text in ["gain", "db", ""] {
        assert_eq!(project.found(&with_text(text)).len(), 2, "{text}");
    }
    assert!(project.found(&with_text("nowhere")).is_empty());
}

#[test]
fn a_folder_and_a_kind_narrow_the_list() {
    let project = Project::new();
    for at in ["data/a/one", "data/a/b/two", "data/ab"] {
        project.whole(at, 1);
    }
    let under = EntryQueryOwned { under: Some(path("data/a")), ..all() };
    assert_eq!(project.found(&under), ["data/a/b/two", "data/a/one"]);
    let of = |kind| {
        let query = EntryQueryOwned { kind: Some(kind), ..all() };
        let page = project.entries.page(&project.store, &query, None, vec![script("scripts/mean", 10)]);
        paths(&page.expect("a page"))
    };
    assert_eq!(of(KindFilter::Scripts), ["scripts/mean"]);
    assert_eq!(of(KindFilter::Datasets).len(), 3);
    assert!(of(KindFilter::Pictures).is_empty());
}

#[test]
fn each_kind_finds_its_own_entries_and_no_others() {
    let project = Project::new();
    project.whole("data/sweep", 1);
    project.keep("files/setup.png", b"\x89PNG\r\n\x1a\n and the rest");
    project.keep("files/notes.md", b"# Notes");
    let of = |kind| project.found(&EntryQueryOwned { kind: Some(kind), ..all() });
    assert_eq!(of(KindFilter::Datasets), ["data/sweep"]);
    assert_eq!(of(KindFilter::Pictures), ["files/setup.png"]);
    assert_eq!(of(KindFilter::Files), ["files/notes.md"]);
    assert!(of(KindFilter::Settings).is_empty());

    project.set("timeline.fold_lanes", "true");
    assert_eq!(of(KindFilter::Settings), ["settings/timeline.fold_lanes"]);
    assert_eq!(of(KindFilter::Datasets), ["data/sweep"]);
    let entry = project.entry("settings/timeline.fold_lanes");
    assert_eq!((entry.kind, entry.size), (EntryKindOwned::Setting, Bytes::new(4)));
    assert_eq!(project.found(&with_text("fold_lanes")), ["settings/timeline.fold_lanes"]);
}

#[test]
fn how_a_track_says_an_orientation_is_a_setting_found_by_its_words() {
    let project = Project::new();
    let [w, x, y, z] = [0, 1, 2, 3].map(SourceOwned::channel);
    let orientation = TrackOrientationsOwned::one(OrientationOwned::of(FormOwned::Quaternion { w, x, y, z }));
    let edit = orientation.put(TrackId(1234), None).expect("a convention");
    let by = Actor { id: StoreActor(1), session: 0 };
    project.store.edit_paths_as(by, vec![edit]).expect("chosen on its lane");
    let at = eventfull_orientation::path_of(TrackId(1234));
    assert_eq!(project.entry(&at).kind, EntryKindOwned::Setting, "not damaged");
    assert_eq!(project.found(&with_text("body to world")), [at]);
}

#[test]
fn the_newest_and_the_largest_come_first_with_the_scripts_among_them() {
    let project = Project::new();
    project.whole("data/small", 1);
    project.whole("data/large", 900);
    project.whole("data/middle", 1);
    let of = |sort| {
        let page = project.entries.page(&project.store, &sorted(sort), None, vec![script("scripts/mean", u64::MAX)]);
        page.expect("a page").entries.into_inner()
    };
    let largest = of(EntrySort::Largest);
    assert_eq!(largest[0].path, path("scripts/mean"));
    assert_eq!(largest[1].path, path("data/large"));
    assert!(largest.is_sorted_by(|one, next| one.size >= next.size));
    let newest = of(EntrySort::Newest);
    assert!(newest.is_sorted_by(|one, next| one.changed >= next.changed));
    assert_eq!(newest[3].path, path("scripts/mean"));
}

#[test]
fn the_pages_of_every_order_hold_each_entry_once() {
    let project = Project::new();
    let count = ENTRIES_PAGE_MAX + 7;
    for n in 0..count {
        project.told(&format!("data/{n:03}"), "", "");
    }
    for sort in [EntrySort::Path, EntrySort::Newest, EntrySort::Largest] {
        let first = project.page(&sorted(sort), None).expect("a page");
        assert_eq!((first.entries.len(), first.left_out.get()), (ENTRIES_PAGE_MAX, 7));
        let after = first.next.as_ref().expect("more").0.to_string();
        let last = project.page(&sorted(sort), Some(&after)).expect("a page");
        assert_eq!((last.left_out.get(), &last.next), (0, &None));
        let mut both = [paths(&first), paths(&last)].concat();
        both.sort();
        both.dedup();
        assert_eq!(both.len(), count);
    }
    let gone = Err(DataError::Path { why: PathError::NothingThere });
    assert_eq!(project.page(&sorted(EntrySort::Newest), Some("data/gone")), gone);
    let by_path = project.page(&all(), Some("data/104x")).expect("the paths go on after one that is gone");
    assert_eq!(paths(&by_path), ["data/105", "data/106"]);
}

/// Another project has entries of its own, though the same session holds it.
#[test]
fn a_project_opened_in_its_place_lists_its_own_entries() {
    let (first, other) = (Project::new(), Project::new());
    first.whole("data/first", 1);
    other.whole("data/other", 1);
    let list = |of: &Project| paths(&first.entries.page(&of.store, &all(), None, Vec::new()).expect("a page"));
    assert_eq!(list(&first), ["data/first"]);
    assert_eq!(list(&other), ["data/other"]);
    assert_eq!(list(&first), ["data/first"]);
}

#[test]
fn entries_of_no_project_are_searched_sorted_and_paged() {
    let file = |at: &str, size| EntryInfoOwned {
        kind: EntryKindOwned::File { media_type: len("text/plain") },
        ..script(at, size)
    };
    let few = || vec![file("files/b.txt", 1), file("scripts/blink", 9), file("files/a.txt", 5)];
    let found = |query: &EntryQueryOwned, all| -> Vec<String> {
        let page = page_of(query, None, all).expect("a page");
        page.entries.iter().map(|entry| entry.path.0.as_str().to_owned()).collect()
    };
    assert_eq!(found(&all(), few()), ["files/a.txt", "files/b.txt", "scripts/blink"]);
    assert_eq!(found(&sorted(EntrySort::Largest), few()), ["scripts/blink", "files/a.txt", "files/b.txt"]);
    assert_eq!(found(&with_text("A.TXT"), few()), ["files/a.txt"]);
    // a script outside a project is told as a file, and is a script all the same
    let of_kind = |kind| EntryQueryOwned { kind: Some(kind), ..all() };
    assert_eq!(found(&of_kind(KindFilter::Scripts), few()), ["scripts/blink"]);
    assert_eq!(found(&of_kind(KindFilter::Files), few()), ["files/a.txt", "files/b.txt"]);

    let many = || (0..=ENTRIES_PAGE_MAX).map(|at| file(&format!("files/{at:05}"), 1)).collect::<Vec<_>>();
    let first = page_of(&all(), None, many()).expect("a page");
    assert_eq!(first.entries.len(), ENTRIES_PAGE_MAX);
    let next = first.next.as_ref().expect("one more");
    let second = page_of(&all(), Some(next), many()).expect("a page");
    assert_eq!((second.entries.len(), second.next), (1, None));
}
