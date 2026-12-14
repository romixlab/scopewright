//! The project's comments and markers as the command API lists them.

use super::note::Note;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{AnchorOwned, OnOwned, Place, ProjectRef, UserItemOwned};
use sw_api_types::{EntryRef, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_capture::{HOST_CLOCK, Tick};
use sw_session_api::{USER_ITEMS_PAGE_MAX, UserItemInfoOwned, UserItemKindOwned, UserItemPageOwned};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Most bytes of text one page holds, so that its answer stays within what a tool call returns; the first item
/// comes whatever its size.
const PAGE_TEXT_MAX: usize = 24 * 1024;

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
                target: self.target(item),
                range: root.map_or(item, |(root, _)| root).anchors.first().and_then(range),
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

    /// What `item` is on; `None` when the command API has no target for it.
    fn target(&self, item: &UserItemOwned) -> Option<TargetOwned> {
        if let Some(parent) = item.parent {
            return Some(TargetOwned::Entry(parent));
        }
        let anchor = item.anchors.first()?;
        let range = range(anchor)?;
        Some(match &anchor.on {
            OnOwned::Items { first, .. } => TargetOwned::Item(*first),
            OnOwned::User(id) => TargetOwned::Entry(*id),
            OnOwned::Track(track) => match self.tape_of(*track, range) {
                Some(track) => TargetOwned::Track(track),
                None => TargetOwned::Range(range),
            },
            OnOwned::Time if matches!(anchor.place, Place::At(_)) => TargetOwned::Time(range.start),
            OnOwned::Time => TargetOwned::Range(range),
            OnOwned::Unknown(_) => return None,
        })
    }

    /// The track `track` on the tape that starts where `at` does: an anchor on a track names no tape.
    fn tape_of(&self, track: TrackId, at: TimeRange) -> Option<TrackRef> {
        let runs = self.captures().store().project().state().runs;
        let mut tapes = self.list().iter().filter(|tape| tape.start() == at.start).map(crate::Tape::id);
        let tape = tapes.find(|tape| runs.get(tape).is_some_and(|run| run.tracks.contains(&track)))?;
        Some(TrackRef { tape, track })
    }
}

/// The entry that put item `id`, as [EntryRef::item_id] makes the ids of an entry's items.
fn put_entry(id: EntryRef) -> Option<EntryRef> {
    let EntryRef::Project(item) = id else { return None };
    let nth = usize::try_from(item.ordinal >> ENTRY_BITS).ok()?.checked_sub(1)?;
    let ordinal = item.ordinal & ((1 << ENTRY_BITS) - 1);
    let entry = EntryRef::Project(ProjectRef { ordinal, ..item });
    (entry.item_id(nth) == Some(id)).then_some(entry)
}

/// Where `anchor` is on the session's timeline; `None` on another clock.
fn range(anchor: &AnchorOwned) -> Option<TimeRange> {
    let (start, end) = match anchor.place {
        Place::At(at) => (at, at),
        Place::Span(span) => (span.start(), span.end()),
        Place::Unknown(_) => return None,
    };
    let time = |at: Tick| SessionTime::new(Nanos::new(at.0));
    (anchor.clock == HOST_CLOCK).then(|| TimeRange { start: time(start), end: time(end) })
}

/// `note` as the command API tells it, what another program wrote longer than its limits cut.
fn what(note: Note) -> UserItemKindOwned {
    match note {
        Note::Comment(comment) => {
            let tags = comment.tags.iter().take(sw_session_api::TAGS_MAX).map(|tag| cut(tag)).collect();
            UserItemKindOwned::Comment {
                text: cut(&comment.text),
                tags: MaxLen::new(tags).expect("at most TAGS_MAX were taken"),
            }
        }
        Note::Marker(marker) => UserItemKindOwned::Marker { name: cut(&marker.name), kind: marker.kind },
    }
}

/// The start of `text` that fits `MAX` bytes, whole characters only.
fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text[..text.floor_char_boundary(MAX)].to_owned()).expect("cut at the limit")
}
