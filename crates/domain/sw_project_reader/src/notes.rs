//! What a read tells beside what it gives, so nothing that is missing goes unsaid.

use core::ops::Range;
use sw_capture::{Tick, TickSpan};
use ww_si::prefix::One;
use ww_si::units::Item;
use ww_si::{Index, Nanos, Rounding, Secs};

/// A stretch nothing was recorded over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    /// How many of the samples or events read come before it.
    pub index: Index<Item, u64>,
    /// When it starts, from the start of the run.
    pub start: Nanos<i64>,
    /// How long it lasts.
    pub duration: Nanos<i64>,
}

/// What a [Note] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    /// Nothing was recorded over a part of the span.
    Gap,
    /// More may come, or would have: the run or the table is not finished.
    Unfinished,
    /// Bytes of the file do not read, and what they held may be of this read.
    Damage,
}

/// Something a caller has to know of what was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// What it is about.
    pub kind: NoteKind,
    /// It in words.
    pub text: String,
}

impl Note {
    pub(crate) fn new(kind: NoteKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into() }
    }

    /// The note of `gaps`, in a read of the track `track`; none without one.
    pub(crate) fn of_gaps(gaps: &[Gap], track: &str) -> Option<Self> {
        let first = gaps.first()?;
        let missing = gaps.iter().fold(Nanos::new(0), |sum, gap| gap.duration.saturating_add(sum));
        let count = gaps.len();
        let (s, first, missing) = (if count == 1 { "" } else { "s" }, readable(first.start), readable(missing));
        let text = format!("{count} gap{s} in {track:?}, the first at {first}, {missing} in all: see its gaps");
        Some(Self::new(NoteKind::Gap, text))
    }
}

/// `time` as a person reads it: in seconds, however many places they have.
pub(crate) fn readable(time: Nanos<i64>) -> Secs<f64> {
    time.to_saturating::<One, f64>(Rounding::NearestEven)
}

/// The gap over `stretch` after `index` samples, on the time of a run that starts at `origin`.
pub(crate) fn gap(index: Index<Item, u64>, stretch: Range<Tick>, origin: Tick) -> Gap {
    Gap {
        index,
        start: Nanos::new(stretch.start.0.saturating_sub(origin.0)),
        duration: Nanos::new(stretch.end.0.saturating_sub(stretch.start.0)),
    }
}

/// What `stretch` and `span` share; none where they do not meet.
pub(crate) fn shared(stretch: TickSpan, span: TickSpan) -> Option<Range<Tick>> {
    let (start, end) = (stretch.start().max(span.start()), stretch.end().min(span.end()));
    (start < end).then_some(start..end)
}
