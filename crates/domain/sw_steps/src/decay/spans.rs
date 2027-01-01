//! Where the bursts of a curve lie among its rows.

use core::ops::Range;

/// The most quiet rows before a burst that its level is read from.
const QUIET_MAX: usize = 4096;
/// A short burst takes this many.
const QUIET_MIN: usize = 64;
/// How far a place may lie from the even one, in steps.
const UNEVEN_MAX: f64 = 0.25;

/// A burst on the axis and among the rows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Span {
    pub(super) start: f64,
    pub(super) end: f64,
    /// From the start of the burst before it, or to the next one for the first; None for a single one.
    pub(super) spacing: Option<f64>,
    /// Its rows.
    pub(super) samples: Range<usize>,
    /// The quiet rows before it.
    pub(super) quiet: Range<usize>,
}

impl Span {
    /// All of a curve as one burst: nothing is known of what was before it.
    pub(super) fn whole(x: &[f64]) -> Self {
        Self {
            start: x.first().copied().unwrap_or(f64::NAN),
            end: x.last().copied().unwrap_or(f64::NAN),
            spacing: None,
            samples: 0..x.len(),
            quiet: 0..0,
        }
    }
}

/// The distance from a place to the next where all are at even ones; None where they are not.
pub(super) fn step_of(x: &[f64]) -> Option<f64> {
    let (first, last) = (x.first()?, x.last()?);
    let step = (last - first) / x.len().checked_sub(1).filter(|steps| *steps > 0)? as f64;
    let is_even = |(at, x): (usize, &f64)| (x - first - at as f64 * step).abs() <= UNEVEN_MAX * step;
    (step.is_finite() && step > 0.0 && x.iter().enumerate().all(is_even)).then_some(step)
}

/// The bursts of a table, its starts and its ends, on the curve with the places `x`. Each row gives one.
pub(super) fn spans(x: &[f64], bursts: &[Vec<f64>]) -> Vec<Span> {
    let [starts, ends] = bursts else { return Vec::new() };
    let row_at = |place: f64| x.partition_point(|x| *x < place);
    let mut spans: Vec<Span> = starts
        .iter()
        .zip(ends)
        .map(|(start, end)| {
            // a row without a place is a burst without samples
            let is_right = start.is_finite() && end.is_finite() && start < end;
            let samples = if is_right { row_at(*start)..row_at(*end) } else { 0..0 };
            Span { start: *start, end: *end, spacing: None, samples, quiet: 0..0 }
        })
        .collect();
    let mut order: Vec<(f64, usize)> = starts.iter().copied().zip(0..spans.len()).filter(|(start, _)| start.is_finite()).collect();
    order.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    let mut before: Option<(f64, usize)> = None;
    let following = order.iter().skip(1).map(|(start, _)| Some(*start)).chain([None]);
    for ((_, at), next) in order.iter().zip(following) {
        let Some(span) = spans.get_mut(*at) else { continue };
        let free = before.map_or(0, |(_, end)| end).min(span.samples.start);
        let quiet = span.samples.len().clamp(QUIET_MIN, QUIET_MAX);
        span.quiet = span.samples.start.saturating_sub(quiet).max(free)..span.samples.start;
        span.spacing = before.map(|(start, _)| span.start - start).or_else(|| next.map(|next| next - span.start));
        before = Some((span.start, span.samples.end.max(free)));
    }
    spans
}
