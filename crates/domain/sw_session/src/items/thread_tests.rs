//! Comment threads: targets, replies that resolve, edits of a version read, and the listing (MRK-5).

use super::*;
use crate::fixtures::{act, at, doer};
use sw_api_types::{ItemRef, ThreadState, TimeRange, TrackRef};
use sw_capture::Captures;
use sw_session_api::{ThreadInfoOwned, ThreadQueryOwned};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

const ANNA: ActorId = ActorId(1);
const AGENT: ActorId = ActorId(2);

fn tapes() -> Tapes {
    Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
}

fn by(actor: ActorId) -> Editor<'static> {
    let name = if actor == ANNA { "anna" } else { "agent" };
    Editor { actor, doer: doer(name), now: at(100) }
}

fn time(nanos: i64) -> TargetOwned {
    TargetOwned::Time(at(nanos))
}

/// Every thread, in order.
fn threads(tapes: &Tapes, query: &ThreadQueryOwned) -> Vec<ThreadInfoOwned> {
    tapes.threads(query, None, 50).threads.to_vec()
}

fn every(tapes: &Tapes) -> Vec<ThreadInfoOwned> {
    threads(tapes, &ThreadQueryOwned::default())
}

#[test]
fn a_thread_on_items_a_stretch_and_a_time_lists_each_target_and_their_span() {
    let mut tapes = tapes();
    let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
    tapes.record_act(&act(2, 30), doer("agent")).expect("an act");
    let track = TrackRef { run: lane.at.run, track: lane.track };
    let items = TargetOwned::Items {
        first: ItemRef { run: lane.at.run, track: lane.track, ordinal: 0 },
        count: Count::new(2),
    };
    let stretch = TargetOwned::Stretch { track, range: TimeRange { start: at(12), end: at(20) } };
    let targets = [items.clone(), stretch.clone(), time(40)];
    tapes.comment(by(ANNA), &targets, "all three", Vec::new()).expect("put");
    tapes.comment(by(AGENT), &[], "the whole session", Vec::new()).expect("put");
    let listed = every(&tapes);
    let on: Vec<_> = listed[0].targets.iter().cloned().collect();
    assert_eq!(on, [Some(items), Some(stretch), Some(time(40))], "each target reads back as it was named");
    assert_eq!(listed[0].range, Some(TimeRange { start: at(10), end: at(40) }), "from the first item to the time");
    assert!(listed[1].targets.is_empty() && listed[1].range.is_none(), "about the whole session");
    let none = TargetOwned::Items {
        first: ItemRef { run: lane.at.run, track: lane.track, ordinal: 0 },
        count: Count::new(0),
    };
    assert!(matches!(
        tapes.comment(by(ANNA), &[none], "x", Vec::new()),
        Err(ItemError::Argument(ArgumentError::NoItems))
    ));
    let past = TargetOwned::Items {
        first: ItemRef { run: lane.at.run, track: lane.track, ordinal: 1 },
        count: Count::new(2),
    };
    assert!(matches!(
        tapes.comment(by(ANNA), &[past], "x", Vec::new()),
        Err(ItemError::Lookup(LookupError::UnknownItem))
    ));
}

/// A stretch picked on the timeline may start before its tape does: it stays on its track, not a bare time.
#[test]
fn a_stretch_from_before_its_tape_reads_back_on_its_track() {
    let mut tapes = tapes();
    let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
    let track = TrackRef { run: lane.at.run, track: lane.track };
    let stretch = TargetOwned::Stretch { track, range: TimeRange { start: at(5), end: at(12) } };
    tapes.comment(by(ANNA), core::slice::from_ref(&stretch), "from before", Vec::new()).expect("put");
    let on: Vec<_> = every(&tapes)[0].targets.iter().cloned().collect();
    assert_eq!(on, [Some(stretch)]);
}

#[test]
fn a_reply_resolves_and_reopens_its_thread_and_the_query_follows() {
    let mut tapes = tapes();
    let root = tapes.comment(by(ANNA), &[time(10)], "why the spike?", vec!["power".to_owned()]).expect("put").item;
    tapes.comment(by(ANNA), &[time(20)], "a quiet one", Vec::new()).expect("put");
    let reply = tapes.reply(by(AGENT), root, "a load step", None).expect("a reply").item;
    tapes.reply(by(ANNA), reply, "", Some(ThreadState::Resolved)).expect("resolved through a reply");
    let resolved = ThreadQueryOwned { resolved: Some(true), ..Default::default() };
    let listed = threads(&tapes, &resolved);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].root.id, root);
    let texts: Vec<_> = listed[0].replies.iter().map(|reply| (reply.text.as_str(), reply.actor, reply.state)).collect();
    assert_eq!(texts, [("a load step", AGENT, None), ("", ANNA, Some(ThreadState::Resolved))]);
    let tagged = ThreadQueryOwned {
        tag: Some(MaxLen::new("power".to_owned()).expect("short")),
        ..Default::default()
    };
    assert_eq!(threads(&tapes, &tagged).len(), 1);
    let worded = ThreadQueryOwned {
        text: Some(MaxLen::new("LOAD".to_owned()).expect("short")),
        ..Default::default()
    };
    assert_eq!(threads(&tapes, &worded)[0].root.id, root, "a reply's text, letter case ignored");

    tapes.reply(by(AGENT), root, "not quite", Some(ThreadState::Reopened)).expect("reopened");
    assert!(threads(&tapes, &resolved).is_empty());
    assert_eq!(threads(&tapes, &ThreadQueryOwned { resolved: Some(false), ..Default::default() }).len(), 2);
    let marker = tapes.mark(by(ANNA), &time(5), "start", MarkerKind::Note).expect("put").item;
    assert!(matches!(
        tapes.reply(by(ANNA), marker, "x", None),
        Err(ItemError::Lookup(LookupError::UnknownEntry))
    ));
}

#[test]
fn an_edit_of_a_version_read_is_refused_after_a_change_since() {
    let mut tapes = tapes();
    let root = tapes.comment(by(ANNA), &[time(10)], "first", Vec::new()).expect("put").item;
    let read = every(&tapes)[0].root.changed;
    tapes
        .edit_comment(by(AGENT), root, Some(read), "second", vec!["fix".to_owned()])
        .expect("the version read");
    let refused = tapes.edit_comment(by(ANNA), root, Some(read), "third", Vec::new());
    assert!(matches!(refused, Err(ItemError::Thread(ThreadError::Conflict))), "the agent changed it since");
    tapes.edit_comment(by(ANNA), root, None, "third", vec!["fix".to_owned()]).expect("no version named");
    let thread = &every(&tapes)[0];
    assert_eq!((thread.root.text.as_str(), thread.tags.len()), ("third", 1));
    assert_ne!(thread.root.changed, read);
    let reply = tapes.reply(by(AGENT), root, "ok", None).expect("a reply").item;
    let tagged = tapes.edit_comment(by(AGENT), reply, None, "ok!", vec!["x".to_owned()]);
    assert!(matches!(tagged, Err(ItemError::Thread(ThreadError::TagsOnReply))));
    tapes.undo(by(ANNA)).expect("anna's edit undone");
    assert_eq!(every(&tapes)[0].root.text.as_str(), "second");
}

#[test]
fn targets_are_added_to_a_thread_and_taken_off() {
    let mut tapes = tapes();
    let root = tapes.comment(by(ANNA), &[time(10)], "here", Vec::new()).expect("put").item;
    let reply = tapes.reply(by(AGENT), root, "and there", None).expect("a reply").item;
    tapes.add_targets(by(AGENT), reply, None, &[time(10), time(30)]).expect("one more, through a reply");
    let on: Vec<_> = every(&tapes)[0].targets.iter().cloned().collect();
    assert_eq!(on, [Some(time(10)), Some(time(30))], "the one it had is not added twice");
    assert!(matches!(
        tapes.add_targets(by(AGENT), root, None, &[time(30)]),
        Err(ItemError::Thread(ThreadError::Unchanged))
    ));
    let read = every(&tapes)[0].root.changed;
    tapes.remove_target(by(ANNA), root, Some(read), Index::new(0)).expect("the first off");
    let on: Vec<_> = every(&tapes)[0].targets.iter().cloned().collect();
    assert_eq!(on, [Some(time(30))]);
    assert!(matches!(
        tapes.remove_target(by(ANNA), root, Some(read), Index::new(0)),
        Err(ItemError::Thread(ThreadError::Conflict))
    ));
    assert!(matches!(
        tapes.remove_target(by(ANNA), root, None, Index::new(1)),
        Err(ItemError::Thread(ThreadError::NoTarget))
    ));
    let many: Vec<_> = (100..164).map(time).collect();
    assert!(matches!(
        tapes.add_targets(by(ANNA), root, None, &many),
        Err(ItemError::Thread(ThreadError::TooManyTargets))
    ));
}
