//! The judged items whose numbers are not final: one that comes out of order takes the number of a later one, and all after it
//! move on. Kept is what each was, so only those that moved are judged again.

use crate::results::Piece;
use std::collections::{BTreeMap, BTreeSet};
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

/// The judged items whose numbers are not final, as they were when they were judged. They are judged in their order, so they are
/// one range.
#[derive(Debug, Default)]
pub(crate) struct Open {
    seen: BTreeMap<u64, Seen>,
    matches: BTreeSet<u64>,
    unread: BTreeSet<u64>,
}

impl Open {
    /// Notes what the next items were judged as.
    pub(crate) fn add(&mut self, piece: Piece) {
        self.seen.extend(piece.seen);
        self.matches.extend(piece.matches);
        self.unread.extend(piece.unread);
    }

    /// The number of the first one.
    pub(crate) fn first(&self) -> Option<u64> {
        self.seen.first_key_value().map(|(ordinal, _)| *ordinal)
    }

    /// Their numbers; `None` without any.
    pub(crate) fn ordinals(&self) -> Option<Range<u64>> {
        let (last, _) = self.seen.last_key_value()?;
        Some(self.first()?..last.saturating_add(1))
    }

    /// Those that match, and those that do not read.
    pub(crate) fn named(&self) -> (impl Iterator<Item = u64> + '_, impl Iterator<Item = u64> + '_) {
        (self.matches.iter().copied(), self.unread.iter().copied())
    }

    /// When the one of the number `ordinal` starts.
    pub(crate) fn start_of(&self, ordinal: u64) -> Option<Tick> {
        self.seen.get(&ordinal).map(|seen| seen.start)
    }

    /// Lets go of those before `ordinal`, whose numbers are final or which are held no more: they and what they were judged as.
    pub(crate) fn settle(&mut self, ordinal: u64) -> Option<(Range<u64>, Piece)> {
        let rest = Self {
            seen: self.seen.split_off(&ordinal),
            matches: self.matches.split_off(&ordinal),
            unread: self.unread.split_off(&ordinal),
        };
        let settled = std::mem::replace(self, rest);
        let ordinals = settled.ordinals()?;
        let piece = Piece {
            seen: Vec::new(),
            matches: settled.matches.into_iter().collect(),
            unread: settled.unread.into_iter().collect(),
        };
        Some((ordinals, piece))
    }

    /// Lets go of those from `ordinal` on: they are not judged any more.
    pub(crate) fn forget_from(&mut self, ordinal: u64) {
        drop(self.seen.split_off(&ordinal));
        drop(self.matches.split_off(&ordinal));
        drop(self.unread.split_off(&ordinal));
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
        let Some(ordinals) = self.ordinals() else { return Ok(None) };
        let mut now = read(ordinals);
        let mut item = now.next().transpose()?;
        for (ordinal, seen) in &self.seen {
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

    /// Those with an odd byte match, one of 0 does not read.
    fn piece(items: &[NumberedItem]) -> Piece {
        let with = |is: fn(u8) -> bool| items.iter().filter(move |item| is(item.payload[0])).map(|item| item.ordinal).collect();
        Piece {
            seen: items.iter().map(|item| (item.ordinal, Seen::of(item))).collect(),
            matches: with(|byte| byte % 2 == 1),
            unread: with(|byte| byte == 0),
        }
    }

    fn open(items: &[NumberedItem]) -> Open {
        let mut open = Open::default();
        open.add(piece(items));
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
    fn what_is_final_leaves_with_its_verdicts_and_the_rest_stays() {
        let mut judged = open(&items(&[(10, 1), (20, 2), (30, 0), (40, 5)]));
        let (ordinals, settled) = judged.settle(3).expect("three are final");
        assert_eq!((ordinals, settled.matches, settled.unread), (0..3, vec![0], vec![2]));
        assert_eq!((judged.ordinals(), judged.start_of(3), judged.start_of(2)), (Some(3..4), Some(Tick(40)), None));
        assert!(judged.settle(3).is_none(), "nothing more is final");
    }

    #[test]
    fn what_is_forgotten_is_kept_no_more() {
        let mut judged = open(&items(&[(10, 1), (20, 2), (30, 3)]));
        judged.forget_from(2);
        assert_eq!(judged.ordinals(), Some(0..2));
        assert_eq!(judged.named().0.collect::<Vec<_>>(), [0]);
        judged.forget_from(0);
        assert_eq!(judged.ordinals(), None);
    }
}
