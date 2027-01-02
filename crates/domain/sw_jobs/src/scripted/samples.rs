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
use sw_capture::{Captures, ClockPlace, Tick, TickSpan};
use sw_script::analysis::Spend;
use sw_script::{Edge, Samples, Stats, Steps};
use sw_session_clock::OtherSteps;
use ww_si::units::Sample;
use ww_si::{Count, Nanos};
use ww_tape::{ElementDesc, ItemNum, ItemsOwned, SeriesTimeline, TrackKindOwned};

use super::moments::Moments;
use crate::work::locked;

/// Most samples read one by one without a look at their summary: reading them costs no more than finding their nodes.
const SCAN_MAX: u64 = 1 << 14;
/// Steps of a script that one read of the store counts as, beside what it reads.
const READ_STEPS: u64 = 64;
/// Samples, or stretches of them, that count as one step.
const PER_STEP: u64 = 8;

/// Why a series is not one a script reads.
#[derive(Debug)]
pub(super) enum Unread {
    /// The store does not read it.
    Store(StoreError),
    /// Its run has no place on the session's clock, or its track holds no numbers.
    NoSeries,
    /// Its clock counts in other steps than nanoseconds.
    Steps(OtherSteps),
}

impl core::fmt::Display for Unread {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Store(error) => write!(f, "the input does not read: {error}"),
            Self::NoSeries => f.write_str("the input is no series of numbers on the session's clock"),
            Self::Steps(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for Unread {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::NoSeries | Self::Steps(_) => None,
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
    /// Where the run's clock sits on the session's.
    place: ClockPlace,
    /// The ticks read alone, of a result over a span.
    window: Option<TickSpan>,
    timeline: SeriesTimeline,
    /// How many stretches the timeline has.
    stretches: u64,
    /// From the first sample read to the last.
    whole: Option<(SessionTime, SessionTime)>,
    /// The levels of its summaries, ascending, each with the samples of a node.
    levels: Vec<(u8, u64)>,
    /// Whether its summaries keep the sums of squares.
    has_squares: bool,
    /// The first read that failed: a script's call has no way to say so.
    failed: Mutex<Option<StoreError>>,
}

/// The numbers of a summary node, in the series' unit.
#[derive(Clone, Copy)]
struct Node {
    first: u64,
    items: Count<Sample, u64>,
    min: f64,
    max: f64,
    sum: f64,
    /// The sum of the squares; `None` where the summaries keep none.
    squares: Option<f64>,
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

/// A walk under way.
struct Walk<'w> {
    bufs: NumberBufs,
    take: &'w mut dyn Collect,
    spend: Spend<'w>,
}

impl Walk<'_> {
    /// Counts a read that costs `steps`, before it is done: whether the script goes on.
    fn pays(&self, steps: u64) -> bool {
        (self.spend)(Steps::new(steps.saturating_add(READ_STEPS)))
    }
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
        // TODO(FILE-38): S7 computes over other steps
        let place = place.at.of_nanoseconds("a script").map_err(Unread::Steps)?;
        let reader = held.chain_of(input.track);
        let (element, unit, has_squares) = {
            let described = reader.described();
            let def = described.track_by_id(input.track).ok_or(Unread::NoSeries)?;
            let ItemsOwned::Numbers { element, unit } = &def.items else {
                return Err(Unread::NoSeries);
            };
            let symbol = unit.as_ref().map(eventfull_view::inspect::words::unit_symbol);
            let has_squares = match &def.kind {
                TrackKindOwned::Series(grid) => grid.summaries.as_ref().is_some_and(|kept| kept.stats.sum_sq),
                _ => false,
            };
            (*element, symbol.unwrap_or_default(), has_squares)
        };
        let (timeline, _damaged) = reader.series_timeline(input.track)?;
        let levels = reader.series_levels(input.track)?;
        let mut samples = Self {
            track: input.track,
            element,
            unit,
            place,
            window,
            stretches: timeline.stretches().len() as u64,
            whole: None,
            timeline,
            levels,
            has_squares,
            failed: Mutex::default(),
            held,
        };
        samples.whole = samples.read_span();
        Ok(samples)
    }

    /// The first read that failed since the last call.
    pub(super) fn failure(&self) -> Option<StoreError> {
        locked(&self.failed).take()
    }

    /// From the first sample read to the last; `None` where there is none.
    fn read_span(&self) -> Option<(SessionTime, SessionTime)> {
        let ranges = self.items(self.window);
        let last = ranges.last()?.end.checked_sub(1)?;
        Some((self.time_of(ranges.first()?.start)?, self.time_of(last)?))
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
        let asked = self.place.search_ticks(TickSpan::new(Tick(from.raw()), Tick(to.raw()))?);
        let span = self.window.map_or(Some(asked), |window| window.intersect(asked))?;
        (span.start() < span.end()).then_some(span)
    }

    /// When sample `item` is, in session time.
    fn time_of(&self, item: u64) -> Option<SessionTime> {
        let tick = self.timeline.tick(ItemNum::new(item))?;
        Some(SessionTime::new(Nanos::new(self.place.checked_to_session(Tick(tick))?.0)))
    }

    /// Hands the samples from `from` up to `to` to `take`, nodes of summaries first. A read that fails ends it and is
    /// kept for [Self::failure]. One that `spend` does not allow ends it too.
    fn collect(&self, (from, to): (SessionTime, SessionTime), take: &mut dyn Collect, spend: Spend<'_>) {
        let Some(span) = self.ticks(from, to) else { return };
        let mut on = Walk { bufs: NumberBufs::default(), take, spend };
        if !on.pays(self.stretches / PER_STEP) {
            return;
        }
        for range in self.items(Some(span)) {
            match self.walk(range, &self.levels, &mut on) {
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
    fn walk(&self, range: Range<u64>, levels: &[(u8, u64)], on: &mut Walk<'_>) -> Result<bool, StoreError> {
        let size = range.end.saturating_sub(range.start);
        if size == 0 {
            return Ok(true);
        }
        let Some(((level, samples), lower)) = level_for(levels, size) else {
            return self.scan(range, on);
        };
        if !on.pays(size / samples.max(1)) {
            return Ok(false);
        }
        let mut next = range.start;
        for node in apart(self.nodes(level, &range)?, &range) {
            if !(self.walk(next..node.first, lower, on)? && self.give(&node, lower, on)?) {
                return Ok(false);
            }
            next = node.first.saturating_add(node.items.get());
        }
        self.walk(next..range.end, lower, on)
    }

    /// Hands `node` to `take`, or what lies in it from the levels `lower` where that asks for it. Whether the walk goes on.
    fn give(&self, node: &Node, lower: &[(u8, u64)], on: &mut Walk<'_>) -> Result<bool, StoreError> {
        match on.take.node(node) {
            Took::Whole => Ok(true),
            Took::Open => self.walk(node.first..node.first.saturating_add(node.items.get()), lower, on),
            Took::Enough => Ok(false),
        }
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
                    items: Count::new(node.items),
                    min: one.min(other),
                    max: one.max(other),
                    sum: channel.sum.first()? * gain,
                    squares: channel.sum_sq.first().filter(|_| self.has_squares).map(|squares| squares * gain * gain),
                })
            })
            .collect();
        nodes.sort_by_key(|node| node.first);
        Ok(nodes)
    }

    /// Hands every sample of `range` to `take`, in the series' unit. Whether the walk goes on.
    fn scan(&self, range: Range<u64>, walk: &mut Walk<'_>) -> Result<bool, StoreError> {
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
            if !walk.pays(end.saturating_sub(next) / PER_STEP) {
                return Ok(false);
            }
            let Walk { bufs, take, .. } = &mut *walk;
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

/// Those of `nodes`, which are in order, that lie in `range` whole and behind the one before.
fn apart(nodes: Vec<Node>, range: &Range<u64>) -> impl Iterator<Item = Node> {
    let (mut next, last) = (range.start, range.end);
    nodes.into_iter().filter(move |node| {
        let end = node.first.saturating_add(node.items.get());
        let is_apart = node.first >= next && end <= last;
        if is_apart {
            next = end;
        }
        is_apart
    })
}

/// The highest of `levels` whose nodes fit into `size` samples, and those below it; `None` where the samples are read.
fn level_for(levels: &[(u8, u64)], size: u64) -> Option<((u8, u64), &[(u8, u64)])> {
    if size <= SCAN_MAX {
        return None;
    }
    let fits = levels.partition_point(|(_, samples)| *samples <= size);
    let (highest, lower) = levels.get(..fits)?.split_last()?;
    Some((*highest, lower))
}

/// `whole` as a float: rounded past 2^53, which no number of samples reaches.
#[expect(clippy::cast_precision_loss, reason = "rounded past 2^53, as the doc says")]
pub(super) fn float(whole: u64) -> f64 {
    whole as f64
}

/// The least, the greatest, the sum and the spread of what a walk hands on.
#[derive(Default)]
struct Sum {
    spread: Moments,
    count: Count<Sample, u64>,
    range: Option<(f64, f64)>,
    sum: f64,
}

impl Sum {
    fn add(&mut self, (min, max): (f64, f64), (sum, count): (f64, Count<Sample, u64>)) {
        let (low, high) = self.range.unwrap_or((min, max));
        self.range = Some((low.min(min), high.max(max)));
        self.sum += sum;
        self.count = Count::new(self.count.get().saturating_add(count.get()));
    }
}

impl Collect for Sum {
    fn node(&mut self, node: &Node) -> Took {
        self.add((node.min, node.max), (node.sum, node.items));
        self.spread.node(node.items, node.sum, node.squares);
        Took::Whole
    }

    fn samples(&mut self, _first: u64, values: &[f64]) -> bool {
        for value in values {
            self.add((*value, *value), (*value, Count::new(1)));
            self.spread.sample(*value);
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
        self.whole
    }

    fn unit(&self) -> &str {
        &self.unit
    }

    fn stats(&self, from: SessionTime, to: SessionTime, spend: Spend<'_>) -> Option<Stats> {
        let mut sum = Sum::default();
        self.collect((from, to), &mut sum, spend);
        let (min, max) = sum.range?;
        Some(Stats {
            min,
            max,
            mean: sum.sum / float(sum.count.get()),
            count: sum.count,
            deviation: sum.spread.deviation(),
        })
    }

    fn edges(&self, span: (SessionTime, SessionTime), level: f64, max: usize, spend: Spend<'_>) -> Vec<Edge> {
        if max == 0 {
            return Vec::new();
        }
        let mut crossings = Crossings { level, max, below: None, found: Vec::new() };
        self.collect(span, &mut crossings, spend);
        let edge = |(item, rising): (u64, bool)| Some(Edge { at: self.time_of(item)?, rising });
        crossings.found.into_iter().filter_map(edge).collect()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use core::cell::Cell;
    use core::num::{NonZeroU16, NonZeroU32};
    use sw_capture::{SeriesTrack, TrackHints};
    use sw_session_clock::SessionClock;
    use ww_tape::{Element, Magnitude};

    /// A store with one series of `values` at 1 kHz from the start of the session, and its track.
    pub(in crate::scripted) fn recorded(values: &[i16]) -> (Captures, TrackRef) {
        let captures = Captures::in_memory(SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
        let clock = captures.file_clock(1);
        let mut capture = captures.begin_file(1, clock, None).expect("a run");
        captures.place_file(clock, Tick(0)).expect("placed");
        let shape = SeriesTrack {
            label: "adc",
            dimensions: &[],
            channels: NonZeroU16::MIN,
            element: Element::I16,
            rate: NonZeroU32::new(1_000).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
        let run = capture.id();
        writer.push_samples(values).expect("written");
        drop(writer);
        capture.close().expect("closed");
        (captures, TrackRef { run, track })
    }

    #[test]
    fn a_walk_counts_what_it_reads_and_ends_when_it_may_not_go_on() {
        // each sample crosses the level, so every node is opened
        let values: Vec<i16> = [0, 1].repeat(100_000);
        let (captures, input) = recorded(&values);
        let samples = StoreSamples::open(&captures, input, None).expect("it reads");
        let span = samples.span().expect("it has samples");
        let (spent, asked) = (Cell::new(0), Cell::new(0));
        let within = |max: u64| {
            spent.set(0);
            asked.set(0);
            let spend = |steps: Steps| {
                asked.set(asked.get() + 1);
                spent.set(spent.get() + steps.get());
                spent.get() <= max
            };
            samples.edges(span, 0.5, usize::MAX, &spend).len()
        };
        assert_eq!(within(u64::MAX), 199_998, "all but the one at the end, which the span leaves out");
        assert!(spent.get() >= 200_000 / PER_STEP, "each sample is counted: {}", spent.get());
        let whole = asked.get();
        assert!(within(5_000) < 199_998, "it ends within the series");
        assert!(asked.get() < whole, "nothing is read once it may not go on");
    }

    #[test]
    fn a_long_span_has_the_deviation_of_its_samples() {
        let values: Vec<i16> = (0..200_000_u32).map(|n| 1_000 + i16::try_from(n * 7 % 13).expect("small")).collect();
        let (captures, input) = recorded(&values);
        let samples = StoreSamples::open(&captures, input, None).expect("it reads");
        let (from, to) = samples.span().expect("it has samples");
        let deviation = samples
            .stats(from, to, &|_| true)
            .expect("samples")
            .deviation
            .expect("its summaries keep the squares");
        // the span leaves out the last sample
        let read = &values[..values.len() - 1];
        let count = f64::from(u32::try_from(read.len()).expect("few"));
        let mean = read.iter().copied().map(f64::from).sum::<f64>() / count;
        let apart: f64 = read.iter().map(|value| (f64::from(*value) - mean).powi(2)).sum();
        let expected = (apart / (count - 1.0)).sqrt();
        assert!((deviation - expected).abs() < 1e-6, "{deviation}, not {expected}");
    }

    fn node(first: u64, items: u64, (min, max): (f64, f64)) -> Node {
        Node {
            first,
            items: Count::new(items),
            min,
            max,
            sum: 0.0,
            squares: Some(0.0),
        }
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
        assert_eq!((sum.range, sum.count.get()), (Some((-2.0, 3.0)), 4), "the least of all, the greatest of all");
        assert!((sum.sum - 4.0).abs() < 1e-12, "the sum of both");
    }
}
