//! What a lane is drawn by: the one module of this crate that names `eventfull_view::filter` and the judge of
//! `eventfull_filter`.

use eventfull_filter::{Filter, Judge, Step};
use eventfull_view::filter::{ItemMatches, ItemMatchesBuilder, LaneFilter};
use std::ops::Range;
use sw_api_types::{RunId, TrackId};
use sw_capture::Tick;
use sw_capture::eventfull_store::Store;
use sw_filter::NumberRange;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The results of the runs of a lane so far. It is a snapshot: cheap to clone, and it never changes.
#[derive(Clone, Debug)]
pub struct LaneResult {
    /// What the timeline takes.
    pub drawn: LaneFilter,
    /// How many match.
    pub counts: Counts,
}

/// How much of a lane matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counts {
    /// Of a lane of items.
    Items {
        /// The items that match.
        matches: Count<Item, u64>,
        /// The items judged.
        judged: Count<Item, u64>,
        /// Of them, the items that do not read. They never match.
        unread: Count<Item, u64>,
        /// Whether every item there is now is judged.
        is_final: bool,
    },
    /// Of a lane of samples.
    Stretches {
        /// The stretches that match.
        matches: Count<Item, u64>,
        /// The time judged.
        judged: Nanos<i64>,
        /// Whether all there is now is judged.
        is_final: bool,
    },
}

impl Counts {
    /// How many match, items or stretches.
    #[must_use]
    pub const fn matches(&self) -> Count<Item, u64> {
        match self {
            Self::Items { matches, .. } | Self::Stretches { matches, .. } => *matches,
        }
    }

    /// Whether all there is now is judged.
    #[must_use]
    pub const fn is_final(&self) -> bool {
        match self {
            Self::Items { is_final, .. } | Self::Stretches { is_final, .. } => *is_final,
        }
    }
}

/// What a piece of a run was judged as.
#[derive(Debug, Default)]
pub(crate) struct Piece {
    /// When each item starts, on the clock of its track; kept for a track of states alone, whose items are numbered anew
    /// when one is put before them.
    pub(crate) starts: Option<Vec<Tick>>,
    /// The items that match, by their numbers.
    pub(crate) matches: Vec<u64>,
    /// The items that do not read.
    pub(crate) unread: Vec<u64>,
}

/// The result of one run as it is made.
pub(crate) enum RunResult {
    /// Judged here.
    Own(ItemMatchesBuilder),
    /// A range of one number, judged by eventfull.
    Range(Box<Judge>),
}

impl RunResult {
    pub(crate) fn own() -> Self {
        Self::Own(ItemMatchesBuilder::new())
    }

    /// The items of `track` of `run` with a number in `range`; `None` where eventfull does not read the field.
    pub(crate) fn range(store: &Store, (run, track): (RunId, TrackId), range: &NumberRange<'_>) -> Option<Self> {
        let filter = Filter { field: range.name, above: range.above, below: range.below };
        Judge::new(store, run, track, filter).ok().map(|judge| Self::Range(Box::new(judge)))
    }

    /// Notes that `ordinals` were judged as `piece` says, in place of what they were judged as before.
    ///
    /// # Errors
    ///
    /// Why the result does not take them, in words.
    pub(crate) fn add(&mut self, ordinals: Range<u64>, piece: Piece) -> Result<(), String> {
        match self {
            Self::Own(built) => match piece.starts {
                None => built.judge_unread(ordinals, piece.matches, piece.unread).map_err(|error| error.to_string()),
                Some(starts) => {
                    let first = ordinals.start;
                    let start = |ordinal: u64| {
                        let nth = ordinal.checked_sub(first).and_then(|nth| usize::try_from(nth).ok());
                        nth.and_then(|nth| starts.get(nth)).copied().unwrap_or(Tick(i64::MAX))
                    };
                    let judged = built.judge_states(ordinals, (piece.matches, piece.unread), start);
                    judged.map_err(|error| error.to_string())
                }
            },
            Self::Range(_) => Ok(()),
        }
    }

    /// The snapshot a lane is drawn by.
    pub(crate) fn snapshot(&self) -> ItemMatches {
        match self {
            Self::Own(built) => built.snapshot(),
            Self::Range(judge) => judge.snapshot(),
        }
    }
}

/// Whether `judge` judged another piece; `false` once it has to wait for more items.
///
/// # Errors
///
/// Why it does not read, in words.
pub(crate) fn step(judge: &mut Judge, store: &Store, first: Option<Range<u64>>) -> Result<bool, String> {
    if let Some(first) = first {
        judge.look_first(first);
    }
    let Step { waits, .. } = judge.step(store).map_err(|error| error.to_string())?;
    Ok(!waits)
}

/// The result of a lane of the runs `runs`; `is_final` says that nothing of them is left to judge.
///
/// # Errors
///
/// Why they make no result, in words.
pub(crate) fn of_runs(runs: Vec<(RunId, ItemMatches)>, is_final: bool) -> Result<LaneResult, String> {
    let (mut matches, mut judged, mut unread) = (0_u64, 0_u64, 0_u64);
    for (_, run) in &runs {
        let tally = run.counts();
        matches = matches.saturating_add(tally.matches);
        judged = judged.saturating_add(tally.judged);
        unread = unread.saturating_add(tally.unread);
    }
    let drawn = LaneFilter::new(runs).map_err(|error| error.to_string())?;
    let (matches, judged, unread) = (Count::new(matches), Count::new(judged), Count::new(unread));
    Ok(LaneResult {
        drawn,
        counts: Counts::Items { matches, judged, unread, is_final },
    })
}
