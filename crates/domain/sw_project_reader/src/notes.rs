//! What a read tells beside what it gives, so nothing that is missing goes unsaid.

use core::ops::Range;
use sw_capture::{Tick, TickSpan};
use ww_si::Nanos;

/// A stretch nothing was recorded over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    /// How many of the samples or events read come before it.
    pub index: usize,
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
        let missing = gaps.iter().fold(0_i64, |sum, gap| sum.saturating_add(gap.duration.get()));
        let count = gaps.len();
        let (s, first, missing) = (if count == 1 { "" } else { "s" }, seconds(first.start.get()), seconds(missing));
        let text = format!("{count} gap{s} in {track:?}, the first at {first} s, {missing} s in all: see its gaps");
        Some(Self::new(NoteKind::Gap, text))
    }
}

/// `nanos` in seconds, to read.
pub(crate) fn seconds(nanos: i64) -> f64 {
    nanos as f64 / 1e9
}

/// The gap over `stretch` after `index` samples, on the time of a run that starts at `origin`.
pub(crate) fn gap(index: usize, stretch: Range<Tick>, origin: Tick) -> Gap {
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
