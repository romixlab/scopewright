//! Imports shown by one entry, taken back and brought back.

use super::{Arrived, FileImport, Import, ImportRun};
use crate::fixtures::{at, clock, doer, name};
use crate::items::{Editor, ItemError};
use crate::{Joins, TapeError, Tapes};
use std::num::{NonZeroU16, NonZeroU32};
use sw_api_types::eventfull_core::{EntryRef, ProjectState};
use sw_api_types::{ActorId, RunId, SessionTime};
use sw_capture::eventfull_store::{CloseAs, RunOptions, SeriesChain, describe};
use sw_capture::{Captures, SeriesTrack, Tick, TickSpan, TrackHints, is_taken_off};
use sw_items::tape::FileDate;
use ww_api::prelude::MaxLen;
use ww_si::Magnitude;
use ww_tape::Element;

/// Samples a second of every file here: one a nanosecond is too many for a series, so a file lasts whole microseconds.
const RATE: NonZeroU32 = NonZeroU32::new(1_000_000).expect("not 0");

fn tapes() -> Tapes {
    Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
}

fn by() -> Editor<'static> {
    Editor { actor: ActorId(5), doer: doer("claude-code#1"), now: at(0) }
}

/// The span of a file of `len` ns on its own clock.
fn own(len: i64) -> TickSpan {
    TickSpan::new(Tick(0), Tick(len)).expect("a span")
}

/// Writes `run` as an import does: whole, and kept back. Its file is called `file` and lasts `len` ns.
fn written(import: &FileImport, run: ImportRun, (file, len): (&str, i64)) -> Arrived {
    let store = import.captures().store();
    let options = RunOptions { kept_back: true, put: None, ..run.options };
    let mut writer = store.begin_run(&run.record, options).expect("begun");
    let clock = writer.add_clock(&run.clock).expect("its clock");
    let shape = SeriesTrack {
        label: "Sound",
        dimensions: &[("file", file)],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: RATE,
        scale: Magnitude::ONE,
    };
    let ticks = run.clock.ticks_per_second().expect("it counts time");
    let def = shape.def(writer.next_track_number().expect("a number"), clock, ticks);
    let track = describe::track_def_id(&def);
    writer.hint(track, TrackHints::default()).expect("placed");
    drop(writer.add_series_track(&def, Tick(0), None, SeriesChain::Own).expect("a track"));
    writer.close(CloseAs::Closed).expect("closed");
    Arrived { run: run.run, tracks: vec![track], span: own(len), layer: false }
}

/// Takes the file `file` in from `start`, `len` ns long.
fn taken(tapes: &mut Tapes, file: &str, (start, len): (SessionTime, i64)) -> RunId {
    let (import, run) = tapes.begin_import(&Joins::Gathering, None, start).expect("begun");
    let new = written(&import, run, (file, len));
    let brought = Import { file: MaxLen::new(file.to_owned()).ok(), ..Import::default() };
    tapes.finish_import(by(), import, (new, Joins::Gathering, brought)).expect("shown").run.run
}

/// The runs on every tape, in order.
fn runs(tapes: &Tapes) -> Vec<RunId> {
    tapes.list().iter().flat_map(|tape| tape.runs().iter().map(crate::Run::id)).collect()
}

fn state(tapes: &Tapes) -> ProjectState {
    tapes.captures().store().project().state().clone()
}

/// The project read again from its store, as after a restart.
fn reopened(tapes: &mut Tapes) -> Tapes {
    tapes.store().expect("stored");
    Tapes::stored(tapes.captures().clone(), [7; 16]).expect("read again")
}

#[test]
fn one_undo_takes_an_import_back_and_one_redo_brings_it() {
    let mut tapes = tapes();
    let run = taken(&mut tapes, "a.wav", (at(10_000), 20_000));
    let tape = tapes.list().first().expect("one tape").id();
    assert_eq!(runs(&tapes), [run]);
    tapes.undo(by()).expect("undone");
    assert!(tapes.list().is_empty(), "no tape is left");
    assert!(is_taken_off(&state(&tapes), run) && tapes.is_off(run));
    tapes.redo(by()).expect("done again");
    let held = tapes.list().first().expect("its tape");
    let back = held.run(run).expect("its run");
    assert_eq!((held.id(), held.name().as_str()), (tape, "tape-1"), "the same tape");
    assert_eq!((back.start(), back.end(), back.file()), (at(10_000), Some(at(30_000)), Some("a.wav")));
}

#[test]
fn an_import_undone_comes_back_after_the_project_was_opened_again() {
    let mut tapes = tapes();
    let first = taken(&mut tapes, "a.wav", (at(10_000), 20_000));
    let next = taken(&mut tapes, "b.wav", (at(50_000), 20_000));
    tapes.undo(by()).expect("undone");
    let mut again = reopened(&mut tapes);
    again.take_back_left_over();
    assert_eq!((runs(&again), again.is_off(next)), (vec![first], true));
    again.redo(by()).expect("done again");
    assert_eq!(runs(&again), [first, next]);
    assert_eq!(again.run(next).and_then(|(_, run)| run.file()), Some("b.wav"));
    again.undo(by()).expect("undone");
    again.undo(by()).expect("and the first");
    let mut again = reopened(&mut again);
    assert!(again.list().is_empty(), "no run is shown");
    again.redo(by()).expect("done again");
    assert_eq!(runs(&again), [first], "a tape without a run on it is remembered too");
}

#[test]
fn a_rename_and_a_save_between_an_import_and_its_undo_stay() {
    let mut tapes = tapes();
    let run = taken(&mut tapes, "a.wav", (at(10_000), 20_000));
    let tape = tapes.list().first().expect("one tape").id();
    tapes.rename(tape, name("morning")).expect("renamed");
    tapes.store().expect("stored");
    tapes.undo(by()).expect("undone");
    assert!(tapes.list().is_empty());
    tapes.store().expect("stored");
    tapes.redo(by()).expect("done again");
    let held = tapes.list().first().expect("its tape");
    assert_eq!((held.id(), held.name().as_str(), held.runs().len()), (tape, "morning", 1));
    assert_eq!(runs(&reopened(&mut tapes)), [run]);
}

/// Until 0.37 a file removed from the timeline had its run hidden for good. A project of then opens without it, and
/// nothing brings it back.
#[test]
fn a_file_removed_by_an_older_version_stays_away() {
    let mut tapes = tapes();
    let gone = taken(&mut tapes, "a.wav", (at(10_000), 20_000));
    let kept = taken(&mut tapes, "b.wav", (at(50_000), 20_000));
    tapes.drop_run(gone).expect("dropped as it was then");
    let mut again = reopened(&mut tapes);
    again.take_back_left_over();
    assert_eq!((runs(&again), again.is_off(gone)), (vec![kept], false));
    again.undo(by()).expect("the import of the other file");
    assert!(again.undo(by()).is_err(), "the import of a run that is gone is refused");
    assert_eq!(runs(&again), []);
    again.redo(by()).expect("done again");
    assert_eq!(runs(&again), [kept]);
}

#[test]
fn a_file_run_written_anew_takes_the_place_of_the_old_one() {
    let mut tapes = tapes();
    let (import, run) = tapes.begin_import(&Joins::Gathering, None, at(10_000)).expect("begun");
    let new = written(&import, run, ("a.wav", 20_000));
    let brought = Import {
        file: MaxLen::new("a.wav".to_owned()).ok(),
        dated: Some(FileDate::Modified),
        ..Import::default()
    };
    let old = tapes.finish_import(by(), import, (new, Joins::Gathering, brought)).expect("shown").run.run;
    let next = taken(&mut tapes, "b.wav", (at(40_000), 10_000));

    let (mut import, run) = tapes.begin_import(&Joins::Gathering, None, at(60_000)).expect("begun");
    let copy = tapes.import_copy(&mut import, old, (None, at(10_000))).expect("a copy");
    let copy_run = copy.run;
    let copies = [written(&import, copy, ("a.wav", 20_000))];
    let new = written(&import, run, ("c.wav", 10_000));
    assert_eq!(runs(&tapes), [old, next], "nothing is replaced before the end");
    let brought = Import { copies: &copies, ..Import::default() };
    let placed = tapes.finish_import(by(), import, (new, Joins::Gathering, brought)).expect("replaced").run.run;

    let tape = tapes.list().first().expect("one tape");
    let told: Vec<_> = tape.runs().iter().map(|run| (run.id(), run.start(), run.end(), run.file(), run.dated())).collect();
    let copied = (copy_run, at(10_000), Some(at(30_000)), Some("a.wav"), Some(FileDate::Modified));
    let kept = (next, at(40_000), Some(at(50_000)), Some("b.wav"), None);
    assert_eq!(told, [copied, kept, (placed, at(60_000), Some(at(70_000)), None, None)], "in its place");
    assert!(is_taken_off(&state(&tapes), old), "the old run is off the timeline");

    tapes.undo(by()).expect("undone");
    assert_eq!(runs(&tapes), [old, next], "the replaced run is back, and what was written is off");
    let held = tapes.run(old).map(|(_, run)| (run.start(), run.file(), run.dated()));
    assert_eq!(held, Some((at(10_000), Some("a.wav"), Some(FileDate::Modified))));
    let mut again = reopened(&mut tapes);
    again.redo(by()).expect("done again");
    assert_eq!(runs(&again), [copy_run, next, placed]);
}

#[test]
fn copies_of_file_runs_replace_all_or_none() {
    let mut tapes = tapes();
    let kept = taken(&mut tapes, "a.wav", (at(10_000), 20_000));
    let gone = taken(&mut tapes, "b.wav", (at(40_000), 20_000));
    let (mut import, run) = tapes.begin_import(&Joins::Gathering, None, at(90_000)).expect("begun");
    let unknown = tapes.import_copy(&mut import, RunId { record: [9; 16], nonce: 9 }, (None, at(0)));
    assert!(matches!(unknown, Err(TapeError::Unknown)), "a run the session does not hold: {unknown:?}");
    let copies = [(kept, "a.wav"), (gone, "b.wav")].map(|(old, file)| {
        let copy = tapes.import_copy(&mut import, old, (None, at(0))).expect("a copy");
        written(&import, copy, (file, 20_000))
    });
    let new = written(&import, run, ("c.wav", 10_000));
    // the person removes a file while it is written anew
    tapes.remove_file_run(by(), gone).expect("removed");
    let brought = Import { copies: &copies, ..Import::default() };
    let refused = tapes.finish_import(by(), import, (new, Joins::Gathering, brought));
    assert!(matches!(refused, Err(ItemError::Tape(TapeError::Unknown))), "{refused:?}");
    assert_eq!(runs(&tapes), [kept], "the run held is kept");
    assert!(!is_taken_off(&state(&tapes), kept), "and shown");
    tapes.undo(by()).expect("the removal");
    assert_eq!(runs(&tapes), [kept, gone]);
}

#[test]
fn a_file_removed_comes_back_by_an_undo() {
    let mut tapes = tapes();
    let first = taken(&mut tapes, "a.wav", (at(10_000), 20_000));
    let next = taken(&mut tapes, "b.wav", (at(50_000), 20_000));
    let entry: Option<EntryRef> = tapes.remove_file_run(by(), first).expect("removed");
    assert!(entry.is_some(), "an entry of the caller");
    assert_eq!(runs(&tapes), [next]);
    let mut again = reopened(&mut tapes);
    again.undo(by()).expect("undone");
    assert_eq!(runs(&again), [first, next]);
    let refused = again.remove_file_run(by(), RunId { record: [5; 16], nonce: 9 });
    assert!(matches!(refused, Err(ItemError::Tape(TapeError::Unknown))), "{refused:?}");
}

#[test]
fn an_import_into_a_store_left_behind_shows_nothing() {
    let mut tapes = tapes();
    let (import, run) = tapes.begin_import(&Joins::Gathering, None, at(10_000)).expect("begun");
    let new = written(&import, run, ("a.wav", 20_000));
    let mut other = self::tapes();
    let refused = other.finish_import(by(), import, (new, Joins::Gathering, Import::default()));
    assert!(matches!(refused, Err(ItemError::Tape(TapeError::Moved))), "{refused:?}");
    assert!(other.list().is_empty() && tapes.list().is_empty(), "no tape");
}

#[test]
fn an_import_dropped_takes_its_place_back() {
    let mut tapes = tapes();
    let (import, run) = tapes.begin_import(&Joins::Gathering, None, at(10_000)).expect("begun");
    let clock = run.clock.key();
    assert!(tapes.captures().placement().place(clock).is_some(), "its clock stands on the session's");
    drop(import);
    assert_eq!(tapes.captures().placement().place(clock), None);
    assert!(tapes.list().is_empty(), "no tape");
}
