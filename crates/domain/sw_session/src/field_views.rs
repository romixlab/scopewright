//! The fields of tracks put into lanes and on axes (TL-383): user items of the project. Each change is an entry of the actor
//! who made it, and undoes like one.

use crate::item::item;
use crate::items::{Editor, ItemError, edit_call, new_item};
use crate::tapes::Tapes;
use sw_api_types::LookupError;
use sw_api_types::eventfull_core::{CallOwned, DeleteItem, EntryRef, ItemEditOwned, ProjectState, TypedItemOwned};
use sw_capture::Captures;
use sw_items::field_view::{self, BoundChannel, FIELD_LANE_PATH, FIELD_ON_AXIS_PATH, FieldLaneOwned, FieldOnAxisOwned};
use ww_api::prelude::SerializeShrinkWrapOwned as _;

/// An axis of the XY views bound to two channels: the one across, the one up, and whether it is the axis up.
pub type AxisOf = (BoundChannel, BoundChannel, bool);

/// The lanes and the axes of a project with fields put there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldsShown {
    /// The lanes with the item of each, the oldest first.
    pub lanes: Vec<(EntryRef, FieldLaneOwned)>,
    /// The axes, one of each.
    pub axes: Vec<FieldOnAxisOwned>,
}

/// The axis `on` is of.
fn axis_of(on: &FieldOnAxisOwned) -> AxisOf {
    (on.x, on.y, on.is_up)
}

/// The fields put into views in the project of `captures`.
pub fn fields_shown(captures: &Captures) -> FieldsShown {
    let store = captures.store();
    let project = store.project();
    let state = project.state();
    let mut shown = FieldsShown { lanes: lanes(&state).collect(), axes: Vec::new() };
    for (_, on) in axes(&state) {
        // the newest of an axis wins, where two copies of a project were brought together
        shown.axes.retain(|had| axis_of(had) != axis_of(&on));
        shown.axes.push(on);
    }
    shown
}

impl Tapes {
    /// Adds `lane` to the project; its item is the first of the entry.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn add_field_lane(&mut self, by: Editor<'_>, lane: &FieldLaneOwned) -> Result<EntryRef, ItemError> {
        let payload = lane_payload(lane)?;
        self.edit(by, |_, at| new_item(at, Vec::new(), None, payload))
    }

    /// Has the lane of the item `id` draw what `lane` says.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when `id` is no lane of fields, and whatever the store refuses the entry for.
    pub fn change_field_lane(&mut self, by: Editor<'_>, id: EntryRef, lane: &FieldLaneOwned) -> Result<EntryRef, ItemError> {
        let payload = lane_payload(lane)?;
        self.edit(by, |model, _at| {
            is_lane(&model.state, id)?;
            edit_call(vec![ItemEditOwned::Put(item(id, payload))])
        })
    }

    /// Takes the lane of the item `id` away.
    ///
    /// # Errors
    ///
    /// As [Self::change_field_lane].
    pub fn remove_field_lane(&mut self, by: Editor<'_>, id: EntryRef) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| {
            is_lane(&model.state, id)?;
            edit_call(vec![deleted(id)])
        })
    }

    /// Puts the field of `on` on its axis, in place of the one there.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn put_on_axis(&mut self, by: Editor<'_>, on: &FieldOnAxisOwned) -> Result<EntryRef, ItemError> {
        let value = on.to_ww_bytes_owned().map_err(ItemError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(FIELD_ON_AXIS_PATH), value };
        self.edit(by, |model, at| {
            let mut had = items_on(&model.state, axis_of(on));
            match had.pop() {
                None => new_item(at, Vec::new(), None, payload),
                Some(id) => {
                    let put = ItemEditOwned::Put(item(id, payload));
                    edit_call(core::iter::once(put).chain(had.into_iter().map(deleted)).collect())
                }
            }
        })
    }

    /// Takes the field off the axis `of`.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when it has none, and whatever the store refuses the entry for.
    pub fn clear_axis(&mut self, by: Editor<'_>, of: AxisOf) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| -> Result<CallOwned, ItemError> {
            let had = items_on(&model.state, of);
            if had.is_empty() {
                return Err(ItemError::Lookup(LookupError::UnknownEntry));
            }
            edit_call(had.into_iter().map(deleted).collect())
        })
    }
}

fn lane_payload(lane: &FieldLaneOwned) -> Result<TypedItemOwned, ItemError> {
    let value = lane.to_ww_bytes_owned().map_err(ItemError::Encode)?;
    Ok(TypedItemOwned { ty: sw_items::type_ref_owned(FIELD_LANE_PATH), value })
}

fn deleted(id: EntryRef) -> ItemEditOwned {
    ItemEditOwned::Delete(DeleteItem { id })
}

fn is_lane(state: &ProjectState, id: EntryRef) -> Result<(), ItemError> {
    let known = lanes(state).any(|(own, _)| own == id);
    known.then_some(()).ok_or(ItemError::Lookup(LookupError::UnknownEntry))
}

/// The lanes the project of `state` holds with their items, the oldest first.
fn lanes(state: &ProjectState) -> impl Iterator<Item = (EntryRef, FieldLaneOwned)> {
    state.items.iter().filter_map(|(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        let lane = field_view::read_lane(&ty.krate.crate_id, &ty.path, value)?;
        (!lane.fields.is_empty()).then_some((*id, lane))
    })
}

/// The axes the project of `state` holds with their items, the oldest first.
fn axes(state: &ProjectState) -> impl Iterator<Item = (EntryRef, FieldOnAxisOwned)> {
    state.items.iter().filter_map(|(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        field_view::read_axis(&ty.krate.crate_id, &ty.path, value).map(|on| (*id, on))
    })
}

/// The items of the axis `of`, the oldest first.
fn items_on(state: &ProjectState, of: AxisOf) -> Vec<EntryRef> {
    axes(state).filter(|(_, on)| axis_of(on) == of).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_api_types::{ActorId, RunId, TrackId};
    use sw_items::field_view::TrackFieldOwned;
    use ww_api::prelude::MaxLen;

    const ANNA: ActorId = ActorId(1);
    const AGENT: ActorId = ActorId(2);

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    /// The session number `session` on the project file at `path`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    fn by(actor: ActorId) -> Editor<'static> {
        Editor { actor, doer: doer("someone"), now: at(100) }
    }

    fn field(path: &str) -> TrackFieldOwned {
        TrackFieldOwned {
            track: TrackId(7),
            path: MaxLen::new(path.to_owned()).expect("short"),
        }
    }

    fn lane(paths: &[&str]) -> FieldLaneOwned {
        FieldLaneOwned {
            fields: MaxLen::new(paths.iter().map(|path| field(path)).collect()).expect("a few"),
        }
    }

    fn on_axis(is_up: bool, path: &str) -> FieldOnAxisOwned {
        let channel = |channel| BoundChannel {
            run: RunId { record: [1; 16], nonce: 1 },
            track: TrackId(1),
            channel,
        };
        FieldOnAxisOwned { x: channel(0), y: channel(1), is_up, field: field(path) }
    }

    /// The paths of the fields of each lane.
    fn drawn(tapes: &Tapes) -> Vec<Vec<String>> {
        let lanes = fields_shown(tapes.captures()).lanes;
        let paths = |lane: &FieldLaneOwned| lane.fields.iter().map(|field| field.path.as_str().to_owned()).collect();
        lanes.iter().map(|(_, lane)| paths(lane)).collect()
    }

    fn axes_of(tapes: &Tapes) -> Vec<(bool, String)> {
        let axes = fields_shown(tapes.captures()).axes;
        axes.iter().map(|on| (on.is_up, on.field.path.as_str().to_owned())).collect()
    }

    #[test]
    fn a_lane_opens_again_with_the_project() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        tapes.add_field_lane(by(ANNA), &lane(&["limit"])).expect("added");
        tapes.put_on_axis(by(ANNA), &on_axis(true, "limit")).expect("put");
        assert!(tapes.unstored(), "a lane is an unsaved change");
        drop(tapes);
        let again = on(&path, 2);
        assert_eq!(drawn(&again), [["limit"]]);
        assert_eq!(axes_of(&again), [(true, "limit".to_owned())]);
    }

    #[test]
    fn each_change_of_a_lane_is_one_step_of_its_actor() {
        let mut tapes = tapes();
        tapes.add_field_lane(by(ANNA), &lane(&["limit"])).expect("added");
        let (id, _) = fields_shown(tapes.captures()).lanes.remove(0);
        tapes.change_field_lane(by(ANNA), id, &lane(&["limit", "drive.Hold"])).expect("drawn over it");
        assert_eq!(drawn(&tapes), [["limit", "drive.Hold"]]);
        assert!(tapes.undo(by(AGENT)).is_err(), "the agent did nothing to undo");
        tapes.undo(by(ANNA)).expect("the field over it");
        assert_eq!(drawn(&tapes), [["limit"]]);
        tapes.remove_field_lane(by(ANNA), id).expect("removed");
        assert!(drawn(&tapes).is_empty());
        tapes.undo(by(ANNA)).expect("the removal");
        assert_eq!(drawn(&tapes), [["limit"]], "back");
    }

    #[test]
    fn an_axis_has_one_field_and_the_other_axis_its_own() {
        let mut tapes = tapes();
        tapes.put_on_axis(by(ANNA), &on_axis(false, "a")).expect("put");
        tapes.put_on_axis(by(ANNA), &on_axis(true, "b")).expect("put");
        tapes.put_on_axis(by(ANNA), &on_axis(false, "c")).expect("put");
        assert_eq!(axes_of(&tapes).len(), 2, "in place of the first");
        assert!(axes_of(&tapes).contains(&(false, "c".to_owned())));
        tapes.undo(by(ANNA)).expect("the last one");
        assert!(axes_of(&tapes).contains(&(false, "a".to_owned())), "the first is back");
        let of = axis_of(&on_axis(false, "a"));
        tapes.clear_axis(by(ANNA), of).expect("cleared");
        assert_eq!(axes_of(&tapes), [(true, "b".to_owned())]);
        let refused = tapes.clear_axis(by(ANNA), of);
        assert!(matches!(refused, Err(ItemError::Lookup(LookupError::UnknownEntry))), "refused: {refused:?}");
    }
}
