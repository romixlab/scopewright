//! A span analysis (TL-255): a result lane over a span of session time alone.
//!
//! The lane's span is in session time; each part reads its run over that span on the run's own clock, cut to where the
//! run shows, and shows over the same. The producer's settings hold what it read, so its run's record and the
//! project's recipe keep the span, and an opened project places it on the session's clock again.

use super::range_of;
use crate::work::{Host, Reply, UNREAD, settings_refused};
use eventfull_core::ClockSpan;
use sw_analyses_api::ResultLane;
use sw_api_types::{RunId, SessionTime, TimeRange, TrackRef};
use sw_capture::{Captures, Tick, TickSpan};
use sw_session_api::SessionError;
use wire_weaver::call::CallError;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_si::Nanos;

/// Where a part shows and what of its input its producer reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    /// The span of the timeline its run shows over; `None`, all of it.
    pub(crate) range: Option<ClockSpan>,
    /// The ticks of the input's clock its producer reads; `None`, all of them.
    pub(crate) read: Option<TickSpan>,
}

/// The window of a part over `input` on a lane over `span`: with no span, where the run shows ([range_of]) and all of
/// it; with one, that span on the run's clock cut to where the run shows, both shown and read. `None` for a span that
/// covers none of the run, or a run with no place on the session's clock.
pub(crate) fn window<H: Host>(session: &H, captures: &Captures, input: TrackRef, span: Option<TimeRange>) -> Option<Window> {
    let range = range_of(session, captures, input);
    match span {
        None => Some(Window { range, read: None }),
        Some(span) => cut(captures, input, (range, span)),
    }
}

/// Whether a lane over `span` would have a part over `input`, from where the store's puts show its run: what a menu
/// offers before the session decides. A run no put shows over a range counts as covered.
pub(crate) fn shown_covers(captures: &Captures, input: TrackRef, span: TimeRange) -> bool {
    cut(captures, input, (super::put_range(captures, input), span)).is_some()
}

/// The window of a part over `input`, its run shown over `range`, on a lane over `span`; `None` as [window] says.
fn cut(captures: &Captures, input: TrackRef, (range, span): (Option<ClockSpan>, TimeRange)) -> Option<Window> {
    let place = captures.place_of(input.run).ok()??;
    let own = |at: SessionTime| Some(Tick(at.raw().checked_sub(place.shift.0)?));
    let mut read = TickSpan::new(own(span.start)?, own(span.end)?)?;
    if let Some(shown) = range.filter(|shown| shown.clock == place.clock) {
        read = read.intersect(shown.span)?;
    }
    (read.start() < read.end()).then_some(Window {
        range: Some(ClockSpan { clock: place.clock, span: read }),
        read: Some(read),
    })
}

/// Where the puts of `input`'s run show it on its track, once the run ended; none where one shows it over all of the
/// timeline. A put with no end, of a recording whose end is not set yet, ends with the last sample the run holds.
pub(super) fn covered(captures: &Captures, input: TrackRef) -> Vec<ClockSpan> {
    let store = captures.store();
    let Ok(snapshot) = store.snapshot() else { return Vec::new() };
    let layers = snapshot.layers(input.track).iter().filter(|layer| layer.run == input.run);
    let Some(mut ranges) = layers.map(|layer| layer.range).collect::<Option<Vec<ClockSpan>>>() else {
        return Vec::new();
    };
    if ranges.iter().any(open_ended) {
        let ends = store.read_run(input.run).ok().and_then(|run| run.ends().ok()).unwrap_or_default();
        for range in ranges.iter_mut().filter(|range| open_ended(range)) {
            let end = ends.get(&range.clock).map(|last| Tick(last.0.saturating_add(1)));
            range.span = end.and_then(|end| TickSpan::new(range.span.start(), end)).unwrap_or(range.span);
        }
    }
    ranges
}

/// Whether `range` has no end: a recording's, while it runs.
fn open_ended(range: &ClockSpan) -> bool {
    range.span.end() == Tick(i64::MAX)
}

/// Whether a lane over `span` has a part over `input`: every run without a span, else the runs it covers.
pub(crate) fn covers<H: Host>(session: &H, captures: &Captures, input: TrackRef, span: Option<TimeRange>) -> bool {
    window(session, captures, input, span).is_some()
}

/// The span of session time a part of run `run` stands for that read `read` of its input's clock: `None` for a part
/// that read all of it. The outer `None` for a span on a run with no place on the session's clock.
pub(crate) fn of_read(captures: &Captures, run: RunId, read: Option<TickSpan>) -> Option<Option<TimeRange>> {
    let Some(read) = read else { return Some(None) };
    let place = captures.place_of(run).ok()??;
    let at = |tick: Tick| Some(SessionTime::new(Nanos::new(tick.0.checked_add(place.shift.0)?)));
    Some(TimeRange::new(at(read.start())?, at(read.end())?).ok())
}

/// [of_read] for a part a project's recipe names, of the session's captures now.
///
/// # Errors
///
/// [settings_refused] for a span the session cannot place.
pub(crate) fn of_recipe<H: Host>(session: &H, run: RunId, read: Option<TickSpan>) -> Reply<Option<TimeRange>> {
    of_read(&super::store_now(session).1, run, read).ok_or_else(|| settings_refused(UNREAD))
}

/// The lane, span and command settings of a part a project's recipe names over a track of run `run`: its producer's
/// `settings` in shrink_wrap bytes, the span its producer read found with `read`, the command's settings made with
/// `wire`.
///
/// # Errors
///
/// [settings_refused] for settings this version cannot read or say, or a span the session cannot place.
pub(crate) fn of_recipe_settings<H: Host, P: DeserializeShrinkWrapOwned, W>(
    session: &H,
    (run, settings): (RunId, &[u8]),
    (read, wire): (fn(&P) -> Option<TickSpan>, fn(P) -> Option<(ResultLane, W)>),
) -> Reply<(ResultLane, Option<TimeRange>, W)> {
    let settings = P::from_ww_bytes_owned(settings).ok().ok_or_else(|| settings_refused(UNREAD))?;
    let span = of_recipe(session, run, read(&settings))?;
    let (lane, settings) = wire(settings).ok_or_else(|| settings_refused(UNREAD))?;
    Ok((lane, span, settings))
}

/// The answer to a span analysis whose span covers no run of its track.
pub(crate) fn uncovered() -> CallError<SessionError> {
    CallError::Api(SessionError::WrongParams)
}
