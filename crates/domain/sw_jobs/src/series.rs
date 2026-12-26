//! The series an analysis or a view may read (TL-307): the runs that draw a lane, which of them hold it as numbers, and
//! what each shows of a span. The menus, the Spectrum view and the XY view all ask here, so a lane is taken by what it
//! holds, never by what wrote it.

use crate::analysis::{runs_over, writes};
use eventfull_core::{RunId, TrackId};
use eventfull_store::{Store, StoreError};
use eventfull_time::{ClockKey, Tick, TickSpan, Ticks};
use std::collections::BTreeSet;
use sw_api_types::TrackRef;
use sw_capture::Captures;
use sw_producers::series::Series;

/// The first run that draws the lane of `track` and holds it as a series of numbers, with the track; `None` for a lane
/// of anything else.
pub fn series_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let mut runs = runs_over(store, track).into_iter();
    let run = runs.find(|run| Series::of_numbers(store, (*run, track)).is_some())?;
    Some(TrackRef { run, track })
}

/// The runs that draw the lane of `track`, the oldest first, those being written last.
pub fn runs_of(store: &Store, track: TrackId) -> Vec<RunId> {
    runs_over(store, track)
}

/// The first series of numbers of `store` among `tracks`, or among every track it shows when `None`.
pub fn series_in(store: &Store, tracks: Option<&[TrackId]>) -> Option<TrackRef> {
    match tracks {
        Some(tracks) => tracks.iter().find_map(|track| series_of(store, *track)),
        None => tracks_of(store).into_iter().find_map(|track| series_of(store, track)),
    }
}

/// Every track of `store` a lane draws: those put on the timeline and those being written.
pub(crate) fn tracks_of(store: &Store) -> BTreeSet<TrackId> {
    let Ok(shown) = store.snapshot() else { return BTreeSet::new() };
    let written = shown.runs.values().flat_map(|run| writes(store, (&shown, run)));
    shown.layers.keys().copied().chain(written).collect()
}

/// The runs that draw the lane of `track` over `span` of the session's clock, each with the parts of it that the run
/// draws, in session time: where a run shows over another, the span is its own. A run that is still written to no
/// layer yet gives the whole of `span`.
///
/// # Errors
///
/// [StoreError] when the timeline or a run on it does not read.
pub fn shown_over(captures: &Captures, track: TrackId, span: TickSpan) -> Result<Vec<(RunId, TickSpan)>, StoreError> {
    let store = captures.store();
    let timeline = store.timeline()?.track(track)?;
    let shift = timeline.clock.and_then(|clock| captures.placement().shift(clock)).unwrap_or(Ticks(0));
    let own = moved(span, Ticks(shift.0.saturating_neg()));
    let covered = timeline.coverage(own).into_iter();
    let mut shown: Vec<_> = covered.filter_map(|part| Some((part.owner?.run, moved(part.span, shift)))).collect();
    let layers: BTreeSet<_> = timeline.layers.iter().map(|layer| layer.run).collect();
    shown.extend(runs_over(store, track).into_iter().filter(|run| !layers.contains(run)).map(|run| (run, span)));
    Ok(shown)
}

/// The run that draws the most of the lane of `track` over `span` among those that `fits` takes; the first of two that
/// draw as much, `None` where none draws there.
///
/// # Errors
///
/// As [shown_over].
pub(crate) fn most_shown(
    captures: &Captures,
    (track, span): (TrackId, TickSpan),
    fits: impl Fn(RunId) -> bool,
) -> Result<Option<RunId>, StoreError> {
    let mut drawn: Vec<(RunId, i64)> = Vec::new();
    for (run, part) in shown_over(captures, track, span)?.into_iter().filter(|(run, _)| fits(*run)) {
        let ticks = part.end().0.saturating_sub(part.start().0);
        match drawn.iter_mut().find(|(known, _)| *known == run) {
            Some((_, sum)) => *sum = sum.saturating_add(ticks),
            None => drawn.push((run, ticks)),
        }
    }
    // max_by_key takes the last of equals
    Ok(drawn.into_iter().rev().max_by_key(|(_, ticks)| *ticks).map(|(run, _)| run))
}

/// `span` with `by` added to its ends, cut at the clock's ends.
fn moved(span: TickSpan, by: Ticks) -> TickSpan {
    let at = |tick: Tick| Tick(tick.0.saturating_add(by.0));
    TickSpan::new(at(span.start()), at(span.end())).unwrap_or(span)
}

/// The run that draws the lane of `track` at the time `input` does, on the clock `input` counts: `input`'s own when it
/// holds `track` too, else the first whose part of the lane shares a time with `input`'s.
pub(crate) fn beside(store: &Store, input: TrackRef, track: TrackId) -> Option<RunId> {
    let runs = runs_over(store, track);
    if runs.contains(&input.run) {
        return Some(input.run);
    }
    let clock = clock_of(store, input)?;
    let same = |run: &RunId| clock_of(store, TrackRef { run: *run, track }) == Some(clock);
    let mut runs = runs.into_iter().filter(same).peekable();
    runs.peek()?;
    let of_input: Vec<_> = drawn(store, input.track, clock)?.into_iter().filter(|(run, _)| *run == input.run).collect();
    let others = drawn(store, track, clock)?;
    let meet = |a: &TickSpan, b: &TickSpan| a.start() < b.end() && b.start() < a.end();
    runs.find(|run| {
        let mut parts = others.iter().filter(|(of, _)| of == run).map(|(_, part)| part).peekable();
        // a run with no layer yet is being written: it may draw anywhere
        of_input.is_empty() || parts.peek().is_none() || parts.any(|part| of_input.iter().any(|(_, own)| meet(own, part)))
    })
}

/// The parts of the lane of `track` its layers draw, on `clock`; `None` where the lane counts another.
fn drawn(store: &Store, track: TrackId, clock: ClockKey) -> Option<Vec<(RunId, TickSpan)>> {
    let timeline = store.timeline().ok()?.track(track).ok()?;
    if timeline.clock.is_some_and(|counts| counts != clock) {
        return None;
    }
    let always = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX))?;
    let covered = timeline.coverage(always).into_iter();
    Some(covered.filter_map(|part| Some((part.owner?.run, part.span))).collect())
}

/// The clock `input` counts.
pub(crate) fn clock_of(store: &Store, input: TrackRef) -> Option<ClockKey> {
    let described = store.described(input.run).ok()?;
    let def = described.track_by_id(input.track)?;
    let clock = described.clocks.get(&def.clock.get())?;
    Some(store.clock_names().name(input.run, clock.key()))
}
