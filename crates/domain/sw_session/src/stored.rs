//! The tapes as a project stores them: a user item per tape (`sw_items::tape`), put when the session saves and read
//! when a project opens.

use crate::tape_error::TapeError;
use crate::tapes::{Tape, TapeKind};
use crate::who::WhoTrack;
use sw_api_types::eventfull_core::{
    CallOwned, DeleteItem, EntryRef, NewItemOwned, PutItemsOwned, TypeRefOwned, TypedItemOwned, UserItemOwned,
};
use sw_api_types::{SessionTime, TAPE_NAME_MAX};
use sw_capture::{CaptureError, Captures, RunPlace};
use sw_items::tape::{self as stored, NAME_MAX, TAPE_PATH, TapeOwned};
use sw_items::{ITEMS_CRATE, ITEMS_VERSION, WIRE};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_si::Nanos;

const _: () = assert!(NAME_MAX == TAPE_NAME_MAX, "a stored tape's name holds every name the session gives");

/// Puts `tape` as the project's item, its own when it has one, else a new one. Returns the item's id.
pub(crate) fn put(captures: &Captures, tape: &Tape) -> Result<EntryRef, TapeError> {
    let payload = TypedItemOwned {
        ty: type_ref(),
        value: stored_tape(tape).to_ww_bytes_owned().map_err(TapeError::Encode)?,
    };
    let store = captures.store();
    if let Some(id) = tape.item() {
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

/// The tapes the project stores, oldest first: those whose run it still holds. An item that does not decode, as one
/// of a later revision, is left out.
pub(crate) fn load(captures: &Captures) -> Result<Vec<Tape>, TapeError> {
    let store = captures.store();
    let state = store.project().state();
    let mut tapes = Vec::new();
    for (id, item) in &state.items {
        let ty = &item.payload.ty;
        if ty.krate.crate_id != ITEMS_CRATE || ty.path != TAPE_PATH {
            continue;
        }
        let Ok(tape) = TapeOwned::from_ww_bytes_owned(&item.payload.value) else {
            continue;
        };
        if !state.runs.get(&tape.run).is_some_and(|run| !run.hidden) {
            continue;
        }
        if tapes.len() >= crate::TAPES_MAX {
            return Err(TapeError::TooMany { max: crate::TAPES_MAX });
        }
        // A run that does not read shows as a tape without acts; a read of its acts says why.
        let who = store.read_run(tape.run).ok().and_then(|run| WhoTrack::of_run(&run));
        let kind = match tape.kind {
            stored::TapeKind::Recording => TapeKind::Recording,
            stored::TapeKind::Bench => TapeKind::Bench,
            stored::TapeKind::File => TapeKind::File,
            // a kind of a later revision: a tape all the same
            stored::TapeKind::Unknown(_) => TapeKind::Recording,
        };
        // TODO(PLAT-24): a run with no track names no clock; its tape stays where its own session put it.
        let place = captures.place_of(tape.run).map_err(TapeError::Capture)?;
        let place = place.unwrap_or_else(|| RunPlace::own(captures.clock().key()));
        let on_session = |at: Nanos<i64>| SessionTime::new(Nanos::new(at.get().saturating_add(place.shift.0)));
        let (start, end) = (on_session(tape.start), tape.end.map(on_session));
        tapes.push(Tape::stored((tape.run, kind), tape.name, (start, end, place), who, *id));
    }
    tapes.sort_by_key(Tape::start);
    Ok(tapes)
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

/// A user item `id` about the whole project, holding `payload`.
fn item(id: EntryRef, payload: TypedItemOwned) -> UserItemOwned {
    UserItemOwned { id, anchors: Vec::new(), parent: None, payload, based_on: None }
}

/// `tape` as the project stores it: on its run's clock.
fn stored_tape(tape: &Tape) -> TapeOwned {
    let on_run = |at: SessionTime| Nanos::new(at.raw().saturating_sub(tape.place().shift.0));
    TapeOwned {
        run: tape.id(),
        kind: match tape.kind() {
            TapeKind::Recording => stored::TapeKind::Recording,
            TapeKind::Bench => stored::TapeKind::Bench,
            TapeKind::File => stored::TapeKind::File,
        },
        name: tape.name().clone(),
        start: on_run(tape.start()),
        end: tape.end().map(on_run),
    }
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{act, all, at, doer, name, start};
    use crate::{TapeError, TapeKind, Tapes};
    use std::path::Path;
    use sw_capture::Captures;

    /// A session on the project file at `path`, its calls in session `session`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    /// A recorded tape renamed and a bench tape, both with acts, their runs closed and stored.
    fn two_tapes(tapes: &mut Tapes) {
        let first = start(tapes, at(10)).expect("a tape");
        tapes.record_act(&act(1, 15), doer("agent-a")).expect("an act");
        tapes.stop_recording(at(30)).expect("it recorded");
        tapes.rename(first, name("plug test")).expect("a tape of the session");
        tapes.record_act(&act(2, 40), doer("agent-b")).expect("an act on a bench tape");
        tapes.close_runs(at(50)).expect("nothing records");
        assert!(tapes.unstored(), "the tapes changed");
        tapes.store().expect("stored");
        assert!(!tapes.unstored(), "the items hold the tapes");
    }

    #[test]
    fn stored_tapes_open_again_with_their_names_spans_and_acts() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        two_tapes(&mut tapes);
        drop(tapes);
        let tapes = on(&path, 2);
        let listed: Vec<_> = tapes.list().iter().map(|t| (t.kind(), t.name().as_str(), t.start(), t.end())).collect();
        assert_eq!(
            listed,
            [
                (TapeKind::Recording, "plug test", at(10), Some(at(30))),
                (TapeKind::Bench, "tape-2", at(40), Some(at(50)))
            ]
        );
        assert!(!tapes.unstored(), "nothing changed since the open");
        let acts: Vec<_> = tapes.acts(all(), None, 10).iter().map(|a| a.actor.0).collect();
        assert_eq!(acts, [1, 2], "the acts read from the closed runs");
    }

    #[test]
    fn a_transfer_takes_the_stored_tapes_and_a_new_act_opens_a_new_tape() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let mut tapes = on(&dir.path().join("untitled.wwt"), 1);
        two_tapes(&mut tapes);
        let copy = tapes.captures().transfer(&dir.path().join("saved.wwt"), 1).expect("copied");
        drop(tapes);
        let mut tapes = Tapes::stored(copy, [1; 16]).expect("the stored tapes");
        assert_eq!(tapes.list().len(), 2, "both tapes");
        tapes.record_act(&act(1, 60), doer("agent-a")).expect("an act");
        assert_eq!(tapes.list().len(), 3, "a new bench tape");
        assert_eq!(tapes.list()[2].name().as_str(), "tape-3", "named after those stored");
        assert_eq!(tapes.acts(all(), Some(sw_api_types::ActorId(1)), 10).len(), 2, "old and new acts of the actor");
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
        assert_eq!(names, ["tape-2"]);
    }

    #[test]
    fn runs_do_not_close_while_a_recording_runs() {
        let mut tapes = Tapes::new(Captures::in_memory(crate::fixtures::clock([7; 16])).expect("a store in memory"), [7; 16]);
        start(&mut tapes, at(10)).expect("a tape");
        assert!(matches!(tapes.close_runs(at(20)), Err(TapeError::Recording)));
        assert_eq!(tapes.recording().map(|(_, since)| since), Some(at(10)), "the recording goes on");
    }
}
