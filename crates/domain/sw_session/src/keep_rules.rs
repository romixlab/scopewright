//! The keep rules of the tracks (REC-27): a user item of the project per track that has one. A rule is an entry of the actor who set
//! it, and undoes like one. The store follows it while it records: what a rule let go of no undo brings back.

use crate::item::item;
use crate::items::{Editor, ItemError, edit_call, markers, new_item};
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{
    CallOwned, DeleteItem, EntryRef, ItemEditOwned, NamedByOwned, ProjectState, TypedItemOwned,
};
use sw_api_types::{LookupError, RunId, TimeRange, TrackId};
use sw_capture::eventfull_store::{KeepAsk, Kept, StoreError};
use sw_capture::{Actor, Tick, TickSpan};
use sw_items::keep_rule::{self, StoredKeepItemsOwned, TRACK_KEEP_RULE_PATH, TrackKeepRuleOwned};
use ww_api::prelude::SerializeShrinkWrapOwned as _;

impl Tapes {
    /// The rule of each track that has one.
    pub fn keep_rules(&self) -> BTreeMap<TrackId, TrackKeepRuleOwned> {
        // the newest of a track wins, where two copies of a project were brought together
        let state = self.captures().store().project().state();
        rules(&state).map(|(_, rule)| (rule.track, rule)).collect()
    }

    /// Sets `rule` on its track, in place of the one it had. [Self::follow_keep_rules] has the store take it.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn set_keep_rule(&mut self, by: Editor<'_>, rule: &TrackKeepRuleOwned) -> Result<EntryRef, ItemError> {
        let value = rule.to_ww_bytes_owned().map_err(ItemError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(TRACK_KEEP_RULE_PATH), value };
        let track = rule.track;
        self.edit(by, |model, at| {
            let mut had = items_of(&model.state, track);
            match had.pop() {
                None => new_item(at, Vec::new(), None, payload),
                Some(id) => {
                    let put = ItemEditOwned::Put(item(id, payload));
                    edit_call(core::iter::once(put).chain(had.into_iter().map(deleted)).collect())
                }
            }
        })
    }

    /// Takes the rule off `track`. [Self::follow_keep_rules] has the store let nothing more go.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when it has none, and whatever the store refuses the entry for.
    pub fn clear_keep_rule(&mut self, by: Editor<'_>, track: TrackId) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| -> Result<CallOwned, ItemError> {
            let had = items_of(&model.state, track);
            if had.is_empty() {
                return Err(ItemError::Lookup(LookupError::UnknownEntry));
            }
            edit_call(had.into_iter().map(deleted).collect())
        })
    }

    /// Has the tracks that are written now follow the rules as the project has them: after one was set, taken off or undone, and
    /// before a run begins.
    ///
    /// # Errors
    ///
    /// The first refusal of the store.
    pub fn follow_keep_rules(&self) -> Result<(), StoreError> {
        self.captures().keeps().follow(self.captures().store(), self.keep_rules())
    }

    /// The runs in which the rule of `track` is at work now: recorded, with the track in pieces of its own.
    pub fn keep_runs(&self, track: TrackId) -> Vec<RunId> {
        let store = self.captures().store();
        let runs = self.captures().keeps().runs_of(track).into_iter();
        runs.filter(|run| store.is_written(*run) && self.grows(*run)).collect()
    }

    /// Keeps `range` of `track` past its newest part for `by`, because of `why`, in the recording that runs; what came of it.
    /// `None` when no rule is at work on the track.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for, such as a run with all the stretches it may keep.
    pub fn keep_by_hand(
        &mut self,
        by: Editor<'_>,
        (track, range): (TrackId, TimeRange),
        why: Option<&str>,
    ) -> Result<Option<Kept>, ItemError> {
        let actor = self.writes_as(by);
        // past the last tick, also of an instant
        let span = (range.start.raw(), range.end.raw().max(range.start.raw().saturating_add(1)));
        let kept = self.keep_span(Some(actor), (track, span), why)?;
        if let Some(EntryRef::Project(entry)) = kept.as_ref().and_then(|kept| kept.entry) {
            self.note_unsaved(entry);
        }
        Ok(kept)
    }

    /// Keeps the data around the marker `id`, just set, on each track whose rule names markers. The app keeps it, so an undo of the
    /// marker leaves it.
    ///
    /// # Errors
    ///
    /// The first refusal of the store; the other tracks keep theirs.
    pub fn keep_marked(&mut self, id: EntryRef) -> Result<(), ItemError> {
        let rules = self.keep_rules().into_values();
        let asked: Vec<(TrackId, (i64, i64))> = rules.filter_map(|rule| Some((rule.track, margins(&rule)?))).collect();
        if asked.is_empty() {
            return Ok(());
        }
        let Some(marker) = markers(self.captures()).into_iter().find(|marker| marker.id == id) else {
            return Ok(());
        };
        let mut done = Ok(());
        for (track, (before, after)) in asked {
            for spot in &marker.spots {
                let (start, end) = (spot.range.start.raw(), spot.range.end.raw());
                let span = (start.saturating_sub(before), end.max(start).saturating_add(after).saturating_add(1));
                done = done.and(self.keep_span(None, (track, span), Some(&marker.name)).map(drop));
            }
        }
        done
    }

    /// Keeps the session times `from` up to `to` of `track` for `actor`, or the app for `None`.
    fn keep_span(
        &self,
        actor: Option<Actor>,
        (track, (from, to)): (TrackId, (i64, i64)),
        why: Option<&str>,
    ) -> Result<Option<Kept>, ItemError> {
        let Some(run) = self.keep_runs(track).pop() else { return Ok(None) };
        let place = self.captures().place_of(run).map_err(|error| ItemError::Tape(crate::TapeError::Capture(error)))?;
        let Some(place) = place else { return Ok(None) };
        let on_track = |time: i64| Tick(time.saturating_sub(place.shift.0));
        let Some(span) = TickSpan::new(on_track(from), on_track(to)) else { return Ok(None) };
        let ask = KeepAsk { span, by: NamedByOwned::Hand, item: None, why: why.map(str::to_owned) };
        let kept = self.captures().store().keep(actor, (run, track), ask).map_err(ItemError::Store)?;
        Ok(Some(kept))
    }
}

/// How much stays before and after a marker by `rule`; `None` when it names no markers.
fn margins(rule: &TrackKeepRuleOwned) -> Option<(i64, i64)> {
    let of_markers = rule.around.iter().filter(|around| matches!(around.items, StoredKeepItemsOwned::Markers));
    // a project may come from anyone: a margin below zero is none
    let margins = of_markers.map(|around| (around.before.get().max(0), around.after.get().max(0)));
    margins.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
}

fn deleted(id: EntryRef) -> ItemEditOwned {
    ItemEditOwned::Delete(DeleteItem { id })
}

/// The rules the project of `state` holds with their items, the oldest first.
fn rules(state: &ProjectState) -> impl Iterator<Item = (EntryRef, TrackKeepRuleOwned)> {
    state.items.iter().filter_map(|(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        keep_rule::read(&ty.krate.crate_id, &ty.path, value).map(|rule| (*id, rule))
    })
}

/// The items that hold a rule of `track`, the oldest first.
fn items_of(state: &ProjectState, track: TrackId) -> Vec<EntryRef> {
    rules(state).filter(|(_, rule)| rule.track == track).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_api_types::ActorId;
    use sw_capture::Captures;
    use sw_items::keep_rule::{StoredKeepAroundOwned, StoredKeepDisk, StoredKeepFull, StoredKeepHung};
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Nanos};

    const LINES: TrackId = TrackId(7);
    const SUPPLY: TrackId = TrackId(8);

    /// The session number `session` on the project file at `path`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    fn by() -> Editor<'static> {
        Editor { actor: ActorId(1), doer: doer("someone"), now: at(100) }
    }

    /// A rule that holds the newest `secs` seconds, and 2 s before and 3 s after each of `items`.
    fn rule(track: TrackId, secs: i64, items: StoredKeepItemsOwned) -> TrackKeepRuleOwned {
        let (before, after) = (Nanos::new(2_000_000_000), Nanos::new(3_000_000_000));
        TrackKeepRuleOwned {
            track,
            age: Some(Nanos::new(secs * 1_000_000_000)),
            bytes: None,
            wait_max: Count::new(1 << 20),
            kept_max: Count::new(1 << 20),
            around: MaxLen::new(vec![StoredKeepAroundOwned { items, on: None, before, after }]).expect("one"),
            hung: StoredKeepHung::DropAndTell,
            full: StoredKeepFull::KeepFirst,
            overview: true,
            disk: StoredKeepDisk::KeptWhileRecording,
        }
    }

    fn kept(tapes: &Tapes) -> Vec<TrackKeepRuleOwned> {
        tapes.keep_rules().into_values().collect()
    }

    #[test]
    fn a_rule_opens_again_with_the_project() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        assert!(kept(&tapes).is_empty(), "no track has one until one is set");
        let rules = [rule(LINES, 60, StoredKeepItemsOwned::Errors), rule(SUPPLY, 5, StoredKeepItemsOwned::Markers)];
        for rule in &rules {
            tapes.set_keep_rule(by(), rule).expect("set");
        }
        drop(tapes);
        assert_eq!(kept(&on(&path, 2)), rules);
    }

    #[test]
    fn a_track_has_one_rule_and_each_change_is_undone() {
        let mut tapes = Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16]);
        let (minute, second) = (rule(LINES, 60, StoredKeepItemsOwned::Errors), rule(LINES, 1, StoredKeepItemsOwned::Errors));
        tapes.set_keep_rule(by(), &minute).expect("set");
        tapes.set_keep_rule(by(), &second).expect("another");
        assert_eq!(kept(&tapes), [second], "in place of the first");
        tapes.undo(by()).expect("the second");
        assert_eq!(kept(&tapes), [minute.clone()]);
        tapes.clear_keep_rule(by(), LINES).expect("taken off");
        assert!(kept(&tapes).is_empty());
        tapes.undo(by()).expect("the taking off");
        assert_eq!(kept(&tapes), [minute], "back");
        let refused = tapes.clear_keep_rule(by(), SUPPLY);
        assert!(matches!(refused, Err(ItemError::Lookup(LookupError::UnknownEntry))), "refused: {refused:?}");
    }

    #[test]
    fn a_rule_says_how_much_stays_around_a_marker() {
        assert_eq!(margins(&rule(LINES, 60, StoredKeepItemsOwned::Markers)), Some((2_000_000_000, 3_000_000_000)));
        assert_eq!(margins(&rule(LINES, 60, StoredKeepItemsOwned::Errors)), None);
    }
}
