//! Where the runs of a binary file stand on the timeline.

use super::binary::{Kind, Run};
use super::times::{Grid, nanos, start};
use crate::recording::tick;
use crate::told::Told;
use sw_capture::Tick;
use ww_si::units::Sample;
use ww_si::{Count, Index, Nanos};

/// A run on the timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The run.
    pub run: Run,
    /// When it begins, in the time of the file.
    pub begin: Nanos<i64>,
    /// Its samples.
    pub samples: Count<Sample, u64>,
    /// Where it begins on the timeline.
    pub at: Tick,
    /// Where it ends.
    pub end: Tick,
    /// Where it begins, when that is not where the samples before it end.
    pub starts: Option<Tick>,
}

/// The runs of a file that are read, and the time they cover.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placement {
    /// In the order of their time.
    pub runs: Vec<Placed>,
    /// Where the first one begins.
    pub start: Tick,
    /// Where the last one ends.
    pub end: Tick,
}

impl Placement {
    /// The samples of all runs.
    pub fn samples(&self) -> Count<Sample, u64> {
        Count::new(self.runs.iter().fold(0, |sum, run| sum.saturating_add(run.samples.get())))
    }
}

/// Places the `runs` of a file of this `kind` on `grid`. One that begins before the last one ended is left out, and told.
pub(crate) fn place(kind: Kind, runs: &[Run], grid: &Grid, told: &mut Told) -> Placement {
    let Some(first) = runs.iter().find_map(|run| nanos(run.begin)) else {
        told.left_out("The file says no time at which its samples begin.");
        return Placement::default();
    };
    let zero = start(first, told);
    let step = tick(Tick(0), grid.period, Index::new(1)).0;
    let mut placement = Placement { runs: vec![], start: zero, end: zero };
    let mut unplaced = 0_u32;
    for run in runs {
        let Some(placed) = placed(kind, run, grid, (first, zero, placement.end, step)) else {
            unplaced += 1;
            continue;
        };
        placement.end = placed.end;
        placement.runs.push(placed);
    }
    if unplaced > 0 {
        told.left_out(format!(
            "Parts of the capture that have no time, or one before the end of the part before them: {unplaced}."
        ));
    }
    placement
}

/// `run` on the timeline, where the file begins at `first` and at `zero`, and the samples before it end at `end`.
///
/// The samples of an analog channel lie on the grid. The changes of a digital one have times of their own, and so has its end.
fn placed(kind: Kind, run: &Run, grid: &Grid, (first, zero, end, step): (Nanos<i64>, Tick, Tick, i64)) -> Option<Placed> {
    let begin = nanos(run.begin)?;
    let at = begin.get().checked_sub(first.get())?.checked_add(zero.0)?;
    if at < zero.0 || at.saturating_add(step) < end.0 {
        return None;
    }
    let is_apart = at > end.0.saturating_add(step) || (at > 0 && end == zero);
    let starts = is_apart.then_some(Tick(at));
    let (at, samples, end) = match kind {
        Kind::Analog => {
            let at = starts.unwrap_or(end);
            (at, run.items, tick(at, grid.period, Index::new(run.items.get())))
        }
        Kind::Digital => {
            let at = Tick(at.max(end.0));
            let until = run.end.and_then(nanos).unwrap_or(begin);
            let length = until.get().checked_sub(begin.get()).filter(|length| *length > 0);
            let samples = length.map_or(1, |length| grid.at(Nanos::new(length.unsigned_abs())).get().max(1));
            (at, Count::new(samples), Tick(at.0.checked_add(length.unwrap_or(step.max(1)))?))
        }
    };
    (end.0 < i64::MAX).then_some(Placed { run: *run, begin, samples, at, end, starts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Bytes;
    use ww_si::exact_units::Ratio64;

    fn run(begin: f64, items: u64) -> Run {
        Run {
            is_high: false,
            rate: Some(1e6),
            begin,
            end: None,
            items: Count::new(items),
            at: Bytes::new(0),
        }
    }

    /// Where each run of a file with a microsecond from sample to sample begins, and where the file ends.
    fn places(runs: &[Run]) -> (Vec<Option<i64>>, i64) {
        let grid = Grid { period: Ratio64::int(1_000).expect("above zero") };
        let placement = place(Kind::Analog, runs, &grid, &mut Told::default());
        (placement.runs.iter().map(|run| run.starts.map(|at| at.0)).collect(), placement.end.0)
    }

    #[test]
    fn a_pause_is_kept_and_runs_that_touch_go_on() {
        assert_eq!(places(&[run(0.0, 10), run(1e-5, 5), run(1e-3, 1)]), (vec![None, None, Some(1_000_000)], 1_001_000));
    }

    #[test]
    fn a_file_that_begins_before_its_trigger_begins_at_zero() {
        assert_eq!(places(&[run(-1e-3, 10), run(1e-3, 1)]), (vec![None, Some(2_000_000)], 2_001_000));
        assert_eq!(places(&[run(2e-3, 10)]), (vec![Some(2_000_000)], 2_010_000), "one behind it keeps its time");
    }

    #[test]
    fn a_digital_run_ends_where_the_file_says() {
        let grid = Grid { period: Ratio64::int(1_000).expect("above zero") };
        let until = |begin, end| Run { end: Some(end), ..run(begin, 0) };
        let runs = [until(0.0, 2.3e-6), until(2e-6, 4e-6), until(1e-3, 1e-3)];
        let placement = place(Kind::Digital, &runs, &grid, &mut Told::default());
        let spans: Vec<(i64, i64)> = placement.runs.iter().map(|run| (run.at.0, run.end.0)).collect();
        assert_eq!(spans, [(0, 2_300), (2_300, 4_300), (1_000_000, 1_001_000)], "one without a length lasts a sample");
    }

    #[test]
    fn a_run_that_goes_back_is_left_out() {
        assert_eq!(places(&[run(0.0, 10), run(3e-6, 5), run(f64::NAN, 5)]), (vec![None], 10_000));
    }
}
