//! The lanes that draw fields a person or an agent put there (TL-383): the project says which, and each is a view lane of the
//! timeline. A field dragged over the timeline is dropped on one of them, on a graph, or where a new lane goes. The names of
//! fields in a pinned card can be dragged.

mod card;
mod drops;
mod lane;

use eventfull_timeline::widget::Timeline;
use lane::FieldLane;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::{EntryRef, TrackId};
use sw_capture::ClockKey;
use sw_capture::eventfull_store::{LaneTrack, Store, Tracks};
use sw_commands::Commands;
use sw_lane_split::{Fields, RecordedTo};
use sw_panels::Api;
use sw_panels::field::Puts;

/// The lanes that a person asked to remove in their menus, until the next frame sends it.
type Removed = Arc<Mutex<Vec<EntryRef>>>;

/// A lane of the timeline, as a drop looks at it.
struct Placed {
    /// The id the layout keeps it under.
    id: String,
    entry: EntryRef,
    name: String,
    /// The fields it draws.
    fields: Vec<(TrackId, String)>,
}

/// The lanes of fields of one timeline.
#[derive(Default)]
pub(crate) struct FieldLanes {
    /// The version of the timeline's tracks and of the looks that [Self::placed] and [Self::known] are of.
    of: Option<(u64, u64)>,
    placed: Vec<Placed>,
    /// The fields of the tracks looked at; `None` for one of samples, and one that does not read.
    known: BTreeMap<TrackId, Option<Arc<Fields>>>,
    removed: Removed,
    puts: Puts,
}

/// The fields of `track` of `tracks`, kept in `known`.
fn fields_of(
    known: &mut BTreeMap<TrackId, Option<Arc<Fields>>>,
    (commands, store, tracks): (&Commands, &Store, &Tracks),
    track: TrackId,
) -> Option<Arc<Fields>> {
    let read = || {
        let facts = tracks.get(LaneTrack::of(track))?;
        // the lane of the items says it where its run does not read
        Fields::of(store, &commands.lane_decoders(), facts).ok().flatten().map(Arc::new)
    };
    known.entry(track).or_insert_with(read).clone()
}

/// The id that the layout keeps the lane of the item `entry` under.
fn view_id(entry: EntryRef) -> String {
    match entry {
        EntryRef::Project(own) => format!("scopewright.fields.{:x}", own.ordinal),
        EntryRef::Fact(own) => format!("scopewright.fields.run.{:x}", own.ordinal),
    }
}

impl FieldLanes {
    /// Gives `timeline`, just drawn on `clock`, the lanes of the project; `looks` counts the changes of what its tracks are
    /// shown by, and of the fields put into lanes.
    pub(super) fn follow(
        &mut self,
        ctx: &egui::Context,
        (commands, store, looks): (&Commands, &Store, u64),
        (timeline, clock): (&mut Timeline, ClockKey),
        recorded: &RecordedTo,
    ) {
        let tracks = Arc::clone(timeline.tracks());
        let of = (tracks.version(), looks);
        if self.of == Some(of) {
            return;
        }
        self.of = Some(of);
        self.known.clear();
        let shown = commands.fields_shown().lanes;
        if shown.is_empty() && self.placed.is_empty() {
            return;
        }
        let before: Vec<String> = self.placed.drain(..).map(|placed| placed.id).collect();
        for id in &before {
            timeline.set_view(id, None);
        }
        // each goes right after its place, before those that went there already: the last one first
        for (entry, stored) in shown.into_iter().rev() {
            let fields: Vec<_> = stored.fields.iter().map(|field| (field.track, field.path.as_str().to_owned())).collect();
            let found: Vec<_> = fields
                .iter()
                .map(|(track, _)| fields_of(&mut self.known, (commands, store, &tracks), *track))
                .collect();
            let removed = (entry, Arc::clone(&self.removed));
            let Some(lane) = FieldLane::new((&fields, &found), (&tracks, clock, recorded), removed) else {
                continue;
            };
            let id = view_id(entry);
            self.placed.push(Placed { id: id.clone(), entry, name: lane.title().to_owned(), fields });
            timeline.set_view(&id, Some(Box::new(lane)));
        }
        if before != self.placed.iter().map(|placed| placed.id.clone()).collect::<Vec<_>>() {
            ctx.request_discard("the lanes of fields are new");
        }
        // where egui draws no more passes the next frame has them
        ctx.request_repaint();
    }

    /// Sends what the menus of the lanes asked for.
    fn send(&mut self, ctx: &egui::Context, api: Option<&Api>) {
        let removed = std::mem::take(&mut *self.removed.lock().unwrap_or_else(PoisonError::into_inner));
        for lane in removed {
            self.puts.remove_lane(ctx, api, lane);
        }
        self.puts.frame(ctx);
    }
}
