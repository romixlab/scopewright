//! The second track of an operator of two: its values at the times of the first, straight between its samples.

use super::{Error, scaled};
use eventfull_core::{RunId, Tick, TickSpan};
use eventfull_series_op::Source;
use eventfull_store::{ChainReader, HeldRun, NumberBufs, ProjectPieces, Store, zero_of};
use ww_tape::{ItemNum, SeriesStretch, SeriesTimeline};

/// The second track, its run held open while it is read.
pub(super) struct Second {
    pub(super) run: RunId,
    pub(super) source: Source,
    held: HeldRun,
    /// Whether its run was still written at the last refresh: what it lacks may come.
    grows: bool,
    bufs: NumberBufs,
    points: Points,
}

/// Samples of the second track around the times asked for.
#[derive(Debug, Default)]
struct Points {
    /// Values a sample holds: one a channel.
    channels: usize,
    ticks: Vec<Tick>,
    /// Every channel's value, sample after sample.
    values: Vec<f64>,
    /// Whether the sample follows on the one before, with no gap between.
    joined: Vec<bool>,
}

impl Second {
    pub(super) fn of(store: &Store, run: RunId, source: Source, held: HeldRun) -> Self {
        let points = Points { channels: channels(&source), ..Points::default() };
        Self {
            run,
            source,
            held,
            grows: store.is_written(run),
            bufs: NumberBufs::default(),
            points,
        }
    }

    /// Takes up what its writer added.
    pub(super) fn refresh(&mut self, store: &Store) -> Result<(), Error> {
        // asked before the samples are: what a run that ended held is then all there
        self.grows = store.is_written(self.run);
        store.refresh_held(&mut self.held).failed.map_or(Ok(()), |error| Err(error.into()))
    }

    /// The last tick its values are settled for; `None`: for every one, as its run ended.
    pub(super) fn settled(&self) -> Result<Option<i64>, Error> {
        if !self.grows {
            return Ok(None);
        }
        Ok(Some(self.chain().sealed_end(self.source.track)?.last_tick.unwrap_or(i64::MIN)))
    }

    fn chain(&self) -> &ChainReader<ProjectPieces> {
        self.held.chain_of(self.source.track)
    }

    /// The values of every channel at each of `ticks`, in rising order, in `out`: NaN in a gap and where it does not reach.
    pub(super) fn at(&mut self, ticks: &[Tick], out: &mut Vec<f64>) -> Result<(), Error> {
        out.clear();
        self.read_around(ticks)?;
        let mut next = 0;
        for &tick in ticks {
            next += self.points.ticks.iter().skip(next).take_while(|at| **at <= tick).count();
            self.points.between(next, tick, out);
        }
        Ok(())
    }

    /// Reads the samples from the last at or before the first of `ticks` to the first at or after the last.
    fn read_around(&mut self, ticks: &[Tick]) -> Result<(), Error> {
        self.points.clear();
        let (Some(&from), Some(&to)) = (ticks.first(), ticks.last()) else {
            return Ok(());
        };
        let chain = self.held.chain_of(self.source.track);
        let (timeline, _damage) = chain.series_timeline(self.source.track)?;
        let zero = zero_of(&self.source.element);
        let stretches = timeline.stretches();
        let starts = |stretch: &SeriesStretch| stretch.grid.tick(timeline.period(), stretch.first_item).map(Tick);
        // the last stretch that starts at or before the first tick
        let first = stretches.partition_point(|stretch| starts(stretch).is_some_and(|at| at <= from)).saturating_sub(1);
        let mut before: Option<&SeriesStretch> = None;
        for stretch in stretches.iter().skip(first) {
            let is_joined = before.is_some_and(|before| before.end_item == stretch.first_item && before.grid.same_grid(&stretch.grid));
            let (points, scale) = (&mut self.points, stretch.grid.scale.to_f64());
            let mut next = is_joined.then_some(stretch.first_item.get());
            let mut push = |first: u64, values: &[f64]| {
                points.push((&timeline, stretch), (first, next == Some(first)), values, |number| scaled(number, zero, scale));
                next = Some(first + (values.len() / points.channels.max(1)) as u64);
            };
            chain.visit_numbers(self.source.track, around(&timeline, stretch, (from, to)), &mut self.bufs, &mut push)?;
            if starts(stretch).is_none_or(|at| at >= to) {
                break;
            }
            before = Some(stretch);
        }
        Ok(())
    }
}

/// The samples of `stretch` from the last at or before `from` to the first at or after `to`.
fn around(timeline: &SeriesTimeline, stretch: &SeriesStretch, (from, to): (Tick, Tick)) -> core::ops::Range<u64> {
    let first_after = |tick: Tick| {
        let span = TickSpan::new(tick, Tick(i64::MAX));
        eventfull_follow::within(stretch, timeline.period(), span).0
    };
    let start = first_after(Tick(from.0.saturating_add(1))).saturating_sub(1).max(stretch.first_item.get());
    let end = first_after(to).saturating_add(1).min(stretch.end_item.get());
    start..end.max(start)
}

/// The channels of `source`, one value each.
pub(super) fn channels(source: &Source) -> usize {
    usize::try_from(source.channels).unwrap_or(usize::MAX)
}

impl Points {
    fn clear(&mut self) {
        self.ticks.clear();
        self.values.clear();
        self.joined.clear();
    }

    /// Adds the samples of `stretch` from `first`, `numbers` of every channel; the first follows on the last one here
    /// where `is_joined`.
    fn push(
        &mut self,
        (timeline, stretch): (&SeriesTimeline, &SeriesStretch),
        (first, is_joined): (u64, bool),
        numbers: &[f64],
        value: impl Fn(f64) -> f64,
    ) {
        let mut is_joined = is_joined;
        for (item, sample) in (first..).zip(numbers.chunks_exact(self.channels.max(1))) {
            // a tick past 64 bits is none that is asked for
            let Some(tick) = stretch.grid.tick(timeline.period(), ItemNum::new(item)) else {
                return;
            };
            self.ticks.push(Tick(tick));
            self.values.extend(sample.iter().map(|number| value(*number)));
            self.joined.push(is_joined);
            is_joined = true;
        }
    }

    /// Every channel of sample `at`.
    fn sample(&self, at: usize) -> &[f64] {
        let start = at.saturating_mul(self.channels);
        self.values.get(start..start.saturating_add(self.channels)).unwrap_or_default()
    }

    /// Adds to `out` every channel's value at `tick`, where sample `next` is the first after it.
    fn between(&self, next: usize, tick: Tick, out: &mut Vec<f64>) {
        let before = next.checked_sub(1).and_then(|at| Some((*self.ticks.get(at)?, self.sample(at))));
        let after = self
            .ticks
            .get(next)
            .filter(|_| self.joined.get(next) == Some(&true))
            .map(|at| (*at, self.sample(next)));
        match (before, after) {
            (Some((at, values)), _) if at == tick => out.extend_from_slice(values),
            (Some((from, low)), Some((to, high))) => {
                let share = part(from, tick) / part(from, to);
                out.extend(low.iter().zip(high).map(|(low, high)| (high - low).mul_add(share, *low)));
            }
            _ => out.extend(core::iter::repeat_n(f64::NAN, self.channels)),
        }
    }
}

/// The ticks from `from` to `to`.
#[expect(
    clippy::cast_precision_loss,
    reason = "the distance of two neighbouring samples, a share of which is taken"
)]
fn part(from: Tick, to: Tick) -> f64 {
    to.0.saturating_sub(from.0) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples of one channel, a gap before the one at tick 40.
    fn points() -> Points {
        Points {
            channels: 1,
            ticks: [0, 10, 40, 50].map(Tick).to_vec(),
            values: vec![1.0, 3.0, 7.0, 5.0],
            joined: vec![false, true, false, true],
        }
    }

    /// The value at `tick`, where sample `next` is the first after it.
    fn at(next: usize, tick: i64) -> Option<f64> {
        let mut out = Vec::new();
        points().between(next, Tick(tick), &mut out);
        out.first().copied().filter(|value| value.is_finite())
    }

    #[test]
    fn a_value_lies_straight_between_two_samples() {
        assert_eq!(at(1, 0), Some(1.0), "on a sample");
        assert_eq!(at(1, 5), Some(2.0), "half way");
        assert_eq!(at(4, 50), Some(5.0), "on the last");
    }

    #[test]
    fn a_gap_and_the_outside_have_no_value() {
        assert_eq!(at(0, -1), None, "before the first");
        assert_eq!(at(2, 10), Some(3.0), "the last before the gap");
        assert_eq!(at(2, 11), None, "in the gap");
        assert_eq!(at(4, 51), None, "after the last");
    }
}
