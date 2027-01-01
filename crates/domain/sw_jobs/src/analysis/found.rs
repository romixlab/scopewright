//! A result of an analysis read back from a store: what a run of its producer says of its input and settings.

use super::span;
use sw_analyses_api::ResultLane;
use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TickSpan};
use sw_producers::Recorded;

/// A result of an analysis found in a store: its input, its settings and its track.
pub(crate) struct Found<S> {
    /// The track it is of.
    pub(crate) input: TrackRef,
    /// Which of the kind's result lanes over the track it is a part of.
    pub(crate) lane: ResultLane,
    pub(crate) settings: S,
    /// The result's track in its run.
    pub(crate) output: TrackId,
    /// What it holds: bursts, windows.
    pub(crate) written: u64,
    /// The span of session time its lane covers alone (TL-255); `None`, every run whole.
    pub(crate) span: Option<TimeRange>,
}

impl<S> Found<S> {
    /// The result of `settings` on lane `lane` that reads the track `input` of a run, written to `output` of its own
    /// run, holding `written`; with `read`, the ticks of its input it read, a part of a span analysis, placed by
    /// `captures`. `None` for a span `captures` cannot place.
    pub(crate) fn of(
        ((run, track), read): ((RunId, TrackId), Option<TickSpan>),
        (lane, settings): (ResultLane, S),
        (output, written): (TrackId, u64),
        captures: &Captures,
    ) -> Option<Self> {
        let span = span::of_read(captures, run, read)?;
        Some(Self {
            input: TrackRef { run, track },
            lane,
            settings,
            output,
            written,
            span,
        })
    }
}

/// A producer whose results a store holds as [Recorded]: how a run is read back, and its settings on the wire.
pub(crate) trait Recording {
    /// The settings its runs record.
    type Settings;
    /// Its settings on the wire.
    type Wire;

    /// The result run `run` of `store` holds; `None` for a run of another producer.
    fn recorded(store: &Store, run: RunId) -> Option<Recorded<Self::Settings>>;

    /// The ticks of its input `settings` read; `None`, all of them.
    fn read(settings: &Self::Settings) -> Option<TickSpan>;

    /// The lane and settings `settings` say on the wire; `None` for settings the wire cannot say.
    fn wire(settings: Self::Settings) -> Option<(ResultLane, Self::Wire)>;
}

/// The result of `R` run `run` of `captures`' store holds: a [Kind]'s `found`. `None` for another run, settings the
/// wire cannot say or a span `captures` cannot place.
pub(crate) fn found<R: Recording>(captures: &Captures, run: RunId) -> Option<Found<R::Wire>> {
    let recorded = R::recorded(captures.store(), run)?;
    let read = R::read(&recorded.settings);
    Found::of((recorded.input, read), R::wire(recorded.settings)?, (recorded.track, recorded.written), captures)
}
