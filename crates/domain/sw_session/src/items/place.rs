//! Where a comment or a marker sits: a target of the command API as an anchor of the project, on the session's clock.

use super::{ItemError, note::Note};
use crate::tapes::{Tape, Tapes};
use sw_api_types::eventfull_core::{AnchorOwned, OnOwned, Place, ProjectModel};
use sw_api_types::{EntryRef, ItemRef, LookupError, SessionTime, TapeId, TargetOwned, TimeRange, TrackRef};
use sw_capture::{HOST_CLOCK, Tick, TickSpan};

/// The anchors of a new user item, and the comment it replies to.
type Anchored = (Vec<AnchorOwned>, Option<EntryRef>);

/// What a target names, its times read; the project's part is checked by [Spot::on] as the entry is made.
pub(super) enum Spot {
    /// A time, alone.
    Time(Place),
    /// A track, over its whole tape.
    Track(TrackRef, Place),
    /// One item and when it was; no time when its track holds no such item.
    Item(ItemRef, Option<Place>),
    /// A comment or marker.
    Entry(EntryRef),
}

impl Tapes {
    /// What `target` names at `now`, the end so far of a tape still written.
    pub(super) fn spot(&self, target: &TargetOwned, now: SessionTime) -> Result<Spot, ItemError> {
        Ok(match target {
            TargetOwned::Time(at) => Spot::Time(Place::At(tick(*at))),
            TargetOwned::Range(range) => Spot::Time(Place::Span(span(*range).ok_or(ItemError::BackwardRange)?)),
            TargetOwned::Track(track) => Spot::Track(*track, whole(self.tape(track.tape)?, now)),
            TargetOwned::Item(item) => Spot::Item(*item, self.item_place(*item)?),
            TargetOwned::Entry(entry) => Spot::Entry(*entry),
            // TODO(TL-1): a source the session records has its tracks; until then it serves none.
            TargetOwned::Source(_) => return Err(ItemError::Lookup(LookupError::UnknownSource)),
            TargetOwned::Unknown(_) => return Err(ItemError::UnknownTarget),
        })
    }

    fn tape(&self, id: TapeId) -> Result<&Tape, ItemError> {
        self.list().iter().find(|tape| tape.id() == id).ok_or(ItemError::Lookup(LookupError::UnknownTape))
    }

    /// When `item` was; `None` when its track holds no such item.
    fn item_place(&self, item: ItemRef) -> Result<Option<Place>, ItemError> {
        let times = self.tape(item.run)?.item_times(self.captures(), item).map_err(ItemError::Store)?;
        Ok(times.map(|(start, end)| match TickSpan::new(Tick(start), Tick(end)) {
            Some(span) if start != end => Place::Span(span),
            _ => Place::At(Tick(start)),
        }))
    }
}

impl Spot {
    /// The anchors and the parent `note` gets here in the project `model`; `now` places it on an item that has no
    /// place of its own.
    pub(super) fn on(&self, model: &ProjectModel, note: &Note, now: SessionTime) -> Result<Anchored, ItemError> {
        let lookup = |error| Err(ItemError::Lookup(error));
        let anchor = match self {
            Self::Time(place) => anchor(*place, OnOwned::Time),
            Self::Track(track, _) if !holds(model, *track) => return lookup(LookupError::UnknownTrack),
            Self::Track(track, place) => anchor(*place, OnOwned::Track(track.track)),
            Self::Item(item, None) => {
                let track = TrackRef { tape: item.run, track: item.track };
                let known = holds(model, track);
                return lookup(if known {
                    LookupError::UnknownItem
                } else {
                    LookupError::UnknownTrack
                });
            }
            Self::Item(item, Some(place)) => anchor(*place, OnOwned::Items { first: *item, count: 1, field: String::new() }),
            Self::Entry(entry) => return on_entry(model, *entry, note, now),
        };
        Ok((vec![anchor], None))
    }
}

/// The anchors and the parent `note` gets on the comment or marker `entry`: a comment on a comment is a reply, anything
/// else sits where the thread of `entry` does.
fn on_entry(model: &ProjectModel, entry: EntryRef, note: &Note, now: SessionTime) -> Result<Anchored, ItemError> {
    let (item, on) = super::noted(model, entry)?;
    let root = item.parent.unwrap_or(entry);
    if let (Note::Comment(reply), Note::Comment(_)) = (note, &on) {
        // a thread is one level deep, so a reply to a reply goes to the thread
        return if reply.tags.is_empty() {
            Ok((Vec::new(), Some(root)))
        } else {
            Err(ItemError::TagsOnReply)
        };
    }
    let placed = model.state.items.get(&root).and_then(|root| root.anchors.first());
    let on = OnOwned::User(entry);
    let anchor = match placed {
        Some(placed) => AnchorOwned { on, ..placed.clone() },
        None => anchor(Place::At(tick(now)), on),
    };
    Ok((vec![anchor], None))
}

/// The anchor of something on `on` at `place` of the session's clock.
fn anchor(place: Place, on: OnOwned) -> AnchorOwned {
    AnchorOwned { clock: HOST_CLOCK, place, on }
}

/// All of `tape`, up to `now` while it is written.
fn whole(tape: &Tape, now: SessionTime) -> Place {
    let end = tape.end().unwrap_or(now).max(tape.start());
    Place::Span(span(TimeRange { start: tape.start(), end }).expect("the end is at the start or later"))
}

/// Whether the project knows `track` on its tape.
fn holds(model: &ProjectModel, track: TrackRef) -> bool {
    model.state.runs.get(&track.tape).is_some_and(|run| run.tracks.contains(&track.track))
}

/// The tick of session time `at` on the host clock: one a nanosecond.
fn tick(at: SessionTime) -> Tick {
    Tick(at.raw())
}

/// `range` on the host clock; `None` when it ends before it starts.
fn span(range: TimeRange) -> Option<TickSpan> {
    TickSpan::new(tick(range.start), tick(range.end))
}
