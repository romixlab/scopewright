//! Comments, markers, their edits and what takes them back, on a store in memory and on project files.

use super::*;
use crate::fixtures::{act, at, doer};
use std::path::Path;
use sw_api_types::{ItemRef, TimeRange, TrackRef};
use sw_capture::Captures;
use sw_session_api::UserItemKindOwned;

/// A person's id.
const ANNA: ActorId = ActorId(1);
/// An agent's id.
const AGENT: ActorId = ActorId(2);

fn tapes() -> Tapes {
    Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
}

/// A session on the project file at `path`, its calls in session `session`.
fn on(path: &Path, session: u8) -> Tapes {
    let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
    Tapes::stored(captures, [session; 16]).expect("the stored tapes")
}

/// `actor` editing at 100 ns.
fn by(actor: ActorId) -> Editor<'static> {
    let name = if actor == ANNA { "anna" } else { "agent" };
    Editor { actor, doer: doer(name), now: at(100) }
}

fn time(nanos: i64) -> TargetOwned {
    TargetOwned::Time(at(nanos))
}

/// What the comments and markers say, by id.
fn texts(tapes: &Tapes) -> Vec<String> {
    let page = tapes.user_items(None, 50);
    page.items.iter().map(|item| text(&item.what)).collect()
}

fn text(what: &UserItemKindOwned) -> String {
    match what {
        UserItemKindOwned::Comment { text, .. } => text.as_str().to_owned(),
        UserItemKindOwned::Marker { name, .. } => name.as_str().to_owned(),
        UserItemKindOwned::Unknown(_) => panic!("a kind of item this version writes"),
    }
}

fn unknown<T: core::fmt::Debug>(reply: Result<T, ItemError>) -> LookupError {
    match reply {
        Err(ItemError::Lookup(lookup)) => lookup,
        other => panic!("a lookup error, not {other:?}"),
    }
}

#[test]
fn a_comment_and_a_marker_list_with_their_author_target_and_words() {
    let mut tapes = tapes();
    let comment = tapes.comment(by(ANNA), &[time(10)], "a spike", vec!["power".to_owned()]).expect("put");
    let range = TargetOwned::Range(TimeRange { start: at(5), end: at(20) });
    let marker = tapes.mark(by(AGENT), &range, "boot", MarkerKind::Flag).expect("put");
    let page = tapes.user_items(None, 50);
    assert_eq!(page.next, None);
    let listed: Vec<_> = page
        .items
        .iter()
        .map(|i| (i.id, i.changed, i.actor, i.author.as_ref().map(|a| a.as_str())))
        .collect();
    assert_eq!(
        listed,
        [
            (comment.item, comment.entry, ANNA, Some("anna")),
            (marker.item, marker.entry, AGENT, Some("agent"))
        ]
    );
    assert_eq!(page.items[0].targets.as_slice(), [Some(time(10))]);
    assert_eq!(page.items[1].targets.as_slice(), [Some(range)]);
    assert!(matches!(&page.items[0].what, UserItemKindOwned::Comment { tags, .. } if tags[0].as_str() == "power"));
    assert!(matches!(&page.items[1].what, UserItemKindOwned::Marker { kind: MarkerKind::Flag, .. }));
    assert!(tapes.list().is_empty(), "a comment opens no tape");
}

#[test]
fn the_markers_to_draw_have_their_kind_author_and_place_and_no_comments() {
    let mut tapes = tapes();
    tapes.comment(by(ANNA), &[time(10)], "a spike", vec![]).expect("put");
    let range = TimeRange { start: at(5), end: at(20) };
    let marker = tapes.mark(by(AGENT), &TargetOwned::Range(range), "boot", MarkerKind::Flag).expect("put");
    let shown = markers(tapes.captures());
    let [boot] = shown.as_slice() else {
        panic!("one marker: {shown:?}")
    };
    assert_eq!((boot.id, boot.kind, boot.name.as_str()), (marker.item, MarkerKind::Flag, "boot"));
    assert_eq!(boot.author.as_ref().map(|(name, _)| name.as_str()), Some("agent"));
    assert_eq!(boot.spots, [MarkSpot { range, track: None }]);
}

#[test]
fn a_track_and_one_of_its_items_take_a_comment_while_the_tape_is_written_and_after() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("bench.wwt");
    let mut tapes = on(&path, 1);
    let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
    let track = TargetOwned::Track(TrackRef { run: lane.at.run, track: lane.track });
    let item = |ordinal| TargetOwned::Item(ItemRef { run: lane.at.run, track: lane.track, ordinal });
    let targets = [track.clone(), item(0)];
    for target in &targets {
        tapes
            .comment(by(ANNA), core::slice::from_ref(target), "live", Vec::new())
            .expect("on a tape still written");
    }
    let no_track = TrackRef { run: lane.at.run, track: sw_api_types::TrackId(9) };
    assert_eq!(unknown(tapes.comment(by(ANNA), &[item(7)], "x", Vec::new())), LookupError::UnknownItem);
    assert_eq!(
        unknown(tapes.comment(by(ANNA), &[TargetOwned::Track(no_track)], "x", Vec::new())),
        LookupError::UnknownTrack
    );
    tapes.close_runs(at(50)).expect("nothing records");
    tapes.store().expect("stored");
    drop(tapes);

    let mut tapes = on(&path, 2);
    for target in &targets {
        tapes
            .comment(by(ANNA), core::slice::from_ref(target), "closed", Vec::new())
            .expect("on a closed tape");
    }
    assert_eq!(unknown(tapes.comment(by(ANNA), &[item(7)], "x", Vec::new())), LookupError::UnknownItem);
    let page = tapes.user_items(None, 50);
    let on: Vec<_> = page.items.iter().map(|item| item.targets[0].clone().expect("a target")).collect();
    assert_eq!(on, [targets.clone(), targets].concat(), "each target reads back");
    assert_eq!(page.items[1].range, Some(TimeRange { start: at(10), end: at(10) }), "the item's own time");
}

#[test]
fn a_comment_on_a_comment_is_a_reply_to_its_thread_and_goes_with_it() {
    let mut tapes = tapes();
    let root = tapes.comment(by(ANNA), &[time(10)], "why?", Vec::new()).expect("put").item;
    let reply = tapes.comment(by(AGENT), &[TargetOwned::Entry(root)], "noise", Vec::new()).expect("a reply").item;
    tapes
        .comment(by(ANNA), &[TargetOwned::Entry(reply)], "thanks", Vec::new())
        .expect("a reply to a reply");
    let tagged = tapes.comment(by(ANNA), &[TargetOwned::Entry(root)], "x", vec!["tag".to_owned()]);
    assert!(matches!(tagged, Err(ItemError::Thread(ThreadError::TagsOnReply))));
    let page = tapes.user_items(None, 50);
    for answer in &page.items[1..] {
        assert_eq!(answer.targets.as_slice(), [Some(TargetOwned::Entry(root))], "both answer the thread");
        assert_eq!(answer.range.map(|range| range.start), Some(at(10)), "at the thread's place");
    }
    tapes.delete_items(by(ANNA), &[reply, root, root]).expect("the thread and a reply of it");
    assert!(texts(&tapes).is_empty());
    tapes.undo(by(ANNA)).expect("the delete undone");
    assert_eq!(texts(&tapes), ["why?", "noise", "thanks"], "the whole thread is back");
}

#[test]
fn a_marker_on_a_comment_sits_at_its_place() {
    let mut tapes = tapes();
    let root = tapes.comment(by(ANNA), &[time(10)], "why?", Vec::new()).expect("put").item;
    tapes.mark(by(ANNA), &TargetOwned::Entry(root), "look", MarkerKind::Issue).expect("put");
    let page = tapes.user_items(None, 50);
    assert_eq!(page.items[1].targets.as_slice(), [Some(TargetOwned::Entry(root))]);
    assert_eq!(page.items[1].range, page.items[0].range);
}

#[test]
fn an_edit_changes_every_item_or_none() {
    let mut tapes = tapes();
    let comment = tapes.comment(by(ANNA), &[time(10)], "a", vec!["keep".to_owned()]).expect("put").item;
    let marker = tapes.mark(by(ANNA), &time(20), "b", MarkerKind::Issue).expect("put").item;
    let stray = tapes.undo(by(ANNA)).and_then(|_| tapes.redo(by(ANNA))).expect("an entry that is no item");
    assert_eq!(unknown(tapes.edit_items(by(AGENT), &[comment, stray], "new")), LookupError::UnknownEntry);
    let long = "n".repeat(65);
    assert!(matches!(
        tapes.edit_items(by(AGENT), &[comment, marker], &long),
        Err(ItemError::Argument(ArgumentError::NameTooLong))
    ));
    assert!(matches!(tapes.edit_items(by(AGENT), &[], "new"), Err(ItemError::Argument(ArgumentError::NoItems))));
    assert!(matches!(tapes.delete_items(by(AGENT), &[]), Err(ItemError::Argument(ArgumentError::NoItems))));
    assert_eq!(texts(&tapes), ["a", "b"], "nothing changed");
    tapes.edit_items(by(AGENT), &[marker, comment, marker], "new").expect("both");
    assert_eq!(texts(&tapes), ["new", "new"]);
    let page = tapes.user_items(None, 50);
    assert_eq!(page.items[0].actor, ANNA, "its author stays");
    assert!(matches!(&page.items[0].what, UserItemKindOwned::Comment { tags, .. } if tags[0].as_str() == "keep"));
    assert!(matches!(&page.items[1].what, UserItemKindOwned::Marker { kind: MarkerKind::Issue, .. }));
}

#[test]
fn a_marker_takes_another_kind_and_keeps_the_rest_and_a_comment_has_none() {
    let mut tapes = tapes();
    let comment = tapes.comment(by(ANNA), &[time(10)], "a spike", vec![]).expect("put").item;
    let marker = tapes.mark(by(ANNA), &time(20), "boot", MarkerKind::Note).expect("put").item;
    let changed = tapes.set_marker_kind(by(AGENT), marker, MarkerKind::Issue).expect("another's marker too");
    let page = tapes.user_items(None, 50);
    let item = page.items.iter().find(|item| item.id == marker).expect("the same marker");
    assert_eq!((item.actor, item.changed), (ANNA, changed));
    assert_eq!(item.targets.as_slice(), [Some(time(20))]);
    assert!(matches!(&item.what, UserItemKindOwned::Marker { name, kind: MarkerKind::Issue, .. } if name.as_str() == "boot"));

    assert_eq!(unknown(tapes.set_marker_kind(by(ANNA), comment, MarkerKind::Flag)), LookupError::UnknownEntry);
    assert_eq!(unknown(tapes.set_marker_kind(by(ANNA), changed, MarkerKind::Flag)), LookupError::UnknownEntry);
    tapes.undo(by(AGENT)).expect("one entry");
    let kinds: Vec<MarkerKind> = markers(tapes.captures()).iter().map(|marker| marker.kind).collect();
    assert_eq!(kinds, [MarkerKind::Note]);
}

#[test]
fn undo_takes_back_the_callers_own_entries_alone() {
    let mut tapes = tapes();
    assert!(matches!(tapes.undo(by(ANNA)), Err(ItemError::TakeBack(TakeBackError::Nothing))));
    let first = tapes.comment(by(ANNA), &[time(10)], "anna's", Vec::new()).expect("put").item;
    tapes.comment(by(AGENT), &[time(20)], "agent's", Vec::new()).expect("put");
    tapes.undo(by(ANNA)).expect("her comment");
    assert_eq!(texts(&tapes), ["agent's"]);
    assert!(
        matches!(tapes.undo(by(ANNA)), Err(ItemError::TakeBack(TakeBackError::Nothing))),
        "the agent's is not hers"
    );
    tapes.redo(by(ANNA)).expect("her comment again");
    assert!(matches!(tapes.redo(by(ANNA)), Err(ItemError::TakeBack(TakeBackError::Nothing))));
    tapes.edit_items(by(AGENT), &[first], "edited").expect("the agent edits it");
    assert!(
        matches!(tapes.undo(by(ANNA)), Err(ItemError::TakeBack(TakeBackError::ChangedSince { by: Some(_) }))),
        "the agent's edit comes first"
    );
    assert_eq!(texts(&tapes), ["edited", "agent's"]);
}

#[test]
fn revert_takes_back_any_actors_entry_by_entry_or_by_item() {
    let mut tapes = tapes();
    let put = tapes.comment(by(AGENT), &[time(10)], "one", Vec::new()).expect("put");
    let edit = tapes.edit_items(by(AGENT), &[put.item], "two").expect("edited");
    assert!(matches!(
        tapes.revert(by(ANNA), put.entry),
        Err(ItemError::TakeBack(TakeBackError::ChangedSince { by: Some(_) }))
    ));
    tapes.revert(by(ANNA), edit).expect("the edit");
    assert_eq!(texts(&tapes), ["one"]);
    assert!(matches!(tapes.revert(by(ANNA), edit), Err(ItemError::TakeBack(TakeBackError::NotInForce))));
    tapes.delete_items(by(AGENT), &[put.item]).expect("deleted");
    tapes.revert(by(ANNA), put.item).expect("the item names its delete");
    assert_eq!(texts(&tapes), ["one"]);
    tapes.revert(by(ANNA), put.item).expect("the item names its put");
    assert!(texts(&tapes).is_empty());
    tapes.undo(by(ANNA)).expect("a revert is an entry of its actor");
    assert_eq!(texts(&tapes), ["one"]);
}

#[test]
fn the_apps_own_entries_are_not_reverted() {
    let mut tapes = tapes();
    tapes.record_act(&act(2, 10), doer("agent")).expect("a bench tape");
    tapes.store().expect("the tape's item");
    let (tape, put) = tapes.captures().store().project().user_items()[0].clone();
    assert_eq!(unknown(tapes.revert(by(ANNA), put)), LookupError::UnknownEntry);
    assert_eq!(unknown(tapes.revert(by(ANNA), tape.id)), LookupError::UnknownEntry);
    assert_eq!(unknown(tapes.delete_items(by(ANNA), &[tape.id])), LookupError::UnknownEntry);
    assert!(!tapes.has_items(), "a tape is no comment");
}

#[test]
fn a_page_ends_at_its_limit_and_before_too_much_text() {
    let mut tapes = tapes();
    for nanos in 0..5 {
        tapes.comment(by(ANNA), &[time(nanos)], &nanos.to_string(), Vec::new()).expect("put");
    }
    let first = tapes.user_items(None, 3);
    let next = first.next.expect("two are left");
    assert_eq!((first.items.len(), next), (3, first.items[2].id));
    tapes.delete_items(by(ANNA), &[next]).expect("the cursor's item goes");
    let second = tapes.user_items(Some(next), 3);
    assert_eq!((second.items.len(), second.next), (2, None), "the cursor holds without its item");

    let long = "x".repeat(4096);
    for nanos in 0..8 {
        tapes.comment(by(ANNA), &[time(nanos)], &long, Vec::new()).expect("put");
    }
    let mut after = second.items.last().map(|item| item.id);
    let mut pages = Vec::new();
    loop {
        let page = tapes.user_items(after, 50);
        pages.push(page.items.len());
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(pages, [6, 2], "24 KiB of text a page");
}

#[test]
fn an_edit_is_unsaved_until_a_save_and_open_again_with_its_author() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("bench.wwt");
    let mut tapes = on(&path, 1);
    assert!(!tapes.unstored());
    tapes.comment(by(ANNA), &[time(10)], "kept", Vec::new()).expect("put");
    assert!(tapes.unstored());
    tapes.store().expect("stored");
    assert!(!tapes.unstored());
    let copy = tapes.captures().transfer(&dir.path().join("copy.wwt"), 1).expect("copied");
    drop(tapes);
    for mut tapes in [on(&path, 2), Tapes::stored(copy, [1; 16]).expect("the copy")] {
        assert!(!tapes.unstored(), "nothing changed since the open");
        let page = tapes.user_items(None, 50);
        assert_eq!(text(&page.items[0].what), "kept");
        assert_eq!(page.items[0].author.as_ref().map(|name| name.as_str()), Some("anna"));
        tapes.undo(by(ANNA)).expect("her comment of the earlier session");
        assert!(texts(&tapes).is_empty());
    }
}

#[test]
fn discarded_edits_are_taken_back_to_the_last_save() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("bench.wwt");
    let mut tapes = on(&path, 1);
    let kept = tapes.comment(by(ANNA), &[time(10)], "kept", Vec::new()).expect("put").item;
    let gone = tapes.comment(by(ANNA), &[time(11)], "also kept", Vec::new()).expect("put").item;
    tapes.store().expect("stored");
    tapes.comment(by(AGENT), &[time(20)], "dropped", Vec::new()).expect("put");
    tapes.edit_items(by(AGENT), &[kept], "edited").expect("edited");
    tapes.edit_items(by(ANNA), &[kept], "again").expect("edited");
    tapes.undo(by(ANNA)).expect("the last edit");
    tapes.delete_items(by(ANNA), &[gone]).expect("deleted");
    tapes.take_back().expect("all of it");
    assert!(!tapes.unstored());
    drop(tapes);
    assert_eq!(texts(&on(&path, 2)), ["kept", "also kept"]);
}

#[test]
fn a_comment_and_what_it_is_about_come_and_go_in_one_entry() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    // a store that drops its oldest data keeps no pictures
    let mut tapes = on(&dir.path().join("bench.wwt"), 1);
    let picture = tapes.captures().store().put_attachment(b"a picture").expect("kept");
    let note = CommentOwned { text: "a spike".to_owned(), tags: Vec::new(), state: None };
    let child = Child {
        on: None,
        payload: TypedItemOwned {
            ty: sw_items::type_ref_owned(sw_items::area_note::AREA_NOTE_PATH),
            value: vec![1, 2],
        },
        attachments: vec![picture],
    };
    let shape = Child { on: Some(time(30)), attachments: Vec::new(), ..child.clone() };
    let put = tapes.comment_with(by(ANNA), &[time(10)], note, &[child, shape]).expect("put");
    let children = |tapes: &Tapes| tapes.captures().store().project().thread(put.item).map(|thread| thread.drawings);

    let held = children(&tapes).expect("the thread is there");
    assert_eq!(held.len(), 2);
    assert!(held.iter().all(|item| item.parent == Some(put.item)));
    assert_eq!(held.iter().map(|item| item.anchors.len()).collect::<Vec<_>>(), [0, 1], "each on its own place");
    assert_eq!(held[0].attachments, [picture]);
    assert_eq!(texts(&tapes), ["a spike"], "the children are no comments");

    tapes.undo(by(ANNA)).expect("the one entry");
    assert_eq!(children(&tapes), None);
    assert!(tapes.captures().store().project().user_items().is_empty(), "one undo takes all of it");
    tapes.redo(by(ANNA)).expect("the one undo");
    assert_eq!(children(&tapes).map(|items| items.len()), Some(2));
    assert_eq!(tapes.captures().store().attachment(&picture).expect("held"), b"a picture");

    tapes.delete_items(by(ANNA), &[put.item]).expect("deleted");
    assert!(tapes.captures().store().project().user_items().is_empty(), "the children go with the comment");
}

/// The project `tests/fixtures/notes-0.37.wwt`: an act at 10 ns, a comment on its track, one at 30 ns and a marker over
/// 5 to 20 ns, their clocks kept by the key alone.
fn old_notes(dir: &Path) -> std::path::PathBuf {
    let file = dir.join("notes.wwt");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/notes-0.37.wwt"), &file).expect("copied");
    file
}

#[test]
fn notes_saved_before_clocks_had_recordings_keep_their_places_beside_new_ones() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = old_notes(dir.path());
    // its session began at the epoch, as the one that opens it does
    let mut tapes = on(&path, 2);
    let ranges = |tapes: &Tapes| -> Vec<_> { tapes.user_items(None, 50).items.iter().map(|item| item.range).collect() };
    let span = |start, end| Some(TimeRange { start: at(start), end: at(end) });
    let old = [span(10, 10), span(30, 30), span(5, 20)];
    assert_eq!(texts(&tapes), ["on the track", "a spike", "step 1"]);
    assert_eq!(ranges(&tapes)[1..], old[1..], "where they were");
    let first = tapes.user_items(None, 50).items[0].id;
    tapes.edit_items(by(ANNA), &[first], "edited").expect("an old comment takes an edit");
    tapes.comment(by(ANNA), &[time(40)], "new", Vec::new()).expect("a new one beside them");
    tapes.store().expect("stored");
    drop(tapes);
    let again = on(&path, 3);
    assert_eq!(texts(&again), ["edited", "a spike", "step 1", "new"]);
    assert_eq!(ranges(&again)[1..], [old[1], old[2], span(40, 40)], "and after the next save");
}

#[test]
fn a_comment_keeps_the_recording_whose_clock_it_is_on() {
    let mut tapes = tapes();
    let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
    let put = tapes.comment(by(ANNA), &[time(10)], "a spike", Vec::new()).expect("put");
    let state = tapes.captures().store().project().state();
    let anchor = &state.items.get(&put.item).expect("kept").anchors[0];
    assert_eq!((anchor.clock, anchor.run), (tapes.captures().clock().key(), Some(lane.at.run)));
}

#[test]
fn a_place_on_a_clock_that_changed_is_refused_in_plain_words() {
    use sw_capture::eventfull_store::{CallMadeError, Refused, StoreError};
    let clock = tapes().captures().saved_clock();
    let told = |refused| ItemError::from(CallMadeError::Store(StoreError::Refused(refused))).to_string();
    assert_eq!(
        told(Refused::NoClock { clock }),
        "not saved: the recording this place is on is no longer in the project"
    );
    let again = "not saved: this recording was taken again and its time counts otherwise now. Pick the place again";
    assert_eq!(told(Refused::ClockDefinedAgain { clock }), again);
}
