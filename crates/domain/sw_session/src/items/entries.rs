//! The scripts tied to places of a project's timeline (SCR-13): put, changed, read and taken out as user items.

// TODO(SCR-13): keep the scripts that a project carries for its entries.

use super::read::range;
use super::{ArgumentError, Editor, ItemError, Placed, ThreadError, edit_call, new_item, place::Spot, placed, put_call, user_item};
use crate::tapes::Tapes;
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::eventfull_core::{AnchorOwned, DeleteItem, ItemEditOwned, OnOwned, ProjectModel, TypedItemOwned, UserItemOwned};
use sw_api_types::{EntryRef, LookupError, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_items::check_source::{self, CHECK_SOURCE_PATH, CheckSourceOwned};
use sw_items::project_script::{SCRIPT_NAME_MAX, StoredScriptOwned};
use sw_items::script_entry::{self, SCRIPT_ENTRY_PATH, ScriptEntryOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

/// A script tied to a place, as its project holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryShown {
    /// Its id.
    pub id: EntryRef,
    /// The edit that made it what it is.
    pub version: EntryRef,
    /// Where it is on the session's timeline: a moment starts and ends at its time. `None` when it is on no clock placed.
    pub range: Option<TimeRange>,
    /// The track it sits on; `None` for one at a time or over a range of times, and once no tape holds its track.
    pub track: Option<TrackRef>,
    /// The track it was put on, whether a tape holds it or not.
    pub on: Option<TrackId>,
    /// Which script, and when it runs.
    pub entry: ScriptEntryOwned,
    /// What makes the track, for a check on the lane of an analysis.
    pub source: Option<CheckSourceOwned>,
}

/// A change of an entry: what it says, where it is, or both.
#[derive(Clone, Debug, Default)]
pub struct EntryEdit {
    /// What it says from now on; `None` leaves it.
    pub entry: Option<ScriptEntryOwned>,
    /// Where it goes; `None` leaves it.
    pub to: Option<TargetOwned>,
    /// What makes the track it is on from now on, none for a track of a tape; `None` leaves it.
    pub source: Option<Option<CheckSourceOwned>>,
}

/// The children of the entries that say what a check reads, by entry: each its id and what it says.
type Sources = BTreeMap<EntryRef, (EntryRef, CheckSourceOwned)>;

impl Tapes {
    /// Every entry of the project this version reads, by time, those without a place last.
    pub fn entries(&self) -> Vec<EntryShown> {
        let (project, placement) = (self.captures().store().project(), self.captures().placement());
        let items = project.user_items();
        let mut sources = sources(items.iter().map(|(item, _)| item));
        let shown = |(item, version): (UserItemOwned, EntryRef)| {
            let entry = read(&item.payload)?;
            let anchor = item.anchors.first();
            Some(EntryShown {
                id: item.id,
                version,
                range: anchor.and_then(|anchor| range(&placement, anchor)),
                track: anchor.and_then(|anchor| self.track_of(anchor)),
                on: anchor.and_then(on_track),
                entry,
                source: sources.remove(&item.id).map(|(_, source)| source),
            })
        };
        let mut entries: Vec<_> = items.into_iter().filter_map(shown).collect();
        entries.sort_by_key(|entry| (entry.range.is_none(), entry.range.map(|range| range.start), entry.id));
        entries
    }

    /// The track `anchor` is on: in the run it lies over, else in the first one that has it.
    fn track_of(&self, anchor: &AnchorOwned) -> Option<TrackRef> {
        let id = on_track(anchor)?;
        match self.targets_of(std::slice::from_ref(anchor)).pop()?? {
            TargetOwned::Track(track) | TargetOwned::Stretch { track, .. } => Some(track),
            _ => self.first_of(id),
        }
    }

    /// Puts the script `entry` names at `target`: a time, a range of times, or a stretch of a track.
    ///
    /// # Errors
    ///
    /// [ItemError] when the target is none of these or the project refuses the entry.
    pub fn put_entry(&mut self, by: Editor<'_>, target: &TargetOwned, entry: &ScriptEntryOwned) -> Result<Placed, ItemError> {
        let (payload, spot) = (payload(entry)?, self.entry_spot(target, by)?);
        let clock = self.captures().saved_clock();
        let entry = self.edit(by, |model, at| new_item(at, vec![spot.anchor(model, (by.now, clock))?], None, payload))?;
        placed(entry)
    }

    /// Puts the check `entry` over `range` of `track`, a lane that an analysis made: `source` says what makes it. The caller
    /// knows the lane, which no tape holds.
    ///
    /// # Errors
    ///
    /// [ItemError] for a range that ends before it starts, and when the project refuses the entry.
    pub fn put_lane_check(
        &mut self,
        by: Editor<'_>,
        (track, range): (TrackId, TimeRange),
        (entry, source): (&ScriptEntryOwned, &CheckSourceOwned),
    ) -> Result<Placed, ItemError> {
        let (payload, source) = (payload(entry)?, source_payload(source)?);
        let spot = Spot::of_lane(track, range)?;
        let clock = self.captures().saved_clock();
        let entry = self.edit(by, |model, at| {
            let check = user_item((at, 0), vec![spot.anchor(model, (by.now, clock))?], None, payload)?;
            let child = user_item((at, 1), Vec::new(), Some(check.id), source)?;
            Ok(put_call(vec![check, child]))
        })?;
        placed(entry)
    }

    /// Notes what makes the lanes of `checks` from now on, in one edit.
    ///
    /// # Errors
    ///
    /// [ArgumentError::NoItems] for an empty list, [ItemError::Lookup] for an item that is no entry of the project.
    pub fn note_sources(&mut self, by: Editor<'_>, checks: &[(EntryRef, CheckSourceOwned)]) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, at| {
            let held_now = sources(model.state.items.values());
            let put = |(k, (id, source)): (usize, &(EntryRef, CheckSourceOwned))| {
                held(model, *id)?;
                source_edit(((at, k), *id), &held_now, source)
            };
            edit_call(checks.iter().enumerate().map(put).collect::<Result<_, _>>()?)
        })
    }

    /// Puts `scripts` and an entry over each of `stretches` as the app's own, for a project the app makes with a tour: no undo
    /// meets them, and they are no unsaved changes. `now` is when.
    ///
    /// # Errors
    ///
    /// As [Self::bring_in] and [Self::put_entry]; what was put before stays then.
    pub fn bring_tour(
        &mut self,
        scripts: &[(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)],
        stretches: &[(TimeRange, ScriptEntryOwned)],
        now: SessionTime,
    ) -> Result<(), ItemError> {
        self.bring_own(scripts)?;
        let (app, clock) = (self.captures().actor(), self.captures().saved_clock());
        for (range, entry) in stretches {
            let (payload, spot) = (payload(entry)?, self.spot(&TargetOwned::Range(*range), now)?);
            let put = |model: &ProjectModel, at| new_item(at, vec![spot.anchor(model, (now, clock))?], None, payload);
            self.captures().store().call_made_as(app, put)?;
        }
        Ok(())
    }

    /// Makes `edit` of the entry `id` read as `base`; the edit that did it.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] for an item that is no entry of the project. [ThreadError::Conflict] when it changed since
    /// `base`.
    pub fn change_entry(&mut self, by: Editor<'_>, (id, base): (EntryRef, EntryRef), edit: EntryEdit) -> Result<EntryRef, ItemError> {
        let payload = edit.entry.as_ref().map(payload).transpose()?;
        let is_lane = matches!(edit.source, Some(Some(_)));
        let spot = |target: &TargetOwned| match target {
            TargetOwned::Stretch { track, range } if is_lane => Spot::of_lane(track.track, *range),
            other => self.entry_spot(other, by),
        };
        let spot = edit.to.as_ref().map(spot).transpose()?;
        let clock = self.captures().saved_clock();
        self.edit(by, |model, at| {
            let mut item = held(model, id)?.clone();
            if model.item_version(id) != Some(base) {
                return Err(ItemError::Thread(ThreadError::Conflict));
            }
            if let Some(payload) = payload {
                item.payload = payload;
            }
            if let Some(spot) = spot {
                item.anchors = vec![spot.anchor(model, (by.now, clock))?];
            }
            let mut edits = vec![ItemEditOwned::Put(item)];
            if let Some(source) = edit.source {
                edits.extend(source_change(model, (at, id), source.as_ref())?);
            }
            edit_call(edits)
        })
    }

    /// Takes the entries `ids` out of the project, in one edit or not at all.
    ///
    /// # Errors
    ///
    /// [ArgumentError::NoItems] for an empty list, [ItemError::Lookup] for an item that is no entry of the project.
    pub fn remove_entries(&mut self, by: Editor<'_>, ids: &[EntryRef]) -> Result<EntryRef, ItemError> {
        let ids: BTreeSet<EntryRef> = ids.iter().copied().collect();
        self.edit(by, |model, _| {
            let delete = |id: &EntryRef| held(model, *id).map(|_| ItemEditOwned::Delete(DeleteItem { id: *id }));
            edit_call(ids.iter().map(delete).collect::<Result<_, _>>()?)
        })
    }

    /// The spot of `target`, where an entry may be.
    fn entry_spot(&self, target: &TargetOwned, by: Editor<'_>) -> Result<Spot, ItemError> {
        match target {
            TargetOwned::Time(_) | TargetOwned::Range(_) | TargetOwned::Stretch { .. } => self.spot(target, by.now),
            _ => Err(ItemError::Argument(ArgumentError::UnknownTarget)),
        }
    }
}

/// The entry `payload` holds.
fn read(payload: &TypedItemOwned) -> Option<ScriptEntryOwned> {
    script_entry::read(&payload.ty.krate.crate_id, &payload.ty.path, &payload.value)
}

/// The track `anchor` is on.
fn on_track(anchor: &AnchorOwned) -> Option<TrackId> {
    match anchor.on {
        OnOwned::Track(id) => Some(id),
        _ => None,
    }
}

/// What the children among `items` say that checks read.
fn sources<'a>(items: impl Iterator<Item = &'a UserItemOwned>) -> Sources {
    let source = |item: &UserItemOwned| {
        let TypedItemOwned { ty, value } = &item.payload;
        Some((item.parent?, (item.id, check_source::read(&ty.krate.crate_id, &ty.path, value)?)))
    };
    items.filter_map(source).collect()
}

/// The edit, second of the entry `at`, after which the check `id` reads `source`, or a recording where that is `None`; `None`
/// for one that reads a recording already.
fn source_change(
    model: &ProjectModel,
    (at, id): (EntryRef, EntryRef),
    source: Option<&CheckSourceOwned>,
) -> Result<Option<ItemEditOwned>, ItemError> {
    let held_now = sources(model.state.items.values());
    match source {
        Some(source) => source_edit(((at, 1), id), &held_now, source).map(Some),
        None => Ok(held_now.get(&id).map(|(child, _)| ItemEditOwned::Delete(DeleteItem { id: *child }))),
    }
}

/// The edit that lets the check `id` read `source`, number `k` of the entry `at`: over the child it has among `held_now`,
/// else a new one.
fn source_edit(
    ((at, k), id): ((EntryRef, usize), EntryRef),
    held_now: &Sources,
    source: &CheckSourceOwned,
) -> Result<ItemEditOwned, ItemError> {
    let new = user_item((at, k), Vec::new(), Some(id), source_payload(source)?)?;
    Ok(ItemEditOwned::Put(match held_now.get(&id) {
        Some((child, _)) => UserItemOwned { id: *child, ..new },
        None => new,
    }))
}

fn source_payload(source: &CheckSourceOwned) -> Result<TypedItemOwned, ItemError> {
    let value = source.to_ww_bytes_owned().map_err(ItemError::Encode)?;
    Ok(TypedItemOwned { ty: sw_items::type_ref_owned(CHECK_SOURCE_PATH), value })
}

/// The entry `id` of the project.
fn held(model: &ProjectModel, id: EntryRef) -> Result<&UserItemOwned, ItemError> {
    let item = model.state.items.get(&id).filter(|item| read(&item.payload).is_some());
    item.ok_or(ItemError::Lookup(LookupError::UnknownEntry))
}

fn payload(entry: &ScriptEntryOwned) -> Result<TypedItemOwned, ItemError> {
    let value = entry.to_ww_bytes_owned().map_err(ItemError::Encode)?;
    Ok(TypedItemOwned { ty: sw_items::type_ref_owned(SCRIPT_ENTRY_PATH), value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{act, at, clock, doer};
    use sw_api_types::ActorId;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_capture::Captures;
    use sw_items::project_script::ScriptPurpose;
    use sw_items::script_entry::{EntryPasses, EntryRuns, EntryWays};

    const BY: ActorId = ActorId(1);

    fn by() -> Editor<'static> {
        Editor { actor: BY, doer: doer("anna"), now: at(100) }
    }

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    fn script(script: u32) -> ScriptEntryOwned {
        ScriptEntryOwned {
            script,
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
            is_on: true,
            settings: MaxLen::new(String::new()).expect("empty"),
        }
    }

    fn time(nanos: i64) -> TargetOwned {
        TargetOwned::Time(at(nanos))
    }

    #[test]
    fn entries_read_back_by_time_with_their_place() {
        let mut tapes = tapes();
        let late = tapes.put_entry(by(), &time(50), &script(1)).expect("put").item;
        let span = TimeRange { start: at(10), end: at(20) };
        let stretch = tapes.put_entry(by(), &TargetOwned::Range(span), &script(2)).expect("put").item;
        let read = tapes.entries();
        let told: Vec<_> = read.iter().map(|entry| (entry.id, entry.range, entry.entry.script)).collect();
        let moment = TimeRange { start: at(50), end: at(50) };
        assert_eq!(told, [(stretch, Some(span), 2), (late, Some(moment), 1)]);
        assert!(super::super::markers(tapes.captures()).is_empty(), "an entry is no marker");
    }

    #[test]
    fn a_change_of_a_version_read_is_refused_after_another() {
        let mut tapes = tapes();
        let id = tapes.put_entry(by(), &time(50), &script(1)).expect("put").item;
        let base = tapes.entries()[0].version;
        let moved = EntryEdit { to: Some(time(70)), ..EntryEdit::default() };
        let now = tapes.change_entry(by(), (id, base), moved.clone()).expect("the version read");
        let read = tapes.entries();
        assert_eq!((read[0].version, read[0].range.map(|range| range.start)), (now, Some(at(70))));
        assert_eq!(read[0].entry, script(1), "a move leaves the rest");
        let refused = tapes.change_entry(by(), (id, base), moved);
        assert!(matches!(refused, Err(ItemError::Thread(ThreadError::Conflict))), "{refused:?}");
    }

    #[test]
    fn entries_go_together_and_come_back_by_undo() {
        let mut tapes = tapes();
        let ids = [1, 2].map(|n| tapes.put_entry(by(), &time(i64::from(n)), &script(n)).expect("put").item);
        let marker = tapes
            .mark(by(), &time(5), "start", sw_api_types::eventfull_core::MarkerKind::Note)
            .expect("put")
            .item;
        let refused = tapes.remove_entries(by(), &[ids[0], marker]);
        assert!(matches!(refused, Err(ItemError::Lookup(LookupError::UnknownEntry))), "a marker is no entry");
        assert_eq!(tapes.entries().len(), 2, "none went");
        tapes.remove_entries(by(), &ids).expect("removed");
        assert!(tapes.entries().is_empty());
        tapes.undo(by()).expect("undone");
        assert_eq!(tapes.entries().len(), 2);
    }

    #[test]
    fn an_entry_on_a_track_names_it_and_keeps_its_stretch() {
        let mut tapes = tapes();
        let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
        tapes.record_act(&act(2, 30), doer("agent")).expect("an act");
        let track = TrackRef { run: lane.at.run, track: lane.track };
        let range = TimeRange { start: at(12), end: at(20) };
        tapes.put_entry(by(), &TargetOwned::Stretch { track, range }, &script(1)).expect("put");
        tapes.put_entry(by(), &TargetOwned::Range(range), &script(2)).expect("put");
        let told: Vec<_> = tapes.entries().iter().map(|entry| (entry.track, entry.range)).collect();
        assert_eq!(told, [(Some(track), Some(range)), (None, Some(range))]);
    }

    #[test]
    fn an_entry_where_its_track_has_no_data_keeps_the_track() {
        let mut tapes = tapes();
        let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
        let track = TrackRef { run: lane.at.run, track: lane.track };
        let before = TimeRange { start: at(-60), end: at(-50) };
        tapes.put_entry(by(), &TargetOwned::Stretch { track, range: before }, &script(1)).expect("put");
        let told: Vec<_> = tapes.entries().iter().map(|entry| (entry.track, entry.range)).collect();
        assert_eq!(told, [(Some(track), Some(before))]);
    }

    #[test]
    fn a_check_moves_to_another_stretch_of_its_track_and_undo_puts_it_back() {
        let mut tapes = tapes();
        let lane = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
        tapes.record_act(&act(2, 90), doer("agent")).expect("an act");
        let track = TrackRef { run: lane.at.run, track: lane.track };
        let stretch = |start, end| TimeRange { start: at(start), end: at(end) };
        let on = |range| TargetOwned::Stretch { track, range };
        let check = ScriptEntryOwned { runs: EntryRuns::AsCheck, ..script(1) };
        let id = tapes.put_entry(by(), &on(stretch(12, 20)), &check).expect("put").item;
        let base = tapes.entries()[0].version;
        let edit = EntryEdit { to: Some(on(stretch(40, 60))), ..EntryEdit::default() };
        tapes.change_entry(by(), (id, base), edit).expect("moved");
        let told = |tapes: &Tapes| tapes.entries().iter().map(|entry| (entry.track, entry.range)).collect::<Vec<_>>();
        assert_eq!(told(&tapes), [(Some(track), Some(stretch(40, 60)))]);
        assert_eq!(tapes.entries()[0].entry, check, "a move leaves the rest");
        tapes.undo(by()).expect("undone");
        assert_eq!(told(&tapes), [(Some(track), Some(stretch(12, 20)))]);
        tapes.undo(by()).expect("undone");
        assert!(tapes.entries().is_empty(), "and takes it off");
    }

    /// What makes the lane `track 9` of an analysis: one step over the recording 1.
    fn source(name: &str, removed: Option<u32>) -> CheckSourceOwned {
        let step = check_source::CheckStepOwned {
            producer: MaxLen::new("eventfull_rate".to_owned()).expect("short"),
            settings: MaxLen::new(vec![1]).expect("short"),
            track: TrackId(2),
        };
        CheckSourceOwned {
            name: MaxLen::new(name.to_owned()).expect("short"),
            run: sw_api_types::RunId { record: [1; 16], nonce: 1 },
            steps: MaxLen::new(vec![step]).expect("one"),
            removed,
        }
    }

    #[test]
    fn a_check_on_a_lane_keeps_what_makes_it_and_goes_with_it() {
        let mut tapes = tapes();
        let (lane, span) = (TrackId(9), TimeRange { start: at(10), end: at(20) });
        let check = ScriptEntryOwned { runs: EntryRuns::AsCheck, ..script(1) };
        let told = |tapes: &Tapes| tapes.entries().into_iter().map(|entry| (entry.on, entry.track, entry.source)).collect::<Vec<_>>();
        let first = source("Rate, per 1 s", None);
        let id = tapes.put_lane_check(by(), (lane, span), (&check, &first)).expect("put").item;
        assert_eq!(told(&tapes), [(Some(lane), None, Some(first.clone()))], "no tape holds the lane");
        assert_eq!(tapes.entries()[0].range, Some(span));

        let removed = source("Rate, per 1 s", Some(0));
        tapes.note_sources(by(), &[(id, removed.clone())]).expect("noted");
        assert_eq!(told(&tapes), [(Some(lane), None, Some(removed))], "one source, not two");
        tapes.undo(by()).expect("undone");
        assert_eq!(told(&tapes), [(Some(lane), None, Some(first))]);

        tapes.remove_entries(by(), &[id]).expect("removed");
        assert!(tapes.captures().store().project().user_items().is_empty(), "the source goes with its check");
        tapes.undo(by()).expect("undone");
        assert!(tapes.entries()[0].source.is_some(), "and comes back with it");
    }

    #[test]
    fn a_check_that_moves_to_a_lane_and_back_gains_and_loses_its_source() {
        let mut tapes = tapes();
        let made = tapes.record_act(&act(2, 10), doer("agent")).expect("an act");
        let recorded = TrackRef { run: made.at.run, track: made.track };
        let range = TimeRange { start: at(12), end: at(20) };
        let check = ScriptEntryOwned { runs: EntryRuns::AsCheck, ..script(1) };
        let on = |track| TargetOwned::Stretch { track, range };
        let id = tapes.put_entry(by(), &on(recorded), &check).expect("put").item;
        let lane = TrackRef { track: TrackId(9), ..recorded };
        let first = source("Rate", None);
        for (to, source) in [(lane, Some(first)), (recorded, None)] {
            let edit = EntryEdit { to: Some(on(to)), source: Some(source.clone()), entry: None };
            tapes.change_entry(by(), (id, tapes.entries()[0].version), edit).expect("moved");
            let now = tapes.entries().remove(0);
            assert_eq!((now.on, now.source), (Some(to.track), source));
        }
    }

    #[test]
    fn an_entry_sits_on_no_item() {
        let refused = tapes().put_entry(
            by(),
            &TargetOwned::Entry(EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 7 })),
            &script(1),
        );
        assert!(matches!(refused, Err(ItemError::Argument(ArgumentError::UnknownTarget))), "{refused:?}");
    }

    #[test]
    fn a_tour_of_the_apps_is_no_change_and_no_undo_meets_it() {
        let mut tapes = tapes();
        assert!(!tapes.unstored(), "a new project");
        let shipped = StoredScriptOwned {
            id: 1,
            used_as: ScriptPurpose::Program,
            revision: 1,
            text: MaxLen::new("print(1);".to_owned()).expect("short"),
        };
        let name = MaxLen::new("tour".to_owned()).expect("short");
        let range = TimeRange { start: at(10), end: at(20) };
        tapes.bring_tour(&[(name, shipped.clone())], &[(range, script(1))], at(5)).expect("put");
        let read = tapes.entries();
        assert_eq!(read.iter().map(|entry| (entry.range, entry.entry.script)).collect::<Vec<_>>(), [(Some(range), 1)]);
        let scripts = tapes.scripts();
        assert_eq!((scripts.scripts[0].value.clone(), scripts.given), (shipped, 1));
        assert!(!tapes.unstored(), "nothing to save");
        assert!(tapes.undo(by()).is_err(), "nothing of the person's to take back");
        // it is there to change and to remove, as any entry
        tapes.remove_entries(by(), &[read[0].id]).expect("the person takes it out");
        assert!(tapes.entries().is_empty() && tapes.unstored());
        tapes.undo(by()).expect("and back");
        assert_eq!(tapes.entries().len(), 1);
    }
}
