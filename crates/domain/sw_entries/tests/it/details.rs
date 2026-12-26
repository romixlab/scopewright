//! One entry in full, its versions, and the way back to one.

use crate::made::{Project, path};
use eventfull_core::{Actor, ActorId, PathContentOwned, PathEditOwned, PutPathOwned, RemovePathOwned};
use eventfull_dataset::stored::{DatasetOwned, StoredLimitOwned};
use sw_data_api::{
    ConditionSaysOwned, DataError, EntryDetailOwned, EntryKindOwned, EntryStateOwned, OriginOwned, PathError, VersionInfoOwned,
    VersionWhatOwned,
};

const GAIN: &str = "data/gain";

fn detail(project: &Project) -> EntryDetailOwned {
    project.entries.describe(&project.store, &path(GAIN), None).expect("described")
}

fn versions(project: &Project, at: &str) -> Vec<VersionInfoOwned> {
    sw_entries::versions(&project.store, at, None).expect("versions").versions.into_inner()
}

/// What each version of the entry at `at` did, the newest first.
fn done(project: &Project, at: &str) -> Vec<VersionWhatOwned> {
    versions(project, at).into_iter().map(|version| version.what).collect()
}

/// Puts what is at `from` to `to` with what `change` made of its description.
fn put(project: &Project, (from, to): (&str, &str), change: impl FnOnce(&mut DatasetOwned)) {
    let mut value = project.store.path_value(from).expect("there");
    let PathContentOwned::Typed(item) = &value.content else {
        panic!("a description")
    };
    let mut said = DatasetOwned::from_item(item).expect("it reads");
    change(&mut said);
    value.content = PathContentOwned::Typed(said.to_item().expect("written"));
    let is_move = from != to;
    let moved_from = is_move.then(|| from.to_owned());
    let mut edits = vec![PathEditOwned::Put(PutPathOwned { path: to.to_owned(), value, moved_from })];
    if is_move {
        edits.push(PathEditOwned::Remove(RemovePathOwned { path: from.to_owned() }));
    }
    project.store.edit_paths(edits).expect("edited");
}

fn table(said: &mut DatasetOwned) -> &mut eventfull_dataset::stored::StoredTableOwned {
    match said {
        DatasetOwned::Table(table) => table,
        other => panic!("a table: {other:?}"),
    }
}

#[test]
fn a_table_tells_its_ranges_and_goes_on_as_it_grows() {
    let project = Project::new();
    project.begin(GAIN, 3);
    let first = detail(&project);
    assert_eq!(first.columns.len(), 1);
    let gain = &first.columns[0];
    assert_eq!((gain.column.name.0.as_str(), gain.column.unit.as_str()), ("gain", "dB"));
    assert_eq!((gain.least, gain.most, gain.missing.get()), (Some(0.0), Some(2.0), 0));
    project.add(GAIN, 6);
    let grown = detail(&project);
    assert_eq!((grown.columns[0].least, grown.columns[0].most), (Some(0.0), Some(5.0)));
    assert_eq!((grown.left_out.get(), grown.next), (0, None));
    assert_eq!(grown.origin, OriginOwned::Written);
}

#[test]
fn a_table_tells_its_conditions_its_note_and_what_lies_outside_a_limit() {
    let project = Project::new();
    project.told(GAIN, "B3", "warm");
    let told = detail(&project);
    assert_eq!(told.note.as_str(), "warm");
    assert_eq!(told.conditions.len(), 1);
    assert_eq!(told.conditions[0].name.as_str(), "board");
    assert!(matches!(&told.conditions[0].says, ConditionSaysOwned::Text(text) if text.as_str() == "B3"));

    project.whole(GAIN, 5);
    assert_eq!(detail(&project).outside.get(), 0);
    let bound = |lower, upper| {
        let limit = StoredLimitOwned { column: "gain".into(), lower, upper };
        put(&project, (GAIN, GAIN), |said| table(said).limits = vec![limit]);
        detail(&project).outside.get()
    };
    assert_eq!(bound(Some(1.0), Some(3.0)), 2, "0 and 4; a value at an end is inside");
    assert_eq!(bound(None, Some(0.5)), 4, "another limit is counted anew");
}

#[test]
fn a_stale_table_says_so_and_a_damaged_one_is_still_told() {
    let project = Project::new();
    project.whole("data/raw", 2);
    let raw = project.run("data/raw");
    project.whole_from(GAIN, 2, &[raw]);
    assert_eq!((detail(&project).sources.to_vec(), detail(&project).stale), (vec![raw], None));
    project.whole("data/raw", 3);
    assert!(detail(&project).stale.expect("stale").contains("1 of the 1"));

    let mut value = project.store.path_value(GAIN).expect("there");
    let PathContentOwned::Typed(item) = &mut value.content else {
        panic!("a description")
    };
    item.value = vec![0xff; 3];
    let edit = PathEditOwned::Put(PutPathOwned { path: GAIN.to_owned(), value, moved_from: None });
    project.store.edit_paths(vec![edit]).expect("edited");
    assert!(matches!(detail(&project).info.state, EntryStateOwned::Damaged { .. }));
}

#[test]
fn a_file_is_listed_with_its_kind_and_size_and_told_without_columns() {
    let project = Project::new();
    project.whole(GAIN, 1);
    assert_eq!(project.found(&crate::made::all()), [GAIN], "looked at before there is a file");
    let at = "files/bench/run.md";
    project.keep(at, b"# First run");
    assert_eq!(project.found(&crate::made::all()), [GAIN, at]);
    let kept = project.entry(at);
    let EntryKindOwned::File { media_type } = &kept.kind else {
        panic!("a file: {kept:?}")
    };
    assert_eq!((media_type.as_str(), kept.size.get()), ("text/markdown", 11));
    assert_eq!(kept.state, EntryStateOwned::Whole);
    let told = project.entries.describe(&project.store, &path(at), None).expect("described");
    assert_eq!((told.info, told.columns.len()), (kept, 0));
    assert_eq!(versions(&project, at)[0].size.get(), 11);
}

/// A project keeps no PC an entry was made on, so none is said to be from here.
#[test]
fn no_table_and_no_file_is_said_to_be_from_this_pc() {
    let project = Project::new();
    project.whole(GAIN, 1);
    project.keep("files/run.md", b"# First run");
    for at in [GAIN, "files/run.md"] {
        assert_eq!(project.entry(at).is_from_outside, None, "{at}");
    }
}

#[test]
fn nothing_is_told_of_a_path_without_an_entry() {
    let project = Project::new();
    let nothing = DataError::Path { why: PathError::NothingThere };
    assert_eq!(project.entries.describe(&project.store, &path(GAIN), None), Err(nothing));
    assert_eq!(sw_entries::versions(&project.store, GAIN, None), Err(nothing));
}

#[test]
fn each_version_says_what_was_done_and_a_table_filled_is_one() {
    let project = Project::new();
    project.whole(GAIN, 2);
    assert_eq!(done(&project, GAIN), [VersionWhatOwned::Put]);
    put(&project, (GAIN, GAIN), |said| table(said).note = "warm".into());
    project.whole(GAIN, 4);
    put(&project, (GAIN, "data/old"), |_| {});
    let from = path(GAIN);
    let all = [
        VersionWhatOwned::Moved { from },
        VersionWhatOwned::Put,
        VersionWhatOwned::Described,
        VersionWhatOwned::Put,
    ];
    assert_eq!(done(&project, "data/old"), all, "the versions before the move are told");
    assert!(versions(&project, "data/old").iter().all(|version| version.size.get() > 0));
}

#[test]
fn a_way_back_is_a_new_version_and_the_current_one_needs_none() {
    let project = Project::new();
    let actor = Actor { id: ActorId(1), session: 0 };
    let go_back = |at: &str, version| sw_entries::go_back(&project.store, actor, at, version, |_| Ok(()));
    project.whole(GAIN, 2);
    project.whole(GAIN, 4);
    put(&project, (GAIN, "data/old"), |_| {});
    let before = versions(&project, "data/old");
    go_back("data/old", before[0].version).expect("it is the current one");
    assert_eq!(versions(&project, "data/old").len(), before.len());
    go_back("data/old", before[2].version).expect("a version from before the move");
    let back = project.entries.describe(&project.store, &path("data/old"), None).expect("described");
    assert_eq!(back.columns[0].most, Some(1.0), "the first two rows");
    let now = versions(&project, "data/old");
    assert_eq!(go_back(GAIN, now[0].version), Err(DataError::UnknownVersion), "it is one of another path");
}

#[test]
fn the_versions_come_in_pages() {
    let project = Project::new();
    for rows in 0..53 {
        project.whole(GAIN, rows % 3);
    }
    let first = sw_entries::versions(&project.store, GAIN, None).expect("a page");
    assert_eq!((first.versions.len(), first.left_out.get()), (50, 3));
    let rest = sw_entries::versions(&project.store, GAIN, first.next).expect("a page");
    assert_eq!((rest.versions.len(), rest.left_out.get(), rest.next), (3, 0, None));
}

/// A move is one change, though its entry also removes the old place (DATA-12).
#[test]
fn a_move_is_told_as_one_change() {
    let project = Project::new();
    project.begin(GAIN, 3);
    let told = |at: &str| sw_entries::told(&project.store, versions(&project, at)[0].version).did;
    put(&project, (GAIN, "data/gain-85C"), |_| {});
    assert_eq!(told("data/gain-85C"), "rename gain to gain-85C");
    put(&project, ("data/gain-85C", "data/bench/gain-85C"), |_| {});
    assert_eq!(told("data/bench/gain-85C"), "move gain-85C to data/bench");
}
