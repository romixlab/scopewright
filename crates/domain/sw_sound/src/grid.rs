//! Where the samples of a series track stand: on one grid at the track's rate, with the gaps between them.

use crate::SoundError;
use crate::track::chain;
use eventfull_core::TrackId;
use eventfull_sound::TICKS_PER_SECOND;
use eventfull_store::HeldRun;
use eventfull_time::Tick;
use std::num::NonZeroU32;

/// Samples that follow each other without a gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stretch {
    /// The place of its first sample on the grid.
    at: i64,
    /// The place just after its last sample.
    end: i64,
    /// The item number of its first sample.
    item: u64,
}

/// Items of a track, by their numbers, and the place on the grid where the first of them stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub items: core::ops::Range<u64>,
    pub at: i64,
}

/// The samples of a track, each with its place: the samples a constant rate would have given since the origin.
///
/// A take that lost frames has a gap there, so what follows it stands where it was heard.
#[derive(Clone, Debug)]
pub(crate) struct Grid {
    /// The tick of place 0, on the run's clock.
    origin: Tick,
    /// In the order of their places, none overlapping; at least one.
    stretches: Vec<Stretch>,
}

impl Grid {
    /// The samples of `track` in `held` at `rate` samples a second: place 0 at `origin`, or without one at the track's
    /// first sample.
    ///
    /// # Errors
    ///
    /// [SoundError::NotSound] for a track without samples; [SoundError::Store] when the store refuses the read.
    pub(crate) fn of(held: &HeldRun, track: TrackId, rate: NonZeroU32, origin: Option<Tick>) -> Result<Self, SoundError> {
        let (timeline, _) = chain(held, track).series_timeline(track)?;
        let ticks = timeline.stretches().iter().map(|stretch| Some((timeline.tick(stretch.first_item)?, stretch)));
        let ticks: Vec<_> = ticks.collect::<Option<_>>().ok_or(SoundError::NotSound("a sample has no tick"))?;
        let first = ticks.first().map(|(tick, _)| Tick(*tick)).ok_or(SoundError::NotSound("it has no samples"))?;
        let origin = origin.unwrap_or(first);
        let mut stretches: Vec<Stretch> = Vec::with_capacity(ticks.len());
        for (tick, stretch) in ticks {
            let item = stretch.first_item.get();
            let samples = i64::try_from(stretch.end_item.get().saturating_sub(item)).ok();
            let after = (i128::from(tick) - i128::from(origin.0)) * i128::from(rate.get());
            let place = i64::try_from(div_round(after, i128::from(TICKS_PER_SECOND))).ok();
            // a tick is rounded down: one a hair early never puts a sample over the one before
            let place = place.map(|place| stretches.last().map_or(place, |before| place.max(before.end)));
            let end = place.zip(samples).and_then(|(place, samples)| place.checked_add(samples));
            let (at, end) = place.zip(end).ok_or(SoundError::NotSound("it has too many samples"))?;
            stretches.push(Stretch { at, end, item });
        }
        Ok(Self { origin, stretches })
    }

    /// The tick of place 0, on the run's clock.
    pub(crate) const fn origin(&self) -> Tick {
        self.origin
    }

    /// The place just after the last sample.
    pub(crate) fn end(&self) -> i64 {
        self.stretches.last().map_or(0, |last| last.end)
    }

    /// The numbers of the first item and of the one after the last.
    pub(crate) fn items(&self) -> core::ops::Range<u64> {
        let first = self.stretches.first().map_or(0, |first| first.item);
        let last = self.stretches.last();
        first..last.map_or(first, |last| last.item.saturating_add(last.end.abs_diff(last.at)))
    }

    /// The items at the places `from..to`, piece by piece; between two pieces is a gap.
    pub(crate) fn pieces(&self, from: i64, to: i64) -> impl Iterator<Item = Piece> + '_ {
        let first = self.stretches.partition_point(|stretch| stretch.end <= from);
        let within = self.stretches.iter().skip(first).take_while(move |stretch| stretch.at < to);
        within.map(move |stretch| {
            let (at, end) = (stretch.at.max(from), stretch.end.min(to));
            let item = |place: i64| stretch.item.saturating_add(place.abs_diff(stretch.at));
            Piece { items: item(at)..item(end), at }
        })
    }
}

/// `a / b` rounded to the nearest, halves up, for `b` above 0.
pub(crate) const fn div_round(a: i128, b: i128) -> i128 {
    (2 * a + b).div_euclid(2 * b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items 5 to 14 at the places 0 to 9, a gap of 10, then items 15 to 19.
    fn gapped() -> Grid {
        let stretches = vec![Stretch { at: 0, end: 10, item: 5 }, Stretch { at: 20, end: 25, item: 15 }];
        Grid { origin: Tick(0), stretches }
    }

    #[test]
    fn a_span_over_a_gap_gives_the_items_on_both_sides_at_their_places() {
        let pieces: Vec<_> = gapped().pieces(8, 22).collect();
        assert_eq!(pieces, [Piece { items: 13..15, at: 8 }, Piece { items: 15..17, at: 20 }]);
        assert_eq!(gapped().pieces(10, 20).count(), 0, "a gap holds no item");
        assert_eq!(gapped().pieces(25, 90).count(), 0, "nor does what comes after the end");
    }

    #[test]
    fn the_end_counts_the_gap_and_the_items_do_not() {
        assert_eq!(gapped().end(), 25);
        assert_eq!(gapped().items(), 5..20);
    }
}
