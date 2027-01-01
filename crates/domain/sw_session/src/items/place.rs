//! Where a comment or a marker sits: a target of the command API as an anchor of the project, on the session's clock.

use super::{ArgumentError, ItemError, ThreadError, note::Note};
use crate::run::Run;
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use core::num::NonZeroU64;
use sw_api_types::eventfull_core::{AnchorOwned, ClockRef, OnOwned, Place, ProjectModel};
use sw_api_types::{EntryRef, ItemRef, LookupError, RunId, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_capture::{Tick, TickSpan};

/// The anchors of a new user item, and the comment it replies to.
type Anchored = (Vec<AnchorOwned>, Option<EntryRef>);

/// What a target names, its times read; the project's part is checked by [Spot::anchor] as the entry is made.
pub(super) enum Spot {
    /// A time, alone.
    Time(Place),
    /// A track, over its whole run or a stretch of it.
    Track(TrackRef, Place),
    /// A stretch of the lane of an analysis, which the project need not hold.
    Lane(TrackId, Place),
    /// Items of a track in a row, from the first, how many, and when they were; the track instead when it does not hold
    /// them all.
    Items(ItemRef, NonZeroU64, Result<Place, TrackRef>),
    /// A comment or marker.
    Entry(EntryRef),
}

impl Tapes {
    /// What `target` names at `now`, the end so far of a run still written.
    pub(super) fn spot(&self, target: &TargetOwned, now: SessionTime) -> Result<Spot, ItemError> {
        Ok(match target {
            TargetOwned::Time(at) => Spot::Time(Place::At(tick(*at))),
            TargetOwned::Range(range) => Spot::Time(stretch(*range)?),
            TargetOwned::Entry(entry) => Spot::Entry(*entry),
            // TODO(TL-1): a source the session records has its tracks; until then it serves none.
            TargetOwned::Source(_) => return Err(ItemError::Lookup(LookupError::UnknownSource)),
            TargetOwned::Unknown(_) => return Err(ItemError::Argument(ArgumentError::UnknownTarget)),
            on_track => self.track_spot(on_track, now)?,
        })
    }

    /// What `target` names on a track: the track over its whole run, a stretch of it, or items.
    fn track_spot(&self, target: &TargetOwned, now: SessionTime) -> Result<Spot, ItemError> {
        let items = |first: ItemRef, count| Ok(Spot::Items(first, count, self.items_place(first, count)?));
        match target {
            TargetOwned::Track(track) => Ok(Spot::Track(*track, self.whole(track.run, now)?)),
            TargetOwned::Stretch { track, range } => {
                self.whole(track.run, now)?;
                Ok(Spot::Track(*track, stretch(*range)?))
            }
            TargetOwned::Item(item) => items(*item, NonZeroU64::MIN),
            TargetOwned::Items { first, count } => {
                items(*first, NonZeroU64::new(u64::from(count.get())).ok_or(ItemError::Argument(ArgumentError::NoItems))?)
            }
            _ => Err(ItemError::Argument(ArgumentError::UnknownTarget)),
        }
    }

    /// Run `id` from its start to its end, or to `now` while it is written: a run of the session's tapes, or one of a
    /// project a comparison attaches (PLAT-32).
    fn whole(&self, id: RunId, now: SessionTime) -> Result<Place, ItemError> {
        match self.run(id) {
            Some((_, run)) => Ok(whole(run, now)),
            None => self.attached_whole(id),
        }
    }

    /// Run `id` of a project a comparison attaches, from its start to its end.
    fn attached_whole(&self, id: RunId) -> Result<Place, ItemError> {
        let span = self.attached_run(id).map_err(|e| ItemError::Tape(TapeError::Capture(e)))?;
        let span = span.and_then(|(start, end)| TickSpan::new(start, end.max(start)));
        span.map(Place::Span).ok_or(ItemError::Lookup(LookupError::UnknownTape))
    }

    /// From the start of item `first` to the end of the item `count` - 1 after it in the run that holds it; their track when
    /// it does not hold them all. An item that came late is one of the track of the run it came late to.
    fn items_place(&self, first: ItemRef, count: NonZeroU64) -> Result<Result<Place, TrackRef>, ItemError> {
        let track = TrackRef {
            run: sw_compare::home_of(self.captures(), first.run),
            track: first.track,
        };
        let own = self.run(track.run).map(|(_, run)| run);
        if own.is_none() {
            self.attached_whole(track.run)?;
        }
        let Some(ordinal) = first.ordinal.checked_add(count.get() - 1) else {
            return Ok(Err(track));
        };
        let last = ItemRef { ordinal, ..first };
        let times = |item| {
            if let Some(run) = own {
                return run.item_times(self.captures(), item).map_err(ItemError::Store);
            }
            let times = sw_compare::attached_item(self.captures(), item).map_err(|e| ItemError::Tape(TapeError::Capture(e)))?;
            Ok(times.map(|(start, end)| (start.0, end.0)))
        };
        let (Some((start, _)), Some((_, end))) = (times(first)?, times(last)?) else {
            return Ok(Err(track));
        };
        Ok(Ok(match TickSpan::new(Tick(start), Tick(end)) {
            Some(span) if start != end => Place::Span(span),
            _ => Place::At(Tick(start)),
        }))
    }
}

/// The anchors on the session's `clock` and the parent `note` gets on `spots` in the project `model`; `now` places it
/// on an item that has no place of its own. A comment on a comment alone is a reply to that comment's thread.
pub(super) fn anchored(
    model: &ProjectModel,
    spots: &[Spot],
    note: &Note,
    (now, clock): (SessionTime, ClockRef),
) -> Result<Anchored, ItemError> {
    if let ([Spot::Entry(entry)], Note::Comment(reply)) = (spots, note)
        && let (item, Note::Comment(_)) = super::noted(model, *entry)?
    {
        // a thread is one level deep, so a reply to a reply goes to the thread
        let root = item.parent.unwrap_or(*entry);
        return if reply.tags.is_empty() {
            Ok((Vec::new(), Some(root)))
        } else {
            Err(ItemError::Thread(ThreadError::TagsOnReply))
        };
    }
    let anchors = spots.iter().map(|spot| spot.anchor(model, (now, clock))).collect::<Result<_, _>>()?;
    Ok((anchors, None))
}

impl Spot {
    /// The stretch `range` of `track`, a lane of an analysis.
    pub(super) fn of_lane(track: TrackId, range: TimeRange) -> Result<Self, ItemError> {
        Ok(Self::Lane(track, stretch(range)?))
    }

    /// The anchor of this spot on the session's `clock` in the project `model`; `now` places one on an item that has
    /// no place of its own.
    pub(super) fn anchor(&self, model: &ProjectModel, (now, clock): (SessionTime, ClockRef)) -> Result<AnchorOwned, ItemError> {
        let lookup = |error| Err(ItemError::Lookup(error));
        Ok(match self {
            Self::Time(place) => anchor(clock, *place, OnOwned::Time),
            Self::Track(track, _) if !holds(model, *track) => return lookup(LookupError::UnknownTrack),
            Self::Track(track, place) => anchor(clock, *place, OnOwned::Track(track.track)),
            Self::Lane(track, place) => anchor(clock, *place, OnOwned::Track(*track)),
            Self::Items(_, _, Err(track)) => {
                let known = holds(model, *track);
                return lookup(if known {
                    LookupError::UnknownItem
                } else {
                    LookupError::UnknownTrack
                });
            }
            Self::Items(first, count, Ok(place)) => {
                anchor(clock, *place, OnOwned::Items { first: *first, count: count.get(), field: String::new() })
            }
            Self::Entry(entry) => on_entry(model, *entry, (now, clock))?,
        })
    }
}

/// The anchor of something on the comment or marker `entry`: it sits where the thread of `entry` does.
fn on_entry(model: &ProjectModel, entry: EntryRef, (now, clock): (SessionTime, ClockRef)) -> Result<AnchorOwned, ItemError> {
    let (item, _) = super::noted(model, entry)?;
    let root = item.parent.unwrap_or(entry);
    let placed = model.state.items.get(&root).and_then(|root| root.anchors.first());
    let on = OnOwned::User(entry);
    Ok(match placed {
        Some(placed) => AnchorOwned { on, ..placed.clone() },
        None => anchor(clock, Place::At(tick(now)), on),
    })
}

/// The anchor of something on `on` at `place` of the session's `clock`.
fn anchor(clock: ClockRef, place: Place, on: OnOwned) -> AnchorOwned {
    AnchorOwned { clock: clock.key, run: clock.run, place, on }
}

/// All of `run`, up to `now` while it is written.
fn whole(run: &Run, now: SessionTime) -> Place {
    let end = run.end().unwrap_or(now).max(run.start());
    Place::Span(span(TimeRange { start: run.start(), end }).expect("the end is at the start or later"))
}

/// Whether the project knows `track` in its run.
fn holds(model: &ProjectModel, track: TrackRef) -> bool {
    model.state.runs.get(&track.run).is_some_and(|run| run.tracks.contains(&track.track))
}

/// The tick of session time `at` on the host clock: one a nanosecond.
fn tick(at: SessionTime) -> Tick {
    Tick(at.raw())
}

/// The span `range` is on the host clock.
fn stretch(range: TimeRange) -> Result<Place, ItemError> {
    span(range).map(Place::Span).ok_or(ItemError::Argument(ArgumentError::BackwardRange))
}

/// `range` on the host clock; `None` when it ends before it starts.
fn span(range: TimeRange) -> Option<TickSpan> {
    TickSpan::new(tick(range.start), tick(range.end))
}
