//! Where the samples of a series lie in time: its stretches, each on one grid, and the samples counted over them.

use core::ops::Range;
use eventfull_store::{GridIndex, StoreError};
use ww_si::units::Item;
use ww_si::{Count, Magnitude};
use ww_tape::{ItemNum, Ratio64, SeriesGrid, SeriesTimeline};

/// The samples of a series held, or the time steps of a grid, in order of time. A sample's position counts those held
/// before it; its item number also counts those lost.
#[derive(Debug)]
pub(crate) struct Steps {
    period: Ratio64,
    stretches: Vec<Stretch>,
}

/// Samples in a row on one grid at one scale.
#[derive(Debug)]
struct Stretch {
    /// The position of its first sample.
    at: u64,
    /// The item number of its first sample.
    first: u64,
    count: Count<Item, u64>,
    grid: SeriesGrid,
}

impl Stretch {
    fn end(&self) -> u64 {
        self.at.saturating_add(self.count.get())
    }

    /// The tick of its sample `nth`, which may be the one past its last.
    fn tick(&self, period: Ratio64, nth: u64) -> i64 {
        let item = ItemNum::new(self.first.saturating_add(nth));
        self.grid.tick(period, item).unwrap_or(i64::MAX)
    }
}

/// A sample's item number and the ticks from it to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) item: u64,
    pub(crate) start: i64,
    pub(crate) end: i64,
}

impl Steps {
    pub(crate) fn of_series(timeline: &SeriesTimeline) -> Self {
        let held = timeline.stretches().iter();
        let held = held.map(|held| (held.first_item.get(), held.end_item.get().saturating_sub(held.first_item.get()), held.grid));
        Self::new(timeline.period(), held)
    }

    pub(crate) fn of_grid(index: &GridIndex) -> Self {
        Self::new(index.shape().period, index.stretches().map(|held| (held.first_item, held.count, held.grid)))
    }

    fn new(period: Ratio64, held: impl Iterator<Item = (u64, u64, SeriesGrid)>) -> Self {
        let mut at = 0_u64;
        let stretches = held.map(|(first, count, grid)| {
            let stretch = Stretch { at, first, count: Count::new(count), grid };
            at = stretch.end();
            stretch
        });
        Self { period, stretches: stretches.collect() }
    }

    /// The ticks from one sample to the next, exact.
    pub(crate) fn period(&self) -> Ratio64 {
        self.period
    }

    /// How many samples it holds.
    pub(crate) fn len(&self) -> u64 {
        self.stretches.last().map_or(0, Stretch::end)
    }

    /// The position of the first sample at `tick` or after it; [Self::len] when all are before.
    pub(crate) fn lower_bound(&self, tick: i64) -> u64 {
        let ends_before = |held: &Stretch| held.tick(self.period, held.count.get().saturating_sub(1)) < tick;
        let Some(held) = self.stretches.get(self.stretches.partition_point(ends_before)) else {
            return self.len();
        };
        let (mut low, mut high) = (0, held.count.get());
        while low < high {
            let middle = low + (high - low) / 2;
            if held.tick(self.period, middle) < tick {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        held.at.saturating_add(low)
    }

    /// The sample at `position`; `None` past the last.
    pub(crate) fn get(&self, position: u64) -> Option<Step> {
        let held = self.stretch(position)?;
        let nth = position.saturating_sub(held.at);
        Some(Step {
            item: held.first.saturating_add(nth),
            start: held.tick(self.period, nth),
            end: held.tick(self.period, nth.saturating_add(1)),
        })
    }

    /// The position of sample `item`; `None` for one not held.
    pub(crate) fn position(&self, item: u64) -> Option<u64> {
        let after = self.stretches.partition_point(|held| held.first <= item);
        let held = self.stretches.get(after.checked_sub(1)?)?;
        let nth = item.checked_sub(held.first)?;
        (nth < held.count.get()).then(|| held.at.saturating_add(nth))
    }

    /// The item numbers of the samples from `position` on that are held in a row, at most `count_max`.
    pub(crate) fn in_a_row(&self, position: u64, count_max: Count<Item, u64>) -> Range<u64> {
        let Some(held) = self.stretch(position) else { return 0..0 };
        let nth = position.saturating_sub(held.at);
        let first = held.first.saturating_add(nth);
        first..first.saturating_add(held.count.get().saturating_sub(nth).min(count_max.get()))
    }

    /// What a stored number of sample `item` is worth in the unit of the track.
    pub(crate) fn scale(&self, item: u64) -> Option<Magnitude> {
        let after = self.stretches.partition_point(|held| held.first <= item);
        Some(self.stretches.get(after.checked_sub(1)?)?.grid.scale)
    }

    fn stretch(&self, position: u64) -> Option<&Stretch> {
        let held = self.stretches.get(self.stretches.partition_point(|held| held.end() <= position))?;
        Some(held)
    }
}

/// Fails for the first of `damage`: a chunk the timeline of a series could not place, whose samples would be missing.
pub(crate) fn whole(damage: &[eventfull_store::Damage]) -> Result<(), StoreError> {
    damage.first().map_or(Ok(()), |first| Err(StoreError::Damaged(*first)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two samples from tick 100 on, then three from tick 1000 on after two lost ones; 10 ticks a sample.
    fn steps() -> Steps {
        let period = Ratio64::new(10, 1).expect("a period");
        let grid = |index, tick| SeriesGrid::start(index, tick, Magnitude::ONE);
        Steps::new(period, [(0, 2, grid(0, 100)), (4, 3, grid(4, 1_000))].into_iter())
    }

    #[test]
    fn a_position_counts_the_samples_held() {
        let steps = steps();
        assert_eq!(steps.len(), 5);
        let places: Vec<_> = (0..6).map(|at| steps.get(at).map(|step| (step.item, step.start, step.end))).collect();
        let expected = [
            Some((0, 100, 110)),
            Some((1, 110, 120)),
            Some((4, 1_000, 1_010)),
            Some((5, 1_010, 1_020)),
            Some((6, 1_020, 1_030)),
            None,
        ];
        assert_eq!(places, expected);
        let positions: Vec<_> = (0..8).map(|item| steps.position(item)).collect();
        assert_eq!(positions, [Some(0), Some(1), None, None, Some(2), Some(3), Some(4), None], "2 and 3 were lost");
    }

    #[test]
    fn the_first_sample_from_a_tick_on_is_found_over_gaps() {
        let steps = steps();
        let found: Vec<_> = [i64::MIN, 100, 101, 110, 111, 1_000, 1_001, 1_020, 1_021, i64::MAX]
            .map(|tick| steps.lower_bound(tick))
            .into();
        assert_eq!(found, [0, 0, 1, 1, 2, 2, 3, 4, 5, 5]);
    }

    #[test]
    fn samples_in_a_row_end_at_a_gap() {
        let steps = steps();
        assert_eq!([(1, 9), (2, 2), (5, 9)].map(|(at, most)| steps.in_a_row(at, Count::new(most))), [1..2, 4..6, 0..0]);
    }
}
