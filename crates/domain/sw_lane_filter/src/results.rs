//! What a lane is drawn by: the one module of this crate that names the results of eventfull and its judge.

use crate::open::{Open, Seen};
use eventfull_filter::{FilterOwned, Judge};
use eventfull_matches::{ItemMatches, ItemMatchesBuilder, Matches};
use eventfull_view::filter::LaneFilter;
use std::ops::Range;
use sw_api_types::{RunId, TrackId};
use sw_capture::eventfull_store::Store;
use sw_capture::{Tick, TickSpan};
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
    /// What each item is, by its number; empty where the numbers are not [Numbers::Open].
    pub(crate) seen: Vec<(u64, Seen)>,
    /// The items that match, by their numbers.
    pub(crate) matches: Vec<u64>,
    /// The items that do not read.
    pub(crate) unread: Vec<u64>,
}

/// Whether the items of a piece keep their numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Numbers {
    /// For good.
    Final,
    /// Until one comes out of order before them. They are kept as [Open], not in the result.
    Open,
    /// Until a state is put before them.
    States,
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
        let filter = FilterOwned {
            field: range.name.to_owned(),
            above: range.above,
            below: range.below,
        };
        // a field that needs the API of another crate is judged here instead
        Judge::new(store, (run, track), filter, &|_| None).ok().map(|judge| Self::Range(Box::new(judge)))
    }

    /// Notes that `ordinals`, whose numbers are final, were judged as `piece` says, in place of what they were judged as before.
    ///
    /// # Errors
    ///
    /// Why the result does not take them, in words.
    pub(crate) fn add(&mut self, ordinals: Range<u64>, piece: Piece) -> Result<(), String> {
        let Self::Own(built) = self else { return Ok(()) };
        built.judge_unread(ordinals, piece.matches, piece.unread).map_err(|error| error.to_string())
    }

    /// Notes that the states `ordinals` were judged as `piece` says; `start_of` tells when the one of a number starts.
    ///
    /// # Errors
    ///
    /// Why the result does not take them, in words. States have to be numbered as the ones before
    /// ([Self::is_numbered_as]).
    pub(crate) fn add_states(&mut self, ordinals: Range<u64>, piece: Piece, start_of: impl Fn(u64) -> Option<Tick>) -> Result<(), String> {
        let Self::Own(built) = self else { return Ok(()) };
        let named = (piece.matches, piece.unread);
        built.judge_states(ordinals, named, start_of).map_err(|error| error.to_string())
    }

    /// Whether the states judged have the numbers they had, as `start_of` tells when the one of a number starts.
    pub(crate) fn is_numbered_as(&mut self, start_of: impl Fn(u64) -> Option<Tick>) -> bool {
        match self {
            Self::Own(built) => built.snapshot().is_numbered_as(start_of) != Some(false),
            // eventfull's judge looks by itself
            Self::Range(_) => true,
        }
    }

    /// The snapshot a lane is drawn by, with the items of `open`.
    ///
    /// # Errors
    ///
    /// Why the result does not take them, in words.
    pub(crate) fn snapshot(&mut self, open: &Open) -> Result<ItemMatches, String> {
        let built = match self {
            Self::Own(built) => built,
            Self::Range(judge) => return Ok(judge.snapshot()),
        };
        let Some(ordinals) = open.ordinals() else {
            let made = built.snapshot();
            // without the open items of an earlier snapshot
            return Ok(made.settled().cloned().unwrap_or(made));
        };
        // all at once: they take the place of those of the snapshot before
        built
            .judge_open(ordinals, open.named(), |ordinal| open.start_of(ordinal))
            .map_err(|error| error.to_string())?;
        Ok(built.snapshot())
    }
}

/// Has `judge` judge another piece, what lies in `first` of the clock of its track before the rest;
/// `false` once nothing is left now. It judges by itself again what moved.
///
/// # Errors
///
/// Why it does not read, in words.
pub(crate) fn step(judge: &mut Judge, store: &Store, first: Option<TickSpan>) -> Result<bool, String> {
    if let Some(first) = first {
        judge.look_first(first);
    }
    let step = judge.step(store).map_err(|error| error.to_string())?;
    // of a run that is recorded it is never done, only out of items
    Ok(step.left > 0)
}

/// The result of a lane of the runs `runs`; `is_final` says that nothing of them is left to judge.
///
/// # Errors
///
/// Why they make no result, in words.
pub(crate) fn of_runs(runs: Vec<(RunId, ItemMatches)>, is_final: bool) -> Result<LaneResult, String> {
    let (mut matches, mut judged, mut unread) = (0_u64, 0_u64, 0_u64);
    for (_, run) in &runs {
        let tally = run.tally();
        matches = matches.saturating_add(tally.matches);
        judged = judged.saturating_add(tally.judged);
        unread = unread.saturating_add(tally.unread);
    }
    let drawn = LaneFilter::new(runs.into_iter().map(|(run, made)| (run, Matches::from(made)))).map_err(|error| error.to_string())?;
    let (matches, judged, unread) = (Count::new(matches), Count::new(judged), Count::new(unread));
    Ok(LaneResult {
        drawn,
        counts: Counts::Items { matches, judged, unread, is_final },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_reader::NumberedItem;

    /// The items `ordinals`, all of which match, a tick from one to the next.
    fn piece(ordinals: Range<u64>) -> Piece {
        let seen = |ordinal: u64| {
            let start = Tick(i64::try_from(ordinal).expect("a small number"));
            let item = NumberedItem { ordinal, start, flags: 0, payload: Vec::new() };
            (ordinal, Seen::of(&item))
        };
        Piece {
            seen: ordinals.clone().map(seen).collect(),
            matches: ordinals.collect(),
            unread: Vec::new(),
        }
    }

    #[test]
    fn open_items_stay_beside_final_ones_and_leave_once_forgotten() {
        let (mut result, mut open) = (RunResult::own(), Open::default());
        open.add(piece(10..12));
        let judged = |result: &mut RunResult, open: &Open| result.snapshot(open).expect("it takes them").tally().judged;
        assert_eq!(judged(&mut result, &open), 2);
        result.add(0..4, piece(0..4)).expect("it takes them");
        assert_eq!(judged(&mut result, &open), 6, "a final piece leaves the open ones");
        open.add(piece(12..13));
        assert_eq!(judged(&mut result, &open), 7);

        let (ordinals, settled) = open.settle(11).expect("one is final now");
        result.add(ordinals, settled).expect("it takes them");
        assert_eq!(judged(&mut result, &open), 7, "it counts once");
        open.forget_from(11);
        assert_eq!(judged(&mut result, &open), 5);
    }

    #[test]
    fn states_that_moved_are_told() {
        let mut result = RunResult::own();
        let start_of = |ordinal: u64| i64::try_from(ordinal).ok().map(Tick);
        result.add_states(0..3, piece(0..3), start_of).expect("it takes them");
        assert!(result.is_numbered_as(start_of));
        let put_before = |ordinal: u64| start_of(ordinal).map(|start| Tick(start.0 - 1));
        assert!(!result.is_numbered_as(put_before));
    }
}
