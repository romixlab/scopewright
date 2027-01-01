//! Results of several tracks each, as a script (SCR-4) and a program (DEC-7) make them: the first track names the result, and
//! the settings of its part hold the others.

use super::{Entry, Found, Kind, lane, list};
use crate::work::{Host, Reply};
use std::sync::Arc;
use sw_analyses_api::ResultLane;
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::{Captures, TickSpan};
use sw_session_api::JobId;

/// The settings of a part whose result has several tracks.
pub(crate) trait Several {
    /// The tracks after the first.
    fn more(&self) -> &[TrackRef];

    /// Notes the tracks after the first.
    fn set_more(&mut self, more: Vec<TrackRef>);
}

/// The result a run holds: `tracks`, with how much is in them, made over what `reads` names with the settings of `part`.
/// `None` for no track, and for a span `captures` cannot place.
pub(crate) fn found<S: Several>(
    captures: &Captures,
    reads: ((RunId, TrackId), Option<TickSpan>),
    (lane, mut settings): (ResultLane, S),
    (tracks, written): (Vec<TrackRef>, u64),
) -> Option<Found<S>> {
    let (first, more) = tracks.split_first()?;
    settings.set_more(more.to_vec());
    Found::of(reads, (lane, settings), (first.track, written), captures)
}

/// The first track of the result of `kind` that made track `output`, which names it; `None` where none made that track.
fn first<H: Host, S: Several>(kind: &Kind<S>, session: &H, output: TrackId) -> Option<TrackRef> {
    let of = |entry: &Entry<S>| {
        let ours = entry.output.track == output || entry.settings.more().iter().any(|track| track.track == output);
        ours.then_some(entry.output)
    };
    list(kind, session, of).into_iter().flatten().next()
}

/// The track that names the result `output` is of: its first where `kind` made it, else `output`.
pub(crate) fn first_of<H: Host, S: Several>(kind: &Kind<S>, session: &H, output: TrackRef) -> TrackRef {
    first(kind, session, output.track).unwrap_or(output)
}

/// Lets the lane of `kind` one of whose tracks is `output` cover `span` from now on, its parts begun by `part`; `None` where
/// `kind` did not make that track.
pub(crate) fn respan<H: Host, S: Several + Clone + PartialEq>(
    kind: &Kind<S>,
    session: (&Arc<H>, ActorId),
    (output, span): (TrackId, Option<TimeRange>),
    part: lane::Part<H, S>,
) -> Option<Reply<JobId>> {
    let first = first(kind, &**session.0, output)?;
    lane::respan(kind, session, (first.track, span), part)
}
