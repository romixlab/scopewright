//! The series an analysis script reads, out of the store: whole spans answered from the store's own summaries, their
//! samples read only where a summary does not decide.
//!
//! A summary node holds the least, the greatest and the sum of a stretch of samples. The mean of an hour takes a few
//! nodes and the samples at both ends. A crossing of a level lies only in a node whose least and greatest are on both
//! sides of it, or between two nodes.

use core::ops::Range;
use eventfull_follow::within;
use std::sync::Mutex;
use sw_api_types::{SessionTime, TrackId, TrackRef};
use sw_capture::eventfull_store::{HeldRun, NumberBufs, StoreError, zero_of};
use sw_capture::{Captures, Tick, TickSpan};
use sw_script::{Edge, Samples, Stats};
use ww_si::{Count, Nanos};
use ww_tape::{ElementDesc, ItemNum, ItemsOwned, SeriesTimeline};

use crate::work::locked;

/// Most samples read one by one without a look at their summary: reading them costs no more than finding their nodes.
const SCAN_MAX: u64 = 1 << 14;

/// Why a series is not one a script reads.
#[derive(Debug)]
pub(super) enum Unread {
    /// The store does not read it.
    Store(StoreError),
    /// Its run has no place on the session's clock, or its track holds no numbers.
    NoSeries,
}

impl core::fmt::Display for Unread {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "the input does not read: {error}"),
            Self::NoSeries => f.write_str("the input is no series of numbers on the session's clock"),
        }
    }
}

impl core::error::Error for Unread {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::NoSeries => None,
        }
    }
}

impl From<StoreError> for Unread {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// A series track as it is at one moment.
pub(super) struct StoreSamples {
    held: HeldRun,
    track: TrackId,
    element: ElementDesc,
    unit: String,
    /// What a tick of the run's clock lies before the session's time.
    shift: i64,
    /// The ticks read alone, of a result over a span.
    window: Option<TickSpan>,
    timeline: SeriesTimeline,
    /// The levels of its summaries, ascending, each with the samples of a node.
    levels: Vec<(u8, u64)>,
    /// The first read that failed: a script's call has no way to say so.
    failed: Mutex<Option<StoreError>>,
}

/// The numbers of a summary node, in the series' unit.
#[derive(Clone, Copy)]
struct Node {
    first: u64,
    items: u64,
    min: f64,
    max: f64,
    sum: f64,
}

/// What a walk does after a node.
enum Took {
    /// The node said enough.
    Whole,
    /// Its samples are needed.
    Open,
    /// The walk is over.
    Enough,
}

/// What a walk over a span of samples collects.
trait Collect {
    /// Takes a node instead of its samples, or asks for them.
    fn node(&mut self, node: &Node) -> Took;

    /// Takes samples from item `first` on: whether the walk goes on.
    fn samples(&mut self, first: u64, values: &[f64]) -> bool;
}

impl StoreSamples {
    /// The series of `input` in `captures` as it is now, `window` of it where one is given.
    ///
    /// # Errors
    ///
    /// [Unread] for a track that does not read or is no series of numbers.
    pub(super) fn open(captures: &Captures, input: TrackRef, window: Option<TickSpan>) -> Result<Self, Unread> {
        let held = captures.store().read_run(input.run)?;
        let place = captures.place_of(input.run).ok().flatten().ok_or(Unread::NoSeries)?;
        let reader = held.chain_of(input.track);
        let (element, unit) = {
            let described = reader.described();
            let def = described.track_by_id(input.track).ok_or(Unread::NoSeries)?;
            let ItemsOwned::Numbers { element, unit } = &def.items else {
                return Err(Unread::NoSeries);
            };
            let symbol = unit.as_ref().map(eventfull_view::inspect::words::unit_symbol);
            (*element, symbol.unwrap_or_default())
        };
        let (timeline, _damaged) = reader.series_timeline(input.track)?;
        let levels = reader.series_levels(input.track)?;
        Ok(Self {
            track: input.track,
            element,
            unit,
            shift: place.shift.0,
            window,
            timeline,
            levels,
            failed: Mutex::default(),
            held,
        })
    }

    /// The first read that failed since the last call.
    pub(super) fn failure(&self) -> Option<StoreError> {
        locked(&self.failed).take()
    }

    /// The items whose times lie from `from` up to `to`, a range per part that follows the one before without a hole
    /// in the items.
    fn items(&self, span: Option<TickSpan>) -> Vec<Range<u64>> {
        let period = self.timeline.period();
        let mut ranges: Vec<Range<u64>> = Vec::new();
        for stretch in self.timeline.stretches() {
            let (first, end) = within(stretch, period, span);
            if first >= end {
                continue;
            }
            match ranges.last_mut() {
                Some(last) if last.end == first => last.end = end,
                _ => ranges.push(first..end),
            }
        }
        ranges
    }

    /// The span from `from` up to `to` on the run's clock, cut to what is read; `None` for an empty one.
    fn ticks(&self, from: SessionTime, to: SessionTime) -> Option<TickSpan> {
        let own = |at: SessionTime| Tick(at.raw().saturating_sub(self.shift));
        let asked = TickSpan::new(own(from), own(to))?;
        let span = self.window.map_or(Some(asked), |window| window.intersect(asked))?;
        (span.start() < span.end()).then_some(span)
    }

    /// When sample `item` is, in session time.
    fn time_of(&self, item: u64) -> Option<SessionTime> {
        let tick = self.timeline.tick(ItemNum::new(item))?;
        Some(SessionTime::new(Nanos::new(tick.checked_add(self.shift)?)))
    }

    /// Hands the samples from `from` up to `to` to `take`, nodes of summaries first. A read that fails ends it and is
    /// kept for [Self::failure].
    fn collect(&self, from: SessionTime, to: SessionTime, take: &mut dyn Collect) {
        let Some(span) = self.ticks(from, to) else { return };
        let mut bufs = NumberBufs::default();
        for range in self.items(Some(span)) {
            match self.walk(range, &self.levels, (&mut bufs, take)) {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    locked(&self.failed).get_or_insert(error);
                    return;
                }
            }
        }
    }

    /// Hands the samples of `range` to `take`: the nodes of the highest of `levels` that lie in it, what is between
    /// them from the levels below. Whether the walk goes on.
    fn walk(&self, range: Range<u64>, levels: &[(u8, u64)], (bufs, take): (&mut NumberBufs, &mut dyn Collect)) -> Result<bool, StoreError> {
        let size = range.end.saturating_sub(range.start);
        if size == 0 {
            return Ok(true);
        }
        let fits = levels.partition_point(|(_, samples)| *samples <= size);
        let Some((&(level, _), lower)) = levels.get(..fits).and_then(<[_]>::split_last).filter(|_| size > SCAN_MAX) else {
            return self.scan(range, (bufs, take));
        };
        let mut next = range.start;
        for node in self.nodes(level, &range)? {
            let end = node.first.saturating_add(node.items);
            if node.first < next || end > range.end {
                continue;
            }
            if !self.walk(next..node.first, lower, (&mut *bufs, &mut *take))? {
                return Ok(false);
            }
            let on = match take.node(&node) {
                Took::Whole => true,
                Took::Open => self.walk(node.first..end, lower, (&mut *bufs, &mut *take))?,
                Took::Enough => false,
            };
            if !on {
                return Ok(false);
            }
            next = end;
        }
        self.walk(next..range.end, lower, (bufs, take))
    }

    /// The nodes of level `level` over `range`, in order, in the series' unit.
    fn nodes(&self, level: u8, range: &Range<u64>) -> Result<Vec<Node>, StoreError> {
        let read = self.held.chain_of(self.track).series_summaries(self.track, level, range.clone())?;
        // the summaries of an element with a zero of its own hold its distance times the zero's denominator
        let whole = self.element.zero.map_or(1.0, |zero| float(zero.parts().1));
        let mut nodes: Vec<Node> = read
            .nodes
            .iter()
            .filter_map(|node| {
                let channel = node.node.channels.first()?;
                let gain = node.node.scale.to_f64() / whole;
                let (one, other) = (channel.min.first()?.as_f64() * gain, channel.max.first()?.as_f64() * gain);
                Some(Node {
                    first: node.first_item,
                    items: node.items,
                    min: one.min(other),
                    max: one.max(other),
                    sum: channel.sum.first()? * gain,
                })
            })
            .collect();
        nodes.sort_by_key(|node| node.first);
        Ok(nodes)
    }

    /// Hands every sample of `range` to `take`, in the series' unit. Whether the walk goes on.
    fn scan(&self, range: Range<u64>, (bufs, take): (&mut NumberBufs, &mut dyn Collect)) -> Result<bool, StoreError> {
        let reader = self.held.chain_of(self.track);
        let zero = zero_of(&self.element);
        let (mut on, mut values) = (true, Vec::new());
        let mut next = range.start;
        while on && next < range.end {
            let Some(stretch) = self.timeline.stretch_of(ItemNum::new(next)) else {
                break;
            };
            let end = stretch.end_item.get().min(range.end).min(next.saturating_add(SCAN_MAX));
            let gain = stretch.grid.scale.to_f64();
            reader.visit_numbers(self.track, next..end, bufs, &mut |first, numbers| {
                if on {
                    values.clear();
                    values.extend(numbers.iter().map(|number| (number - zero) * gain));
                    on = take.samples(first, &values);
                }
            })?;
            next = end;
        }
        Ok(on)
    }
}

/// `count` as a float: rounded past 2^53, which no count of samples reaches.
#[expect(clippy::cast_precision_loss, reason = "rounded past 2^53, as the doc says")]
fn float(count: u64) -> f64 {
    count as f64
}

/// The least, the greatest and the sum of what a walk hands on.
#[derive(Default)]
struct Sum {
    count: u64,
    range: Option<(f64, f64)>,
    sum: f64,
}

impl Sum {
    fn add(&mut self, (min, max): (f64, f64), (sum, count): (f64, u64)) {
        let (low, high) = self.range.unwrap_or((min, max));
        self.range = Some((low.min(min), high.max(max)));
        self.sum += sum;
        self.count = self.count.saturating_add(count);
    }
}

impl Collect for Sum {
    fn node(&mut self, node: &Node) -> Took {
        self.add((node.min, node.max), (node.sum, node.items));
        Took::Whole
    }

    fn samples(&mut self, _first: u64, values: &[f64]) -> bool {
        for value in values {
            self.add((*value, *value), (*value, 1));
        }
        true
    }
}

/// The crossings of a level, as the items after them.
struct Crossings {
    level: f64,
    max: usize,
    /// Whether the sample before is below the level; `None` before the first.
    below: Option<bool>,
    found: Vec<(u64, bool)>,
}

impl Crossings {
    /// Takes that `item`, and those up to the next call, are `below` the level or not: whether more are wanted.
    fn side(&mut self, item: u64, below: bool) -> bool {
        if self.below.replace(below).is_some_and(|before| before != below) {
            self.found.push((item, !below));
        }
        self.found.len() < self.max
    }
}

impl Collect for Crossings {
    fn node(&mut self, node: &Node) -> Took {
        let below = node.max < self.level;
        if !below && node.min < self.level {
            return Took::Open;
        }
        if self.side(node.first, below) { Took::Whole } else { Took::Enough }
    }

    fn samples(&mut self, first: u64, values: &[f64]) -> bool {
        (first..).zip(values).all(|(item, value)| self.side(item, *value < self.level))
    }
}

impl Samples for StoreSamples {
    fn span(&self) -> Option<(SessionTime, SessionTime)> {
        let ranges = self.items(self.window);
        let last = ranges.last()?.end.checked_sub(1)?;
        Some((self.time_of(ranges.first()?.start)?, self.time_of(last)?))
    }

    fn unit(&self) -> &str {
        &self.unit
    }

    fn stats(&self, from: SessionTime, to: SessionTime) -> Option<Stats> {
        let mut sum = Sum::default();
        self.collect(from, to, &mut sum);
        let (min, max) = sum.range?;
        Some(Stats {
            min,
            max,
            mean: sum.sum / float(sum.count),
            count: Count::new(sum.count),
        })
    }

    fn edges(&self, from: SessionTime, to: SessionTime, level: f64, max: usize) -> Vec<Edge> {
        if max == 0 {
            return Vec::new();
        }
        let mut crossings = Crossings { level, max, below: None, found: Vec::new() };
        self.collect(from, to, &mut crossings);
        let edge = |(item, rising): (u64, bool)| Some(Edge { at: self.time_of(item)?, rising });
        crossings.found.into_iter().filter_map(edge).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(first: u64, items: u64, (min, max): (f64, f64)) -> Node {
        Node { first, items, min, max, sum: 0.0 }
    }

    fn crossings(max: usize) -> Crossings {
        Crossings { level: 1.0, max, below: None, found: Vec::new() }
    }

    #[test]
    fn a_node_on_both_sides_of_the_level_is_opened() {
        assert!(matches!(crossings(8).node(&node(0, 64, (0.0, 2.0))), Took::Open), "it holds a crossing");
        assert!(matches!(crossings(8).node(&node(0, 64, (0.0, 0.5))), Took::Whole), "it lies below");
        assert!(
            matches!(crossings(8).node(&node(0, 64, (1.0, 2.0))), Took::Whole),
            "a value on the level is not below it"
        );
    }

    #[test]
    fn a_crossing_between_two_nodes_is_found_at_the_second() {
        let mut found = crossings(8);
        found.node(&node(0, 64, (0.0, 0.5)));
        found.node(&node(64, 64, (2.0, 3.0)));
        assert_eq!(found.found, [(64, true)], "up at the first sample of the second node");
    }

    #[test]
    fn a_crossing_between_a_node_and_samples_is_found_once() {
        let mut found = crossings(8);
        found.node(&node(0, 64, (2.0, 3.0)));
        assert!(found.samples(64, &[2.0, 0.0, 0.5, 4.0]), "more are wanted");
        assert_eq!(found.found, [(65, false), (67, true)], "down, then up");
    }

    #[test]
    fn no_more_crossings_than_asked_are_kept() {
        let mut found = crossings(2);
        assert!(!found.samples(0, &[0.0, 2.0, 0.0, 2.0, 0.0]), "two are enough");
        assert_eq!(found.found.len(), 2, "the walk ends at the second");
    }

    #[test]
    fn nodes_and_samples_add_to_one_sum() {
        let mut sum = Sum::default();
        sum.node(&Node { sum: 6.0, ..node(0, 3, (1.0, 3.0)) });
        sum.samples(3, &[-2.0]);
        assert_eq!((sum.range, sum.count), (Some((-2.0, 3.0)), 4), "the least of all, the greatest of all");
        assert!((sum.sum - 4.0).abs() < 1e-12, "the sum of both");
    }
}
