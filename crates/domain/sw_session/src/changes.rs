//! The changes of a session, for the change feed: what changed, never the data (AI-10).
//!
//! The newest [CHANGES_KEPT_MAX] are kept, so a reader that comes back reads on from where it was; one from before
//! them learns that it missed some and reads everything again. Appends to one track fold: the first is a change at
//! once, those within [CHANGE_FOLD] after it are one more change when that time is up.

use std::collections::VecDeque;
use sw_api_types::{SessionSpan, SessionTime, TimeRange, TrackRef};
use sw_session_api::{CHANGE_FOLD, CHANGES_KEPT_MAX, ChangeKind};
use ww_si::units::{Event, Item};
use ww_si::{Count, Seq};

/// Most tracks whose appends fold at once; an append to one more is a change of its own.
pub(crate) const FOLDS_MAX: usize = 1024;

/// The position of a change in the feed, the `seq` of its revision: from 0, rising by one per change.
pub type Position = Seq<Event, u64>;

/// What a reader finds at its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// The change there.
    Change(ChangeKind),
    /// The changes from there up to `to` are no longer kept.
    Missed {
        /// The oldest change kept.
        to: Position,
    },
}

/// The appends to one track since its last change.
struct Fold {
    track: TrackRef,
    /// When the appends held become a change, and the next append is one at once again.
    until: SessionTime,
    held: Option<Appended>,
}

/// Items added to a track.
#[derive(Clone, Copy)]
struct Appended {
    range: TimeRange,
    added: Count<Item, u32>,
}

impl Appended {
    fn and(self, more: Self) -> Self {
        Self {
            range: TimeRange {
                start: self.range.start.min(more.range.start),
                end: self.range.end.max(more.range.end),
            },
            added: self.added.saturating_add(more.added),
        }
    }

    fn on(self, track: TrackRef) -> ChangeKind {
        ChangeKind::Items { track, range: self.range, added: self.added }
    }
}

/// The newest changes of a session.
#[derive(Default)]
pub struct Changes {
    kept: VecDeque<ChangeKind>,
    next: Position,
    folds: Vec<Fold>,
}

impl Changes {
    /// Notes that `what` changed at `now`. Items added to a track that changed less than [CHANGE_FOLD] ago are held
    /// until [Self::held_until].
    pub fn note(&mut self, what: ChangeKind, now: SessionTime) {
        self.end_folds(now);
        match what {
            ChangeKind::Items { track, range, added } => self.append(track, Appended { range, added }, now),
            what => self.push(what),
        }
    }

    /// Makes the appends whose time is up at `now` changes.
    pub fn end_folds(&mut self, now: SessionTime) {
        let mut folds = std::mem::take(&mut self.folds);
        folds.retain_mut(|fold| {
            if now < fold.until {
                return true;
            }
            let Some(held) = fold.held.take() else { return false };
            self.push(held.on(fold.track));
            fold.until = until(now);
            true
        });
        self.folds = folds;
    }

    /// When the next appends held become a change; `None` while none are held.
    #[must_use]
    pub fn held_until(&self) -> Option<SessionTime> {
        self.folds.iter().filter(|fold| fold.held.is_some()).map(|fold| fold.until).min()
    }

    /// The position of the next change.
    #[must_use]
    pub fn next(&self) -> Position {
        self.next
    }

    /// The position of the oldest change kept; [Self::next] while none is.
    #[must_use]
    pub fn oldest(&self) -> Position {
        self.next.wrapping_sub(self.kept.len() as u64)
    }

    /// What is at `at`; `None` at the end, where the next change comes.
    #[must_use]
    pub fn read(&self, at: Position) -> Option<Reading> {
        let oldest = self.oldest();
        if at.is_before(oldest) {
            return Some(Reading::Missed { to: oldest });
        }
        let index = usize::try_from(oldest.distance(at).get()).ok()?;
        self.kept.get(index).copied().map(Reading::Change)
    }

    fn append(&mut self, track: TrackRef, more: Appended, now: SessionTime) {
        if let Some(fold) = self.folds.iter_mut().find(|fold| fold.track == track) {
            fold.held = Some(fold.held.map_or(more, |held| held.and(more)));
            return;
        }
        self.push(more.on(track));
        if self.folds.len() < FOLDS_MAX {
            self.folds.push(Fold { track, until: until(now), held: None });
        }
    }

    fn push(&mut self, what: ChangeKind) {
        if self.kept.len() >= CHANGES_KEPT_MAX {
            self.kept.pop_front();
        }
        self.kept.push_back(what);
        self.next = self.next.next();
    }
}

/// When a fold that starts at `now` ends; a clock at the end of its range ends it at once.
fn until(now: SessionTime) -> SessionTime {
    let fold: Option<SessionSpan> = CHANGE_FOLD.to();
    fold.and_then(|fold| now.checked_add(fold)).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{RunId, TrackId};
    use ww_si::Nanos;

    fn at(millis: i64) -> SessionTime {
        SessionTime::new(Nanos::new(millis * 1_000_000))
    }

    fn track(number: u64) -> TrackRef {
        let run = RunId { record: [0; 16], nonce: 0 };
        TrackRef { run, track: TrackId(number) }
    }

    fn items(track: TrackRef, from: i64, to: i64, added: u32) -> ChangeKind {
        let range = TimeRange { start: at(from), end: at(to) };
        ChangeKind::Items { track, range, added: Count::new(added) }
    }

    /// Every change from `from` on.
    fn read_from(changes: &Changes, from: Position) -> Vec<Reading> {
        let mut read = Vec::new();
        let mut at = from;
        while let Some(reading) = changes.read(at) {
            at = match reading {
                Reading::Change(_) => at.next(),
                Reading::Missed { to } => to,
            };
            read.push(reading);
        }
        read
    }

    #[test]
    fn a_reader_reads_on_from_where_it_was() {
        let mut changes = Changes::default();
        changes.note(ChangeKind::Tapes, at(0));
        let from = changes.next();
        assert_eq!(changes.read(from), None, "nothing new yet");
        changes.note(ChangeKind::View, at(1));
        changes.note(ChangeKind::Layout, at(1));
        let both = [Reading::Change(ChangeKind::View), Reading::Change(ChangeKind::Layout)];
        assert_eq!(read_from(&changes, from), both);
    }

    #[test]
    fn a_reader_from_before_the_kept_changes_missed_some() {
        let mut changes = Changes::default();
        let first = changes.next();
        for _ in 0..CHANGES_KEPT_MAX {
            changes.note(ChangeKind::View, at(0));
        }
        assert_eq!(changes.read(first), Some(Reading::Change(ChangeKind::View)), "all are kept");
        changes.note(ChangeKind::Tapes, at(0));
        assert_eq!(changes.read(first), Some(Reading::Missed { to: first.next() }), "the first made room");
        let read = read_from(&changes, first);
        assert_eq!(read.len(), CHANGES_KEPT_MAX + 1, "what it missed, then every change kept");
        assert_eq!(read.last(), Some(&Reading::Change(ChangeKind::Tapes)));
    }

    #[test]
    fn appends_to_a_track_fold_into_one_change_per_time() {
        let mut changes = Changes::default();
        let from = changes.next();
        changes.note(items(track(1), 0, 10, 1), at(0));
        changes.note(items(track(1), 20, 30, 2), at(100));
        changes.note(items(track(1), 5, 25, 3), at(200));
        assert_eq!(read_from(&changes, from), [Reading::Change(items(track(1), 0, 10, 1))], "the first at once");
        assert_eq!(changes.held_until(), Some(at(250)));

        changes.end_folds(at(250));
        let folded = Reading::Change(items(track(1), 5, 30, 5));
        assert_eq!(read_from(&changes, from.next()), [folded], "the rest as one");
        assert_eq!(changes.held_until(), None);

        changes.note(items(track(1), 40, 50, 1), at(300));
        assert_eq!(changes.held_until(), Some(at(500)), "a fold starts with each change");
    }

    #[test]
    fn other_tracks_and_later_appends_are_changes_at_once() {
        let mut changes = Changes::default();
        let from = changes.next();
        changes.note(items(track(1), 0, 10, 1), at(0));
        changes.note(items(track(2), 0, 10, 1), at(1));
        changes.note(items(track(1), 300, 310, 1), at(300));
        assert_eq!(read_from(&changes, from).len(), 3);
        assert_eq!(changes.held_until(), None);
    }

    #[test]
    fn appends_past_the_folds_are_changes_of_their_own() {
        let mut changes = Changes::default();
        for number in 0..FOLDS_MAX as u64 {
            changes.note(items(track(number), 0, 1, 1), at(0));
        }
        let from = changes.next();
        let one_more = items(track(u64::MAX), 0, 1, 1);
        changes.note(one_more, at(0));
        changes.note(one_more, at(0));
        assert_eq!(read_from(&changes, from), [Reading::Change(one_more); 2]);
    }
}
