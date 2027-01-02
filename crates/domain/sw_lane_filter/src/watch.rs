//! A condition on one track of a recording that goes on (SCR-15): which of its new items match, each told once.
//!
//! It is a filter as a lane takes it, asked as the track grows. It reads what the store holds, as a window does, so it can
//! fall behind the recording and never slows it. What was dropped from memory before it was judged is counted.

use crate::fields::{Of, Rule};
use crate::judge::piece;
use crate::open::{Open, Seen};
use crate::results::{Numbers, Piece};
use crate::{Fields, Source};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use sw_api_types::{SessionTime, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::Store;
use sw_track_reads::{Opened, Placed};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most items judged by one look: one that has more to do says so, and is asked again.
const LOOK_ITEMS_MAX: Count<Item, u64> = Count::new(16_384);

/// A condition on a track of a recording, as far as it was judged.
#[derive(Debug)]
pub struct Watch {
    track: TrackRef,
    text: Arc<str>,
    /// How the items are judged; `None` before the track was there.
    rule: Option<(Fields, Rule)>,
    /// The first number not judged.
    next: u64,
    /// The judged items whose numbers are not final.
    open: Open,
    /// How many matches of each start were told and are judged again, as an item came out of order before them.
    told: BTreeMap<Tick, u64>,
    missed: Count<Item, u64>,
    unread: Count<Item, u64>,
}

/// What a look found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watched {
    /// When each item that matches starts, in their order; none was told before.
    pub matches: Vec<SessionTime>,
    /// When the last item judged starts; `None` when there was none.
    pub read_to: Option<SessionTime>,
    /// How many items were gone from memory before they were judged, since the watch began.
    pub missed: Count<Item, u64>,
    /// How many items did not read, or not with what the condition asks, since the watch began.
    pub unread: Count<Item, u64>,
    /// Whether there are more items to judge now.
    pub is_behind: bool,
}

impl Watch {
    /// Watches `track` for items that pass the filter `text`, from its first item on.
    #[must_use]
    pub fn new(track: TrackRef, text: &str) -> Self {
        Self {
            track,
            text: text.into(),
            rule: None,
            next: 0,
            open: Open::default(),
            told: BTreeMap::new(),
            missed: Count::new(0),
            unread: Count::new(0),
        }
    }

    /// Judges what came since the last look. It reads the store: never on a thread that draws or serves calls.
    ///
    /// # Errors
    ///
    /// Why it cannot judge now, in words: the track is not there yet, or the filter does not suit it. The next look goes on
    /// where this one stood.
    pub fn look(&mut self, source: &dyn Source) -> Result<Watched, String> {
        let store = source.store().ok_or("the project closed")?;
        let placed: Placed = source.open(self.track)?;
        let opened = Opened::new(&placed).map_err(|error| error.to_string())?;
        self.read_rule(source, &opened)?;
        let numbers = opened.reader.numbers().unwrap_or_default();
        self.skip_gone(numbers.first);
        let moved = self.open.moved(|ordinals| opened.reader.numbered(ordinals));
        if let Some(from) = moved.map_err(|error| error.to_string())? {
            self.judge_again(from);
        }
        let end = numbers.end.min(self.next.saturating_add(LOOK_ITEMS_MAX.get()));
        let mut found = Watched::default();
        if self.next < end {
            let judged = self.judge((&store, &opened), self.next..end)?;
            let time = |at: Tick| SessionTime::new(Nanos::new(at.0.saturating_add(placed.shift.0)));
            found.read_to = judged.seen.last().map(|(_, seen)| time(seen.start));
            found.matches = self.new_matches(&judged).into_iter().map(time).collect();
            self.unread = Count::new(self.unread.get().saturating_add(judged.unread.len() as u64));
            self.open.add(judged);
            self.next = end;
        }
        found.is_behind = self.next < numbers.end;
        if !found.is_behind {
            self.told.clear();
        }
        // what is final is told and not looked at again
        drop(self.open.settle(numbers.stable));
        (found.missed, found.unread) = (self.missed, self.unread);
        Ok(found)
    }

    /// Reads the filter for the items of `opened`, again when another file names the signals of its frames since.
    fn read_rule(&mut self, source: &dyn Source, opened: &Opened<'_>) -> Result<(), String> {
        let database = if Fields::has_database(opened) {
            source.database(self.track)?
        } else {
            None
        };
        let is_same = self.rule.as_ref().is_some_and(|(fields, _)| match (&fields.of, &database) {
            (Of::Can(Some(had)), Some(now)) => Arc::ptr_eq(had, now),
            (Of::Can(had), now) => had.is_none() && now.is_none(),
            _ => true,
        });
        if !is_same {
            let fields = Fields::of(opened, database).map_err(|error| error.to_string())?.map_err(|why| why.to_string())?;
            let rule = fields.kept(&self.text, source.language().as_deref()).map_err(|error| error.to_string())?;
            self.rule = Some((fields, rule));
        }
        Ok(())
    }

    fn judge(&self, (store, opened): (&Store, &Opened<'_>), ordinals: Range<u64>) -> Result<Piece, String> {
        let (fields, rule) = self.rule.as_ref().ok_or("the condition was not read")?;
        // with what each was: an item that comes out of order gives those after it another number
        piece((store, self.track, opened), (&fields.of, rule), (ordinals, Numbers::Open))
    }

    /// Counts the items before `first` that were never judged: memory holds them no more.
    fn skip_gone(&mut self, first: u64) {
        drop(self.open.settle(first));
        let gone = first.saturating_sub(self.next);
        self.missed = Count::new(self.missed.get().saturating_add(gone));
        self.next = self.next.max(first);
    }

    /// Takes the items from `from` on as not judged, and remembers which matches were told.
    fn judge_again(&mut self, from: u64) {
        let (matches, _) = self.open.named();
        let starts: Vec<Tick> = matches
            .filter(|ordinal| *ordinal >= from)
            .filter_map(|ordinal| self.open.start_of(ordinal))
            .collect();
        for start in starts {
            let count = self.told.entry(start).or_default();
            *count = count.saturating_add(1);
        }
        self.open.forget_from(from);
        self.next = from;
    }

    /// The starts of the matches of `judged` that were not told yet.
    fn new_matches(&mut self, judged: &Piece) -> Vec<Tick> {
        let seen: BTreeMap<u64, Seen> = judged.seen.iter().copied().collect();
        let starts = judged.matches.iter().filter_map(|ordinal| seen.get(ordinal)).map(|seen| seen.start);
        let told = &mut self.told;
        let is_new = |start: &Tick| match told.get_mut(start) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        };
        starts.filter(is_new).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Watch;
    use crate::open::Seen;
    use crate::results::Piece;
    use sw_api_types::{RunId, TrackId, TrackRef};
    use sw_capture::Tick;
    use sw_reader::NumberedItem;
    use ww_si::Count;

    fn watch() -> Watch {
        let run = RunId { record: [1; 16], nonce: 0 };
        Watch::new(TrackRef { run, track: TrackId(1) }, "error")
    }

    /// Judges the items that start at `starts`, numbered from `first`; all match. The starts told as new.
    fn judge(watch: &mut Watch, first: u64, starts: &[i64]) -> Vec<i64> {
        let items: Vec<NumberedItem> = (first..)
            .zip(starts)
            .map(|(ordinal, start)| NumberedItem { ordinal, start: Tick(*start), flags: 0, payload: Vec::new() })
            .collect();
        let judged = Piece {
            seen: items.iter().map(|item| (item.ordinal, Seen::of(item))).collect(),
            matches: items.iter().map(|item| item.ordinal).collect(),
            unread: Vec::new(),
        };
        let new = watch.new_matches(&judged);
        watch.open.add(judged);
        watch.next = first + items.len() as u64;
        new.into_iter().map(|start| start.0).collect()
    }

    #[test]
    fn a_match_that_an_item_out_of_order_moves_is_told_once() {
        let mut watch = watch();
        assert_eq!(judge(&mut watch, 0, &[10, 20, 20]), [10, 20, 20]);
        watch.judge_again(1);
        assert_eq!(watch.next, 1);
        assert_eq!(judge(&mut watch, 1, &[15, 20, 20, 20]), [15, 20], "the late one, and a third at 20");
    }

    #[test]
    fn what_memory_dropped_before_it_was_judged_is_counted() {
        let mut watch = watch();
        judge(&mut watch, 0, &[10, 20]);
        watch.skip_gone(1);
        assert_eq!(watch.missed, Count::new(0), "one that was judged is not missed");
        watch.skip_gone(5);
        assert_eq!((watch.missed, watch.next), (Count::new(3), 5));
    }
}
