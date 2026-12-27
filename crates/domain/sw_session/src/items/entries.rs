//! The scripts tied to places of a project's timeline (SCR-13): put, changed, read and taken out as user items.

use super::read::range;
use super::{ArgumentError, Editor, ItemError, Placed, ThreadError, edit_call, new_item, placed};
use crate::tapes::Tapes;
use std::collections::BTreeSet;
use sw_api_types::eventfull_core::{AnchorOwned, DeleteItem, ItemEditOwned, OnOwned, ProjectModel, TypedItemOwned, UserItemOwned};
use sw_api_types::{EntryRef, LookupError, SessionTime, TargetOwned, TimeRange, TrackRef};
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
    /// Which script, and when it runs.
    pub entry: ScriptEntryOwned,
}

/// A change of an entry: what it says, where it is, or both.
#[derive(Clone, Debug, Default)]
pub struct EntryEdit {
    /// What it says from now on; `None` leaves it.
    pub entry: Option<ScriptEntryOwned>,
    /// Where it goes; `None` leaves it.
    pub to: Option<TargetOwned>,
}

impl Tapes {
    /// Every entry of the project this version reads, by time, those without a place last.
    pub fn entries(&self) -> Vec<EntryShown> {
        let (project, placement) = (self.captures().store().project(), self.captures().placement());
        let shown = |(item, version): (UserItemOwned, EntryRef)| {
            let entry = read(&item.payload)?;
            Some(EntryShown {
                id: item.id,
                version,
                range: item.anchors.first().and_then(|anchor| range(&placement, anchor)),
                track: item.anchors.first().and_then(|anchor| self.track_of(anchor)),
                entry,
            })
        };
        let mut entries: Vec<_> = project.user_items().into_iter().filter_map(shown).collect();
        entries.sort_by_key(|entry| (entry.range.is_none(), entry.range.map(|range| range.start), entry.id));
        entries
    }

    /// The track `anchor` is on: in the run it lies over, else in the first one that has it.
    fn track_of(&self, anchor: &AnchorOwned) -> Option<TrackRef> {
        let OnOwned::Track(id) = anchor.on else {
            return None;
        };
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
        let spot = edit.to.as_ref().map(|target| self.entry_spot(target, by)).transpose()?;
        let clock = self.captures().saved_clock();
        self.edit(by, |model, _| {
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
            edit_call(vec![ItemEditOwned::Put(item)])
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
    fn entry_spot(&self, target: &TargetOwned, by: Editor<'_>) -> Result<super::place::Spot, ItemError> {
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
        let moved = EntryEdit { to: Some(time(70)), entry: None };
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
        let edit = EntryEdit { to: Some(on(stretch(40, 60))), entry: None };
        tapes.change_entry(by(), (id, base), edit).expect("moved");
        let told = |tapes: &Tapes| tapes.entries().iter().map(|entry| (entry.track, entry.range)).collect::<Vec<_>>();
        assert_eq!(told(&tapes), [(Some(track), Some(stretch(40, 60)))]);
        assert_eq!(tapes.entries()[0].entry, check, "a move leaves the rest");
        tapes.undo(by()).expect("undone");
        assert_eq!(told(&tapes), [(Some(track), Some(stretch(12, 20)))]);
        tapes.undo(by()).expect("undone");
        assert!(tapes.entries().is_empty(), "and takes it off");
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
