//! Which items of a run are judged, by their numbers.

use std::ops::Range;

/// The items judged so far, as ranges in order that do not touch.
#[derive(Debug, Default)]
pub(crate) struct Judged(Vec<Range<u64>>);

impl Judged {
    /// The next items of `all` that are not judged, at most `piece_max`: those of `first` before the others.
    pub(crate) fn next(&self, all: &Range<u64>, first: Option<&Range<u64>>, piece_max: u64) -> Option<Range<u64>> {
        let within = first.map(|first| first.start.max(all.start)..first.end.min(all.end));
        within.and_then(|within| self.missing(&within, piece_max)).or_else(|| self.missing(all, piece_max))
    }

    /// The first items of `within` that are not judged, at most `piece_max`.
    pub(crate) fn missing(&self, within: &Range<u64>, piece_max: u64) -> Option<Range<u64>> {
        let mut from = within.start;
        let after = self.0.partition_point(|judged| judged.end <= from);
        let mut rest = self.0.get(after..).unwrap_or_default().iter();
        let mut next = rest.next();
        if let Some(judged) = next.filter(|judged| judged.start <= from) {
            from = judged.end;
            next = rest.next();
        }
        let to = next.map_or(within.end, |judged| judged.start.min(within.end));
        (from < to).then(|| from..to.min(from.saturating_add(piece_max)))
    }

    /// Notes that `range` is judged.
    pub(crate) fn add(&mut self, range: Range<u64>) {
        if range.is_empty() {
            return;
        }
        let from = self.0.partition_point(|judged| judged.end < range.start);
        let to = self.0.partition_point(|judged| judged.start <= range.end);
        let touched = self.0.get(from..to).unwrap_or_default();
        let start = touched.first().map_or(range.start, |first| first.start.min(range.start));
        let end = touched.last().map_or(range.end, |last| last.end.max(range.end));
        self.0.splice(from..to, [start..end]);
    }

    /// Forgets that `range` is judged.
    pub(crate) fn forget(&mut self, range: &Range<u64>) {
        let cut = |judged: Range<u64>| [judged.start..judged.end.min(range.start), judged.start.max(range.end)..judged.end];
        let kept = std::mem::take(&mut self.0).into_iter().flat_map(cut);
        self.0 = kept.filter(|judged| !judged.is_empty()).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn judged(ranges: &[Range<u64>]) -> Judged {
        let mut judged = Judged::default();
        for range in ranges {
            judged.add(range.clone());
        }
        judged
    }

    #[test]
    fn the_visible_part_comes_first_then_the_rest_from_the_start() {
        let mut all = judged(&[]);
        let mut order = Vec::new();
        while let Some(next) = all.next(&(0..10), Some(&(6..8)), 4) {
            order.push(next.clone());
            all.add(next);
        }
        assert_eq!(order, [6..8, 0..4, 4..6, 8..10]);
    }

    #[test]
    fn ranges_that_touch_are_one_and_a_part_forgotten_is_judged_again() {
        let mut all = judged(&[4..6, 0..2, 2..4, 8..9]);
        assert_eq!(all.0, [0..6, 8..9]);
        all.forget(&(1..3));
        assert_eq!(all.0, [0..1, 3..6, 8..9]);
        assert_eq!(all.next(&(0..9), None, 10), Some(1..3));
        all.forget(&(5..u64::MAX));
        assert_eq!(all.0, [0..1, 3..5]);
    }

    #[test]
    fn items_that_came_later_are_not_judged() {
        let all = judged(&[0..5]);
        assert_eq!(all.next(&(0..5), Some(&(1..3)), 4), None);
        assert_eq!(all.next(&(2..7), Some(&(9..12)), 4), Some(5..7));
    }
}
