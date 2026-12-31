//! The judged items whose numbers are not final: one that comes out of order takes the number of a later one, and all after it
//! move on. Kept is what each was, so only those that moved are judged again.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Range;
use sw_capture::Tick;
use sw_reader::NumberedItem;

/// What tells an item from another one that has its number later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    /// When it starts, on the clock of its track.
    pub(crate) start: Tick,
    /// A hash of its flags and its bytes.
    held: u64,
}

impl Seen {
    pub(crate) fn of(item: &NumberedItem) -> Self {
        let mut held = DefaultHasher::new();
        item.flags.hash(&mut held);
        item.payload.hash(&mut held);
        Self { start: item.start, held: held.finish() }
    }
}

/// The judged items whose numbers are not final, as they were when they were judged.
#[derive(Debug, Default)]
pub(crate) struct Open(BTreeMap<u64, Seen>);

impl Open {
    /// Notes the items `seen`, each by its number.
    pub(crate) fn add(&mut self, seen: impl IntoIterator<Item = (u64, Seen)>) {
        self.0.extend(seen);
    }

    /// The number of the first one.
    pub(crate) fn first(&self) -> Option<u64> {
        self.0.first_key_value().map(|(ordinal, _)| *ordinal)
    }

    /// Lets go of those before `ordinal`: their numbers are final, or they are held no more.
    pub(crate) fn settle(&mut self, ordinal: u64) {
        self.0 = self.0.split_off(&ordinal);
    }

    /// Lets go of those from `ordinal` on: they are not judged any more.
    pub(crate) fn forget_from(&mut self, ordinal: u64) {
        drop(self.0.split_off(&ordinal));
    }

    /// The first number that another item has now, as `read` gives the items of a range of numbers.
    ///
    /// # Errors
    ///
    /// The error of `read`.
    pub(crate) fn moved<I, E>(&self, read: impl Fn(Range<u64>) -> I) -> Result<Option<u64>, E>
    where
        I: Iterator<Item = Result<NumberedItem, E>>,
    {
        let (Some(first), Some((last, _))) = (self.first(), self.0.last_key_value()) else {
            return Ok(None);
        };
        let mut now = read(first..last.saturating_add(1));
        let mut item = now.next().transpose()?;
        for (ordinal, seen) in &self.0 {
            // what is not judged lies between
            while item.as_ref().is_some_and(|item| item.ordinal < *ordinal) {
                item = now.next().transpose()?;
            }
            if item.as_ref().is_none_or(|item| item.ordinal != *ordinal || Seen::of(item) != *seen) {
                return Ok(Some(*ordinal));
            }
        }
        Ok(None)
    }

    /// Whether the last one still has its number. On a track of states, where no two start together, so have all before it.
    ///
    /// # Errors
    ///
    /// The error of `read`.
    pub(crate) fn is_last_there<I, E>(&self, read: impl Fn(Range<u64>) -> I) -> Result<bool, E>
    where
        I: Iterator<Item = Result<NumberedItem, E>>,
    {
        let Some((last, seen)) = self.0.last_key_value() else {
            return Ok(true);
        };
        let now = read(*last..last.saturating_add(1)).next().transpose()?;
        Ok(now.is_some_and(|item| item.ordinal == *last && Seen::of(&item) == *seen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    /// The items that start at `starts`, numbered in their order, each with its byte.
    fn items(starts: &[(i64, u8)]) -> Vec<NumberedItem> {
        let numbered = (0..).zip(starts);
        numbered
            .map(|(ordinal, (start, byte))| NumberedItem { ordinal, start: Tick(*start), flags: 0, payload: vec![*byte] })
            .collect()
    }

    fn open(items: &[NumberedItem]) -> Open {
        let mut open = Open::default();
        open.add(items.iter().map(|item| (item.ordinal, Seen::of(item))));
        open
    }

    fn moved(open: &Open, now: &[NumberedItem]) -> Option<u64> {
        let read = |range: Range<u64>| now.iter().filter(move |item| range.contains(&item.ordinal)).cloned().map(Ok::<_, Infallible>);
        open.moved(read).expect("it reads")
    }

    #[test]
    fn an_item_put_between_moves_those_after_it_alone() {
        let before = items(&[(10, 1), (20, 2), (30, 3)]);
        let judged = open(&before);
        assert_eq!(moved(&judged, &before), None);
        assert_eq!(moved(&judged, &items(&[(10, 1), (20, 2), (30, 3), (40, 4)])), None, "one at the end moves none");
        assert_eq!(moved(&judged, &items(&[(10, 1), (15, 9), (20, 2), (30, 3)])), Some(1));
        assert_eq!(moved(&judged, &items(&[(10, 1), (20, 9), (20, 2), (30, 3)])), Some(1), "one of the same start too");
        assert_eq!(moved(&judged, &items(&[(10, 1), (20, 2)])), Some(2), "one that is gone");
    }

    #[test]
    fn items_not_judged_between_judged_ones_are_passed_over() {
        let before = items(&[(10, 1), (20, 2), (30, 3), (40, 4)]);
        let mut judged = open(&before[..1]);
        judged.add([(3, Seen::of(&before[3]))]);
        assert_eq!(moved(&judged, &before), None);
        assert_eq!(moved(&judged, &items(&[(10, 1), (20, 2), (25, 9), (30, 3), (40, 4)])), Some(3));
    }

    #[test]
    fn what_is_final_or_forgotten_is_kept_no_more() {
        let mut judged = open(&items(&[(10, 1), (20, 2), (30, 3)]));
        judged.settle(1);
        assert_eq!(judged.first(), Some(1));
        judged.forget_from(2);
        assert_eq!(judged.0.len(), 1);
    }
}
