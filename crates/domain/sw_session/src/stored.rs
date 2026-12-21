//! The tapes as a project stores them: a user item per tape (`sw_items::tape`), put when the session saves and read
//! when a project opens. An item of wire line w1.4 lists the tape's runs; one of w1.3 is a tape of one run.

use crate::run::{Run, RunKind};
use crate::tape::{RUNS_MAX, Tape};
use crate::tape_error::TapeError;
use crate::who::WhoTrack;
use sw_api_types::eventfull_core::{
    CallOwned, DeleteItem, EntryRef, NewItemOwned, ProjectState, PutItemsOwned, TypeRefOwned, TypedItemOwned, UserItemOwned,
};
use sw_api_types::{RunId, SessionTime, TAPE_NAME_MAX, TapeId};
use sw_capture::{CaptureError, Captures, RunPlace};
use sw_items::tape::{self as stored, FILE_NAME_MAX, FileDate, NAME_MAX, RunFileOwned, TAPE_PATH, TapeOwned, TapeRun};
use sw_items::{ITEMS_CRATE, ITEMS_VERSION, WIRE};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_si::Nanos;

const _: () = assert!(NAME_MAX == TAPE_NAME_MAX, "a stored tape's name holds every name the session gives");

/// Puts `tape` as the project's item, its own when it has one, else a new one. Returns the item's id.
pub(crate) fn put(captures: &Captures, tape: &Tape) -> Result<EntryRef, TapeError> {
    put_payload(captures, tape.item(), payload(tape)?)
}

/// Puts `payload` as an item about the whole project: item `had` when there is one, else a new one. Returns the
/// item's id.
pub(crate) fn put_payload(captures: &Captures, had: Option<EntryRef>, payload: TypedItemOwned) -> Result<EntryRef, TapeError> {
    let store = captures.store();
    if let Some(id) = had {
        store.call(CallOwned::PutItem(item(id, payload))).map_err(|e| TapeError::Capture(e.into()))?;
        return Ok(id);
    }
    let entry = store
        .call_made_as(captures.actor(), |_, at| {
            let id = at.item_id(0).ok_or(TapeError::ItemIds)?;
            Ok(CallOwned::PutItems(PutItemsOwned {
                items: vec![NewItemOwned { item: item(id, payload), credit: None }],
            }))
        })
        .map_err(|e| match e {
            sw_capture::eventfull_store::CallMadeError::Maker(e) => e,
            sw_capture::eventfull_store::CallMadeError::Store(e) => TapeError::Capture(e.into()),
        })?;
    entry.item_id(0).ok_or(TapeError::ItemIds)
}

/// Deletes the project's item `id` of a tape removed.
pub(crate) fn delete(captures: &Captures, id: EntryRef) -> Result<(), CaptureError> {
    captures.store().call(CallOwned::DeleteItem(DeleteItem { id }))?;
    Ok(())
}

/// `tape` as the payload of its item.
fn payload(tape: &Tape) -> Result<TypedItemOwned, TapeError> {
    let runs: Vec<&Run> = tape.runs().iter().collect();
    payload_of(Parts { id: tape.id(), name: tape.name(), gathers: tape.gathers() }, &runs)
}

/// What a stored tape holds besides its runs.
#[derive(Clone, Copy)]
pub(crate) struct Parts<'a> {
    /// Its id.
    pub(crate) id: TapeId,
    /// Its name.
    pub(crate) name: &'a MaxLen<String, TAPE_NAME_MAX>,
    /// Whether new runs join it.
    pub(crate) gathers: bool,
}

/// The payload of the item of a tape of `parts` and `runs`, at least one.
pub(crate) fn payload_of(parts: Parts<'_>, runs: &[&Run]) -> Result<TypedItemOwned, TapeError> {
    let value = stored_tape(parts, runs).to_ww_bytes_owned().map_err(TapeError::Encode)?;
    Ok(TypedItemOwned { ty: type_ref(), value })
}

/// A user item `id` about the whole project, holding `payload`.
pub(crate) fn item(id: EntryRef, payload: TypedItemOwned) -> UserItemOwned {
    UserItemOwned { id, anchors: Vec::new(), parent: None, payload, based_on: None }
}

/// The tapes the project stores, oldest first, each with the runs the project still holds. An item that does not
/// decode, as one of a later revision, is left out.
pub(crate) fn load(captures: &Captures) -> Result<Vec<Tape>, TapeError> {
    let state = captures.store().project().state();
    let found = tape_items(&state);
    if found.len() > sw_session_api::TAPES_MAX {
        return Err(TapeError::TooMany { max: sw_session_api::TAPES_MAX });
    }
    // A tape of w1.3 has no id: it takes the next one no tape of w1.4 holds.
    let mut next = found.iter().filter_map(|(_, tape)| tape.id).max().unwrap_or(0);
    let mut taken = std::collections::BTreeSet::new();
    let mut tapes = Vec::new();
    for (item, found) in found {
        let id = if let Some(id) = found.id.filter(|id| taken.insert(*id)) {
            id
        } else {
            next = next.saturating_add(1);
            next
        };
        let listed = runs_of(&found);
        let mut tape = Tape::new(TapeId(id), found.name.clone(), found.gathers);
        for run in listed {
            if let Some(mut run) = closed_run(captures, &state, &run)? {
                (run.file, run.dated) = file_of(&found, run.id());
                tape.push(run);
            }
        }
        if tape.runs.is_empty() {
            continue;
        }
        tape.item = Some(item);
        tape.stored = true;
        tapes.push(tape);
    }
    tapes.sort_by_key(Tape::start);
    Ok(tapes)
}

/// The tapes the project's items hold, by item id.
pub(crate) fn tape_items(state: &ProjectState) -> Vec<(EntryRef, TapeOwned)> {
    let mut found = Vec::new();
    for (id, item) in &state.items {
        let ty = &item.payload.ty;
        if ty.krate.crate_id != ITEMS_CRATE || ty.path != TAPE_PATH {
            continue;
        }
        if let Ok(tape) = TapeOwned::from_ww_bytes_owned(&item.payload.value) {
            found.push((*id, tape));
        }
    }
    found
}

/// The runs a stored tape lists: those of w1.4, or the one run of a tape of w1.3.
pub(crate) fn runs_of(tape: &TapeOwned) -> Vec<TapeRun> {
    if tape.id.is_some() {
        return tape.runs.iter().copied().take(RUNS_MAX).collect();
    }
    vec![TapeRun { run: tape.run, kind: tape.kind, start: tape.start, end: tape.end }]
}

/// The name of the file run `run` of stored tape `tape` read, where it lists one (FILE-4), and what dates the run
/// (FILE-13).
fn file_of(tape: &TapeOwned, run: RunId) -> (Option<MaxLen<String, FILE_NAME_MAX>>, Option<FileDate>) {
    let file = tape.files.iter().find(|file| file.run == run);
    (file.map(|file| file.name.clone()), file.and_then(|file| file.dated))
}

/// The run `run` as written before, placed on the session's clock, when the project holds it and shows it.
fn closed_run(captures: &Captures, state: &ProjectState, run: &TapeRun) -> Result<Option<Run>, TapeError> {
    if state.runs.get(&run.run).is_none_or(|held| held.hidden) {
        return Ok(None);
    }
    // A run that does not read shows without acts; a read of its acts says why.
    let who = captures.store().read_run(run.run).ok().and_then(|read| WhoTrack::of_run(&read));
    let kind = match run.kind {
        // a kind of a later revision: a recording all the same
        stored::TapeKind::Recording | stored::TapeKind::Unknown(_) => RunKind::Recording,
        stored::TapeKind::Bench => RunKind::Bench,
        stored::TapeKind::File => RunKind::File,
    };
    // TODO(PLAT-24): a run with no track names no clock; it stays where its own session put it.
    let place = captures.place_of(run.run).map_err(TapeError::Capture)?;
    let place = place.unwrap_or_else(|| RunPlace::own(captures.clock().key()));
    let on_session = |at: Nanos<i64>| SessionTime::new(Nanos::new(at.get().saturating_add(place.shift.0)));
    let span = (on_session(run.start), run.end.map(on_session));
    Ok(Some(Run::closed((run.run, place), kind, span, who)))
}

/// The type of the item: `sw_items::Tape` on the crate's stable line.
fn type_ref() -> TypeRefOwned {
    TypeRefOwned {
        bundle: Vec::new(),
        krate: ITEMS_VERSION.make_owned(),
        path: TAPE_PATH.into(),
        wire: Some(WIRE),
    }
}

/// A tape of `parts` and `runs` as the project stores it, each run on its own clock. The fields of w1.3 name its
/// first run, on that run's clock, so an older app shows that one.
fn stored_tape(parts: Parts<'_>, runs: &[&Run]) -> TapeOwned {
    let listed: Vec<TapeRun> = runs.iter().map(|run| stored_run(run)).collect();
    let first = listed.first().copied().expect("a tape has a run");
    let shift = runs.first().expect("a tape has a run").place().shift.0;
    let on_first = |at: SessionTime| Nanos::new(at.raw().saturating_sub(shift));
    let start = runs.iter().map(|run| run.start()).min().expect("a tape has a run");
    let end = runs
        .iter()
        .try_fold(None, |last: Option<SessionTime>, run| Some(last.max(Some(run.end()?))))
        .flatten();
    TapeOwned {
        run: first.run,
        kind: first.kind,
        name: parts.name.clone(),
        start: on_first(start),
        end: end.map(on_first),
        id: Some(parts.id.0),
        runs: MaxLen::new(listed).expect("a tape holds at most RUNS_MAX runs"),
        gathers: parts.gathers,
        files: MaxLen::new(runs.iter().filter_map(|run| run_file(run)).collect()).expect("a tape holds at most RUNS_MAX runs"),
    }
}

/// The name of the file `run` read, as a stored tape lists it.
fn run_file(run: &Run) -> Option<RunFileOwned> {
    Some(RunFileOwned { run: run.id(), name: run.file.clone()?, dated: run.dated })
}

/// `run` as a stored tape lists it: on its own clock.
fn stored_run(run: &Run) -> TapeRun {
    let on_run = |at: SessionTime| Nanos::new(at.raw().saturating_sub(run.place().shift.0));
    TapeRun {
        run: run.id(),
        kind: match run.kind() {
            RunKind::Recording => stored::TapeKind::Recording,
            RunKind::Bench => stored::TapeKind::Bench,
            RunKind::File => stored::TapeKind::File,
        },
        start: on_run(run.start()),
        end: run.end().map(on_run),
    }
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{act, all, at, doer, name, start, start_on};
    use crate::{Joins, RunKind, TapeError, Tapes};
    use std::path::Path;
    use sw_api_types::eventfull_core::{CallOwned, TypedItemOwned};
    use sw_capture::Captures;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned;

    /// A session on the project file at `path`, its calls in session `session`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    /// Tape 1 renamed, of a recording and a bench run, and a tape of its own, all with acts, closed and stored.
    fn two_tapes(tapes: &mut Tapes) {
        let first = start(tapes, at(10)).expect("a run");
        tapes.record_act(&act(1, 15), doer("agent-a")).expect("an act");
        tapes.stop_recording(at(30)).expect("it recorded");
        tapes.rename(first.tape, name("plug test")).expect("a tape of the session");
        tapes.record_act(&act(2, 40), doer("agent-b")).expect("an act on a bench run");
        start_on(tapes, at(50), Joins::Own(Some(name("sdr")))).expect("a tape of its own");
        tapes.record_act(&act(2, 55), doer("agent-b")).expect("an act on it");
        tapes.stop_recording(at(60)).expect("it recorded");
        tapes.close_runs(at(70)).expect("nothing records");
        assert!(tapes.unstored(), "the tapes changed");
        tapes.store().expect("stored");
        assert!(!tapes.unstored(), "the items hold the tapes");
    }

    /// Each tape's name, whether it gathers, and its runs' kinds and spans.
    type Listed = Vec<(String, bool, Vec<(RunKind, i64, Option<i64>)>)>;

    fn listed(tapes: &Tapes) -> Listed {
        let runs = |tape: &crate::Tape| tape.runs().iter().map(|r| (r.kind(), r.start().raw(), r.end().map(|e| e.raw()))).collect();
        tapes.list().iter().map(|t| (t.name().as_str().to_owned(), t.gathers(), runs(t))).collect()
    }

    #[test]
    fn stored_tapes_open_again_with_their_runs_names_and_acts() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        two_tapes(&mut tapes);
        let before = listed(&tapes);
        drop(tapes);
        let tapes = on(&path, 2);
        assert_eq!(
            listed(&tapes),
            [
                (
                    "plug test".to_owned(),
                    true,
                    vec![(RunKind::Recording, 10, Some(30)), (RunKind::Bench, 40, Some(50))]
                ),
                ("sdr".to_owned(), false, vec![(RunKind::Recording, 50, Some(60))]),
            ]
        );
        assert_eq!(listed(&tapes), before, "as they were saved");
        assert!(!tapes.unstored(), "nothing changed since the open");
        let acts: Vec<_> = tapes.acts(all(), None, 10).iter().map(|a| a.actor.0).collect();
        assert_eq!(acts, [1, 2, 2], "the acts read from the closed runs");
    }

    #[test]
    fn a_transfer_takes_the_stored_tapes_and_a_new_act_joins_the_gathering_tape() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let mut tapes = on(&dir.path().join("untitled.wwt"), 1);
        two_tapes(&mut tapes);
        let copy = tapes.captures().transfer(&dir.path().join("saved.wwt"), 1).expect("copied");
        drop(tapes);
        let mut tapes = Tapes::stored(copy, [1; 16]).expect("the stored tapes");
        assert_eq!(tapes.list().len(), 2, "both tapes");
        let next = tapes.record_act(&act(1, 80), doer("agent-a")).expect("an act");
        assert_eq!(tapes.list().len(), 2, "no new tape");
        assert_eq!(next.at.tape, tapes.list()[0].id(), "a new run of tape 1");
        assert_eq!(tapes.list()[0].runs().len(), 3);
        assert_eq!(tapes.acts(all(), Some(sw_api_types::ActorId(1)), 10).len(), 2, "old and new acts of the actor");
    }

    #[test]
    fn a_tape_of_the_older_line_opens_as_a_tape_of_one_run() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("old.wwt");
        let mut tapes = on(&path, 1);
        tapes.record_act(&act(1, 10), doer("agent-a")).expect("an act");
        tapes.close_runs(at(20)).expect("nothing records");
        tapes.store().expect("stored");
        // As an app of w1.3 stored it: the fields it knew, the rest at their defaults.
        let item = tapes.list()[0].item().expect("stored");
        let state = tapes.captures().store().project().state();
        let (_, mut old) = super::tape_items(&state).pop().expect("the tape's item");
        (old.id, old.runs, old.gathers) = (None, ww_api::prelude::MaxLen::new(Vec::new()).expect("empty"), false);
        let value = old.to_ww_bytes_owned().expect("encoded");
        let put = CallOwned::PutItem(super::item(item, TypedItemOwned { ty: super::type_ref(), value }));
        tapes.captures().store().call(put).expect("put");
        drop(tapes);
        let mut tapes = on(&path, 2);
        assert_eq!(listed(&tapes), [("tape-1".to_owned(), false, vec![(RunKind::Bench, 10, Some(20))])]);
        let next = tapes.record_act(&act(1, 30), doer("agent-a")).expect("an act");
        assert_eq!(tapes.list().len(), 2, "a new tape gathers the session's runs");
        assert_eq!(tapes.tape(next.at.tape).map(|t| t.name().as_str().to_owned()), Some("tape-2".to_owned()));
    }

    #[test]
    fn a_removed_tape_leaves_the_project() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        two_tapes(&mut tapes);
        let first = tapes.list()[0].id();
        tapes.remove(first).expect("removed");
        drop(tapes);
        let tapes = on(&path, 2);
        let names: Vec<_> = tapes.list().iter().map(|t| t.name().as_str().to_owned()).collect();
        assert_eq!(names, ["sdr"]);
    }

    #[test]
    fn runs_do_not_close_while_a_recording_runs() {
        let mut tapes = Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16]);
        start(&mut tapes, at(10)).expect("a run");
        assert!(matches!(tapes.close_runs(at(20)), Err(TapeError::Recording)));
        assert_eq!(tapes.recording().map(|(_, since)| since), Some(at(10)), "the recording goes on");
    }
}
