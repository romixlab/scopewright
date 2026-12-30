//! Made tracks taken back and brought back (SCR-8): over a save, in a project opened again, and one of an older version.

use crate::added::AddedBy;
use crate::fixtures::{at, clock, doer, name};
use crate::items::{Editor, ItemError};
use crate::made::{MadeError, MadePayload, MadeRun, MadeTracks, NewKind, NewMade};
use crate::off::listed;
use crate::run::{Run, RunKind};
use crate::stored::{self, Parts};
use crate::tapes::{Joins, Tapes};
use sw_api_types::eventfull_core::{CallOwned, EditItemsOwned, ItemEditOwned};
use sw_api_types::{ActorId, RunId, TapeRun, TrackRef};
use sw_capture::{Captures, is_taken_off};
use ww_si::Count;

/// Who makes the tracks.
const MAKER: ActorId = ActorId(5);

fn tapes() -> Tapes {
    Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
}

fn by() -> Editor<'static> {
    Editor { actor: MAKER, doer: doer("claude-code#1"), now: at(0) }
}

fn points() -> NewMade {
    NewMade {
        name: "rail".to_owned(),
        kind: NewKind::Points,
        unit: String::new(),
    }
}

fn made(tapes: &mut Tapes) -> MadeRun {
    tapes.make_tracks(by(), Joins::Gathering, &[points()], 8).expect("made")
}

/// Appends an item at `nanos` to the track of `made`.
fn append(tapes: &mut Tapes, made: &MadeRun, nanos: i64) -> Result<(), MadeError> {
    let track = TrackRef { run: made.at.run, track: made.tracks[0] };
    let item = MadePayload { start: at(nanos), end: None, bytes: vec![0] };
    tapes.append_made((track, MAKER), (AddedBy::Agents, Count::new(1 << 20)), &[item]).map(|_| ())
}

/// Makes a track with an item at `nanos` and finishes it.
fn finished(tapes: &mut Tapes, nanos: i64) -> TapeRun {
    let made = made(tapes);
    append(tapes, &made, nanos).expect("open");
    tapes.finish_made(made.at, MAKER, at(1_000)).expect("its maker finishes it");
    made.at
}

/// The runs on every tape, in order.
fn runs(tapes: &Tapes) -> Vec<RunId> {
    tapes.list().iter().flat_map(|tape| tape.runs().iter().map(Run::id)).collect()
}

/// The project read again from its store, as after a restart.
fn reopened(tapes: &mut Tapes) -> Tapes {
    tapes.store().expect("stored");
    Tapes::stored(tapes.captures().clone(), [7; 16]).expect("read again")
}

#[test]
fn an_undo_after_a_save_takes_the_tracks_and_a_redo_brings_them() {
    let mut tapes = tapes();
    let kept = finished(&mut tapes, 10).run;
    let run = finished(&mut tapes, 20).run;
    tapes.store().expect("stored");
    tapes.undo(by()).expect("the save took nothing from it");
    assert_eq!(runs(&tapes), [kept], "the last tracks alone");
    assert!(tapes.is_off(run) && is_taken_off(&tapes.captures().store().project().state(), run));
    tapes.store().expect("stored");
    tapes.redo(by()).expect("done again");
    assert_eq!(runs(&tapes), [kept, run]);
}

#[test]
fn undo_and_redo_work_in_a_project_opened_again() {
    let mut tapes = tapes();
    let at_tape = finished(&mut tapes, 10);
    let mut again = reopened(&mut tapes);
    assert_eq!(runs(&again), [at_tape.run]);
    again.undo(by()).expect("made before it was opened");
    assert!(again.list().is_empty(), "no tape is left");
    let mut again = reopened(&mut again);
    assert!(again.list().is_empty() && again.is_off(at_tape.run), "it stays away");
    again.redo(by()).expect("undone before it was opened");
    let (tape, run) = again.run(at_tape.run).expect("its run");
    assert_eq!((tape.id(), run.reaches()), (at_tape.tape, Some(at(10))), "on its tape, with its item");
}

#[test]
fn an_undo_of_tracks_still_filled_ends_them_at_their_last_item() {
    let mut tapes = tapes();
    let made = made(&mut tapes);
    append(&mut tapes, &made, 10).expect("open");
    tapes.undo(by()).expect("the maker's own entry");
    assert!(matches!(append(&mut tapes, &made, 20), Err(MadeError::NotMade)), "nothing goes on it any more");
    let mut again = reopened(&mut tapes);
    again.redo(by()).expect("done again");
    let (_, run) = again.run(made.at.run).expect("its run");
    assert_eq!((run.end(), run.reaches()), (Some(at(10)), Some(at(10))));
}

#[test]
fn tracks_made_since_the_last_save_go_with_the_changes_discarded() {
    let mut tapes = tapes();
    let kept = finished(&mut tapes, 10).run;
    tapes.store().expect("stored");
    let next = finished(&mut tapes, 20).run;
    let own = tapes.make_tracks(by(), Joins::Own(Some(name("sweep"))), &[points()], 8).expect("made");
    tapes.close_runs(at(2_000)).expect("nothing records");
    tapes.take_back().expect("taken back");
    tapes.drop_unsaved_runs().expect("dropped");
    let state = tapes.captures().store().project().state();
    assert!(state.runs[&next].hidden && state.runs[&own.at.run].hidden, "dropped for good");
    assert!(!tapes.is_off(next) && !tapes.is_off(own.at.run));
    assert_eq!(stored::tape_items(&state).len(), 1, "the tape of the other one went with it");
    let again = Tapes::stored(tapes.captures().clone(), [7; 16]).expect("read again");
    assert_eq!(runs(&again), [kept]);
}

/// The app lists a new run at once, but not over an actor's own change of that tape, which its actor may still undo.
#[test]
fn tracks_made_after_an_extract_leave_its_undo() {
    let mut tapes = tapes();
    let first = finished(&mut tapes, 10).run;
    let second = made(&mut tapes);
    append(&mut tapes, &second, 20).expect("open");
    tapes.finish_made(second.at, MAKER, at(1_000)).expect("its maker finishes it");
    let track = TrackRef { run: second.at.run, track: second.tracks[0] };
    tapes.extract(by(), &[track], Some(name("kept"))).expect("extracted");
    let third = finished(&mut tapes, 30).run;
    tapes.undo(by()).expect("the third track");
    assert!(tapes.is_off(third));
    tapes.undo(by()).expect("the extract");
    assert_eq!(tapes.list().len(), 1, "both on one tape again");
    assert_eq!(runs(&tapes), [first, second.at.run]);
}

/// Makes a finished track as a version before SCR-8 did: the entry of its maker puts the tape's item.
fn made_before(tapes: &mut Tapes) -> RunId {
    let joined = tapes.room_for(&Joins::Gathering).expect("there is room");
    let mut capture = tapes.begin_run(None).expect("begun");
    let made = MadeTracks::add(&mut capture, MAKER, &[points()]).expect("a track");
    let mut run = Run::written((capture, tapes.captures().clock().key()), RunKind::Bench, at(0));
    run.made = Some(made);
    let placed = tapes.add_run(joined, Joins::Gathering, run);
    tapes.show_made(placed.run);
    let tape = tapes.tape(placed.tape).expect("its tape");
    let parts = Parts { id: tape.id(), name: tape.name(), gathers: tape.gathers() };
    let payload = stored::payload_of(parts, &listed(tape.runs(), None, |_| true)).expect("encoded");
    let mut item = None;
    let put = tapes.edit(by(), |_, entry| {
        let id = entry.item_id(0).ok_or(ItemError::ItemIds)?;
        item = Some(id);
        Ok(CallOwned::EditItems(EditItemsOwned {
            edits: vec![ItemEditOwned::Put(crate::item::item(id, payload))],
        }))
    });
    put.expect("put");
    let tape = tapes.tapes.iter_mut().find(|tape| tape.id() == placed.tape).expect("its tape");
    (tape.item, tape.stored) = (item, true);
    tapes.finish_made(placed, MAKER, at(1_000)).expect("its maker finishes it");
    placed.run
}

#[test]
fn tracks_of_an_older_version_open_and_their_undo_is_refused_as_before() {
    let mut tapes = tapes();
    let old = made_before(&mut tapes);
    let mut again = reopened(&mut tapes);
    assert_eq!(runs(&again), [old]);
    let refused = again.undo(by()).expect_err("the save put the tape again");
    assert!(matches!(refused, ItemError::TakeBack(_)), "it says why: {refused}");
    assert_eq!(runs(&again), [old], "nothing is lost");
    let new = finished(&mut again, 20).run;
    let mut again = reopened(&mut again);
    again.undo(by()).expect("the new one can be undone beside it");
    assert_eq!((runs(&again), again.is_off(new)), (vec![old], true));
}
