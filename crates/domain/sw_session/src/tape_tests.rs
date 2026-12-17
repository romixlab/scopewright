//! The tapes of a session: runs gathered on tape 1, a tape of its own, an extract and what takes it back.

use crate::fixtures::{act, all, at, doer, name, start, start_on};
use crate::items::Editor;
use crate::{ArgumentError, ItemError, Joins, RunKind, TapeError, Tapes, WhoTrack};
use sw_api_types::{ActViewOwned, ActorId, RunId, TimeRange, TrackRef};
use sw_capture::Captures;

fn tapes() -> Tapes {
    Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16])
}

/// An agent editing at 100 ns.
fn agent() -> Editor<'static> {
    Editor { actor: ActorId(2), doer: doer("agent"), now: at(100) }
}

/// Every track of `run`.
fn tracks_of(tapes: &Tapes, run: RunId) -> Vec<TrackRef> {
    let state = tapes.captures().store().project().state();
    let held = state.runs.get(&run).expect("a run of the store");
    held.tracks.iter().map(|track| TrackRef { run, track: *track }).collect()
}

/// The runs of each tape, by name.
fn runs(tapes: &Tapes) -> Vec<(String, Vec<RunId>)> {
    let listed = tapes.list().iter();
    listed
        .map(|tape| (tape.name().as_str().to_owned(), tape.runs().iter().map(crate::Run::id).collect()))
        .collect()
}

#[test]
fn the_first_act_opens_a_bench_run_and_recording_continues_on_it() {
    let mut tapes = tapes();
    let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench run opens");
    assert_eq!(tapes.list().len(), 1);
    assert_eq!(tapes.list()[0].runs()[0].kind(), RunKind::Bench);
    assert_eq!(start(&mut tapes, at(15)).expect("recording"), first.at, "recording continues on the bench run");
    let second = tapes.record_act(&act(2, 20), doer("two")).expect("on the same run");
    assert_eq!(second.at, first.at);
    assert_ne!(second.track, first.track, "each actor has a lane of its own");
    assert!(tapes.stop_recording(at(25)).is_some());
    let third = tapes.record_act(&act(1, 30), doer("one")).expect("a new bench run");
    assert_eq!(third.at.tape, first.at.tape, "on the same tape");
    assert_ne!(third.at.run, first.at.run, "a run of its own");
    assert_eq!(tapes.acts(all(), Some(ActorId(1)), 10).len(), 2);
    assert_eq!(tapes.acts(all(), None, 2).len(), 2, "the limit holds across runs");
}

#[test]
fn a_recording_run_has_no_who_track_until_its_first_act() {
    let mut tapes = tapes();
    start(&mut tapes, at(5)).expect("a run");
    assert!(tapes.list()[0].runs()[0].who().is_none());
    tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
    assert_eq!(tapes.list()[0].runs()[0].who().map(WhoTrack::len), Some(1));
}

#[test]
fn acts_read_back_from_the_store_in_order_of_start_within_the_range() {
    let mut tapes = tapes();
    // answered out of order: the later call's answer came first
    for (actor, at) in [(1, 30), (2, 20), (1, 10), (2, 40)] {
        tapes.record_act(&act(actor, at), doer(if actor == 1 { "one" } else { "two" })).expect("recorded");
    }
    let starts = |acts: Vec<ActViewOwned>| acts.iter().map(|act| act.span.start.raw()).collect::<Vec<_>>();
    assert_eq!(starts(tapes.acts(all(), None, 10)), [10, 20, 30, 40]);
    let middle = TimeRange { start: at(15), end: at(31) };
    assert_eq!(starts(tapes.acts(middle, None, 10)), [20, 30]);
    assert_eq!(starts(tapes.acts(all(), Some(ActorId(2)), 10)), [20, 40]);
    assert_eq!(tapes.acts(all(), None, 10)[0], act(1, 10), "the act reads back whole");
}

#[test]
fn an_act_is_stored_as_the_items_type_on_its_stable_wire_line_and_reads_back() {
    use sw_api_types::eventfull_core::ItemsOwned;
    use sw_items::act::{ACT_PATH, WHO_LABEL};

    let mut tapes = tapes();
    let lane = tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
    let described = tapes.captures().store().described(lane.at.run).expect("the run is described");
    let who = described.tracks.values().find(|def| def.label == WHO_LABEL).expect("the Who track is described");
    let ItemsOwned::ShrinkWrap(ty) = &who.items else {
        panic!("the Who track holds typed items: {:?}", who.items)
    };
    assert_eq!(ty.path, ACT_PATH);
    assert_eq!(ty.krate, sw_items::ITEMS_VERSION.make_owned(), "the crate is named with its own version");
    assert_eq!(ty.wire, Some(sw_items::WIRE), "the track states the items' wire line");
    assert!(!sw_items::WIRE.is_design_line(), "a stored type is on a stable line");
    assert_eq!(tapes.acts(all(), None, 10), [act(1, 10)], "the act reads back whole");
}

#[test]
fn a_tape_spans_its_runs_and_keeps_its_name() {
    let mut tapes = tapes();
    tapes.record_act(&act(1, 10), doer("one")).expect("a bench run");
    start(&mut tapes, at(20)).expect("recording");
    assert_eq!(tapes.recording().map(|(_, since)| since), Some(at(20)), "the recording starts at its own time");
    let (tape, run) = tapes.stop_recording(at(30)).expect("it recorded");
    assert_eq!((tape.name().as_str(), run.start(), run.end()), ("tape-1", at(10), Some(at(30))));
    assert!(tapes.stop_recording(at(40)).is_none(), "nothing records any more");
    let second = start(&mut tapes, at(50)).expect("a new run");
    tapes.rename(second.tape, name("plug test")).expect("a tape of the session");
    assert_eq!(tapes.list().len(), 1, "one tape");
    let tape = &tapes.list()[0];
    assert_eq!((tape.name().as_str(), tape.runs().len(), tape.start(), tape.end()), ("plug test", 2, at(10), None));
}

#[test]
fn a_recording_of_its_own_closes_the_bench_run_and_starts_a_tape() {
    let mut tapes = tapes();
    let bench = tapes.record_act(&act(1, 10), doer("one")).expect("a bench run");
    let own = start_on(&mut tapes, at(20), Joins::Own(Some(name("sdr")))).expect("recording");
    assert_ne!(own.tape, bench.at.tape, "a tape of its own");
    let (_, closed) = tapes.run(bench.at.run).expect("the bench run");
    assert_eq!(closed.end(), Some(at(20)), "the bench run ends where the recording starts");
    assert!(!closed.is_written());
    let during = tapes.record_act(&act(1, 25), doer("one")).expect("an act while it records");
    assert_eq!(during.at, own, "acts go to the recording's run");
    assert!(tapes.stop_recording(at(30)).is_some());
    let after = tapes.record_act(&act(1, 40), doer("one")).expect("a new bench run");
    assert_eq!(after.at.tape, bench.at.tape, "back on the gathering tape");
    let names: Vec<_> = tapes.list().iter().map(|tape| (tape.name().as_str(), tape.gathers())).collect();
    assert_eq!(names, [("tape-1", true), ("sdr", false)]);
}

#[test]
fn a_removed_tape_leaves_the_session_and_its_acts_go_with_it() {
    let mut tapes = tapes();
    let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench run").at;
    start(&mut tapes, at(20)).expect("recording");
    tapes.remove(first.tape).expect("removed");
    assert!(tapes.list().is_empty());
    assert!(tapes.recording().is_none(), "the recording on it stopped");
    assert!(tapes.acts(all(), None, 10).is_empty());
    assert!(matches!(tapes.remove(first.tape), Err(TapeError::Unknown)));
    let next = tapes.record_act(&act(1, 30), doer("one")).expect("a new tape");
    assert_ne!(next.at.tape, first.tape);
    assert_eq!(tapes.list()[0].name().as_str(), "tape-2", "a name is not given twice");
}

#[test]
fn each_actor_is_named_in_the_store_once() {
    let mut tapes = tapes();
    tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
    tapes.record_act(&act(1, 20), doer("one")).expect("recorded");
    let state = tapes.captures().store().project().state();
    let names: Vec<&str> = state.actors.values().map(|actor| actor.name.as_str()).collect();
    assert_eq!(names, ["one"]);
}

/// Three runs on tape 1: a bench run with an act, a recording, and another bench run with an act.
fn three_runs(tapes: &mut Tapes) -> [RunId; 3] {
    let bench = tapes.record_act(&act(1, 10), doer("one")).expect("an act").at.run;
    tapes.close_runs(at(15)).expect("nothing records");
    let recorded = start(tapes, at(20)).expect("recording").run;
    tapes.record_act(&act(1, 25), doer("one")).expect("an act");
    tapes.stop_recording(at(30)).expect("it recorded");
    let last = tapes.record_act(&act(1, 40), doer("one")).expect("an act").at.run;
    [bench, recorded, last]
}

#[test]
fn an_extract_moves_runs_to_a_new_tape_and_an_undo_takes_it_back() {
    let mut tapes = tapes();
    let [bench, recorded, last] = three_runs(&mut tapes);
    let moved: Vec<TrackRef> = [bench, recorded].iter().flat_map(|run| tracks_of(&tapes, *run)).collect();
    let id = tapes.extract(agent(), &moved, Some(name("kept"))).expect("extracted").tape;
    let split = [("kept".to_owned(), vec![bench, recorded]), ("tape-1".to_owned(), vec![last])];
    assert_eq!(runs(&tapes), split, "tapes list in order of start");
    assert_eq!(tapes.tape(id).map(|tape| tape.gathers()), Some(false), "an extract gathers nothing");
    tapes.record_act(&act(1, 45), doer("one")).expect("an act on the run still written");
    assert_eq!(tapes.acts(all(), None, 10).len(), 4, "every act still reads");
    tapes.undo(agent()).expect("undone");
    assert_eq!(runs(&tapes), [("tape-1".to_owned(), vec![bench, recorded, last])], "the runs are back on tape 1");
    assert!(tapes.tape(id).is_none(), "the extracted tape is gone");
    tapes.redo(agent()).expect("redone");
    assert_eq!(runs(&tapes), split);
}

#[test]
fn an_extract_of_every_run_of_a_tape_takes_its_place_and_an_undo_brings_it_back() {
    let mut tapes = tapes();
    let first = tapes.record_act(&act(1, 10), doer("one")).expect("an act").at;
    let id = tapes.extract(agent(), &tracks_of(&tapes, first.run), None).expect("extracted").tape;
    assert_eq!(runs(&tapes), [(format!("tape-{}", id.0), vec![first.run])], "tape 1 went");
    tapes.undo(agent()).expect("undone");
    assert_eq!(runs(&tapes), [("tape-1".to_owned(), vec![first.run])]);
    let tape = &tapes.list()[0];
    assert_eq!((tape.id(), tape.gathers()), (first.tape, true), "tape 1 is back as it was");
}

#[test]
fn an_extract_moves_runs_whole_and_names_only_runs_of_the_session() {
    let mut tapes = tapes();
    let run = tapes.record_act(&act(1, 10), doer("one")).expect("an act").at.run;
    tapes.record_act(&act(2, 12), doer("two")).expect("an act of another actor");
    let both = tracks_of(&tapes, run);
    assert_eq!(both.len(), 2, "a lane per actor");
    let part = tapes.extract(agent(), &both[..1], None);
    assert!(matches!(part, Err(ItemError::Tape(TapeError::PartOfRun))), "{part:?}");
    let stray = TrackRef { run, track: sw_api_types::TrackId(99) };
    assert!(matches!(tapes.extract(agent(), &[stray], None), Err(ItemError::Tape(TapeError::Unknown))));
    assert!(matches!(tapes.extract(agent(), &[], None), Err(ItemError::Argument(ArgumentError::NoItems))));
    assert_eq!(tapes.list().len(), 1, "nothing moved");
}
