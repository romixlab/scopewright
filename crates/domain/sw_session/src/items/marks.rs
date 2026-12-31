//! The markers of a project as a timeline draws them: each with its kind, its author and where it sits.

use super::note::Note;
use super::read::{put_entry, range};
use sw_api_types::eventfull_core::{AnchorOwned, MarkerKind, OnOwned};
use sw_api_types::{ActorKind, EntryRef, TimeRange, TrackId};
use sw_capture::Captures;
use sw_session_clock::Placement;

/// Where a marker sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkSpot {
    /// When, on the session's timeline: one time, or from the start to the end of a stretch or of items.
    pub range: TimeRange,
    /// The track it is on, or whose items it is on; `None` for a time alone.
    pub track: Option<TrackId>,
}

/// A marker of a project, with who put it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerShown {
    /// The marker's id.
    pub id: EntryRef,
    /// What it is for.
    pub kind: MarkerKind,
    /// What it is called.
    pub name: String,
    /// The name and the kind of who put it; `None` when the project names no one.
    pub author: Option<(String, ActorKind)>,
    /// Where it sits; empty when none of it is on the session's timeline.
    pub spots: Vec<MarkSpot>,
}

/// Every marker of the project of `captures`, by id.
pub fn markers(captures: &Captures) -> Vec<MarkerShown> {
    let project = captures.store().project();
    let (placement, actors) = (captures.placement(), project.state().actors);
    let shown = |(item, _): (sw_api_types::eventfull_core::UserItemOwned, EntryRef)| {
        let Some(Note::Marker(marker)) = Note::of(&item.payload) else {
            return None;
        };
        let author = put_entry(item.id).and_then(|put| project.actor_of(put)).and_then(|actor| actors.get(&actor));
        Some(MarkerShown {
            id: item.id,
            kind: marker.kind,
            name: marker.name,
            author: author.map(|actor| (actor.name.clone(), actor.kind)),
            spots: item.anchors.iter().filter_map(|anchor| spot(&placement, anchor)).collect(),
        })
    };
    project.user_items().into_iter().filter_map(shown).collect()
}

/// Where `anchor` sits, its clock placed by `placement`; `None` on a clock not placed.
fn spot(placement: &Placement, anchor: &AnchorOwned) -> Option<MarkSpot> {
    let track = match &anchor.on {
        OnOwned::Items { first, .. } => Some(first.track),
        OnOwned::Track(track) => Some(*track),
        OnOwned::Time | OnOwned::User(_) | OnOwned::Unknown(_) => None,
    };
    Some(MarkSpot { range: range(placement, anchor)?, track })
}
