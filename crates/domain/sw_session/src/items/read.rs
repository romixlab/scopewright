//! The project's comments and markers as the command API lists them.

use super::note::Note;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{AnchorOwned, ClockRef, OnOwned, Place, ProjectRef, UserItemOwned};
use sw_api_types::{EntryRef, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_capture::Tick;
use sw_session_api::{TARGETS_MAX, USER_ITEMS_PAGE_MAX, UserItemInfoOwned, UserItemKindOwned, UserItemPageOwned};
use sw_session_clock::Placement;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// Most bytes of text one page holds, so that its answer stays within what a tool call returns; the first item
/// comes whatever its size.
pub(super) const PAGE_TEXT_MAX: usize = 24 * 1024;

/// The bits of an item's id that its entry's ordinal takes, the item's place in the entry above them
/// ([EntryRef::item_id]).
const ENTRY_BITS: u32 = 40;

impl Tapes {
    /// The comments and markers of the project after the item `after`, by id, at most `limit` of them.
    pub fn user_items(&self, after: Option<EntryRef>, limit: usize) -> UserItemPageOwned {
        let limit = limit.clamp(1, USER_ITEMS_PAGE_MAX);
        let project = self.captures().store().project();
        let (held, actors, app) = (project.user_items(), project.state().actors, self.captures().actor().id);
        let mut notes = held
            .iter()
            .filter(|(item, _)| after.is_none_or(|after| item.id > after))
            .filter_map(|(item, changed)| Some((item, *changed, Note::of(&item.payload)?)))
            .peekable();
        let (mut items, mut text) = (Vec::new(), 0);
        while let Some((item, changed, note)) = notes.next_if(|(_, _, note)| items.is_empty() || text + note.len() <= PAGE_TEXT_MAX) {
            text += note.len();
            let put_by = put_entry(item.id).and_then(|put| project.actor_of(put));
            let root = item.parent.and_then(|parent| held.iter().find(|(root, _)| root.id == parent));
            items.push(UserItemInfoOwned {
                id: item.id,
                changed,
                actor: put_by.unwrap_or(app),
                author: put_by.and_then(|actor| actors.get(&actor)).map(|actor| cut(&actor.name)),
                targets: self.targets(item),
                range: span_of(&self.captures().placement(), &root.map_or(item, |(root, _)| root).anchors),
                what: what(note),
            });
            if items.len() == limit {
                break;
            }
        }
        let next = notes.peek().and_then(|_| items.last()).map(|item| item.id);
        UserItemPageOwned {
            items: MaxLen::new(items).expect("at most the limit of a page"),
            next,
        }
    }

    /// What `item` is on, for a reply the comment it answers; `None` for an anchor the command API has no target for.
    fn targets(&self, item: &UserItemOwned) -> MaxLen<Vec<Option<TargetOwned>>, TARGETS_MAX> {
        let targets = match item.parent {
            Some(parent) => vec![Some(TargetOwned::Entry(parent))],
            None => self.targets_of(&item.anchors),
        };
        MaxLen::new(targets).expect("at most TARGETS_MAX were taken")
    }

    /// The targets of the command API that `anchors` are, the first [TARGETS_MAX]; `None` for one it has no target
    /// for.
    pub fn targets_of(&self, anchors: &[AnchorOwned]) -> Vec<Option<TargetOwned>> {
        anchors.iter().take(TARGETS_MAX).map(|anchor| self.target_of(anchor)).collect()
    }

    /// The target of the command API that `anchor` is; `None` when it has none for it.
    fn target_of(&self, anchor: &AnchorOwned) -> Option<TargetOwned> {
        let range = range(&self.captures().placement(), anchor)?;
        Some(match &anchor.on {
            OnOwned::Items { first, count: 1, .. } => TargetOwned::Item(*first),
            OnOwned::Items { first, count, .. } => TargetOwned::Items { first: *first, count: Count::new(u32::try_from(*count).ok()?) },
            OnOwned::User(id) => TargetOwned::Entry(*id),
            OnOwned::Track(track) => self.on_track(*track, range),
            OnOwned::Time if matches!(anchor.place, Place::At(_)) => TargetOwned::Time(range.start),
            OnOwned::Time => TargetOwned::Range(range),
            OnOwned::Unknown(_) => return None,
        })
    }

    /// The target of an anchor on `track` over `range`: the track on its tape, a stretch of it, or the time alone
    /// when no tape holds it.
    fn on_track(&self, track: TrackId, range: TimeRange) -> TargetOwned {
        match self.tape_of(track, range) {
            Some((track, true)) => TargetOwned::Track(track),
            Some((track, false)) => TargetOwned::Stretch { track, range },
            None => TargetOwned::Range(range),
        }
    }

    /// The track `track` in the first run on a tape that has it.
    pub(super) fn first_of(&self, track: TrackId) -> Option<TrackRef> {
        let runs = self.captures().store().project().state().runs;
        let has = |run: &&crate::Run| runs.get(&run.id()).is_some_and(|held| held.tracks.contains(&track));
        let run = self.list().iter().flat_map(crate::Tape::runs).find(has)?;
        Some(TrackRef { run: run.id(), track })
    }

    /// The track `track` in the first run `at` overlaps, and whether `at` is all of the run: an anchor on a track
    /// names no run. A stretch picked on the timeline may start before its run does. One made on a run still written
    /// ends where the run was then, so a stretch from the start of a run still written, or to its end or past, is all
    /// of it.
    fn tape_of(&self, track: TrackId, at: TimeRange) -> Option<(TrackRef, bool)> {
        let runs = self.captures().store().project().state().runs;
        let holds = |run: &&crate::Run| run.start() <= at.end && run.end().is_none_or(|end| at.start <= end);
        let mut held = self.list().iter().flat_map(crate::Tape::runs).filter(holds);
        let run = held.find(|run| runs.get(&run.id()).is_some_and(|held| held.tracks.contains(&track)))?;
        let whole = run.start() == at.start && run.end().is_none_or(|end| end <= at.end);
        Some((TrackRef { run: run.id(), track }, whole))
    }
}

/// From the start of the first of `anchors` to the end of the last on the session's timeline, their clocks placed
/// by `placement`; `None` when none is on it.
pub(super) fn span_of(placement: &Placement, anchors: &[AnchorOwned]) -> Option<TimeRange> {
    let mut ranges = anchors.iter().filter_map(|anchor| range(placement, anchor));
    let first = ranges.next()?;
    Some(ranges.fold(first, |all, one| TimeRange { start: all.start.min(one.start), end: all.end.max(one.end) }))
}

/// The entry that put item `id`, as [EntryRef::item_id] makes the ids of an entry's items.
pub(super) fn put_entry(id: EntryRef) -> Option<EntryRef> {
    let EntryRef::Project(item) = id else { return None };
    let nth = usize::try_from(item.ordinal >> ENTRY_BITS).ok()?.checked_sub(1)?;
    let ordinal = item.ordinal & ((1 << ENTRY_BITS) - 1);
    let entry = EntryRef::Project(ProjectRef { ordinal, ..item });
    (entry.item_id(nth) == Some(id)).then_some(entry)
}

/// Where `anchor` is on the session's timeline, its clock placed by `placement`; `None` on a clock not placed.
pub(super) fn range(placement: &Placement, anchor: &AnchorOwned) -> Option<TimeRange> {
    let shift = placement.shift_of(ClockRef { key: anchor.clock, run: anchor.run })?;
    let (start, end) = match anchor.place {
        Place::At(at) => (at, at),
        Place::Span(span) => (span.start(), span.end()),
        Place::Unknown(_) => return None,
    };
    let time = |at: Tick| SessionTime::new(Nanos::new(at.0.saturating_add(shift.0)));
    Some(TimeRange { start: time(start), end: time(end) })
}

/// `note` as the command API tells it, what another program wrote longer than its limits cut.
pub(super) fn what(note: Note) -> UserItemKindOwned {
    match note {
        Note::Comment(comment) => {
            let tags = comment.tags.iter().take(sw_session_api::TAGS_MAX).map(|tag| cut(tag)).collect();
            UserItemKindOwned::Comment {
                text: cut(&comment.text),
                tags: MaxLen::new(tags).expect("at most TAGS_MAX were taken"),
                state: comment.state,
            }
        }
        Note::Marker(marker) => UserItemKindOwned::Marker { name: cut(&marker.name), kind: marker.kind },
    }
}

/// The start of `text` that fits `MAX` bytes, whole characters only.
pub(super) fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text[..text.floor_char_boundary(MAX)].to_owned()).expect("cut at the limit")
}
