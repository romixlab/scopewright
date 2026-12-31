//! What a decoder left in a project before an earlier end of the app, and what of it a new pass takes the place of.
//!
//! An output does not say which run it was decoded from: a run that names its input is stored and deleted only with that
//! one. So it is told by where it lies: the same decoder over the same items begins and ends at the same ticks. In doubt it
//! stays, as a doubled lane costs less than a lost one.

use crate::pass::{DecodeError, Recipe};
use crate::tracks::{DECODER_DIMENSION, OUTPUT_DIMENSION};
use eventfull_core::{FactRef, ProjectState};
use std::collections::BTreeSet;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, RunId, Tick, TrackId, runs_on_timeline};
use ww_tape::TrackDefOwned;

/// The runs a decoder left in the project, as a pass of the same decoder finds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Left {
    /// Those the output of the pass takes the place of: it has the same span and each of their tracks.
    pub replaced: Vec<RunId>,
    /// The others: their input is gone or not decoded again yet, or they have another span or a track more.
    pub others: Vec<RunId>,
}

/// What the decoder of `recipe` left on the timeline of `captures`, but for its `own` runs, those of the passes since it was
/// attached. `output` is one of these, of a pass that read its input to the end and closed.
///
/// # Errors
///
/// [DecodeError] when a run does not read or has no place.
pub fn left_of(captures: &Captures, recipe: &Recipe, (output, own): (RunId, &[RunId])) -> Result<Left, DecodeError> {
    let store = captures.store();
    let state = store.project().state();
    let by = (&*recipe.kind.about.name, recipe.name.as_str());
    let new = Shown::of(captures, &state, output)?;
    let mut left = Left::default();
    for run in runs_on_timeline(store, &state) {
        if run == output || own.contains(&run) || is_compared(&state, run) {
            continue;
        }
        if !store.described(run)?.tracks.values().any(|def| is_output_of(def, by)) {
            continue;
        }
        let old = Shown::of(captures, &state, run)?;
        if new.as_ref().zip(old.as_ref()).is_some_and(|(new, old)| new.replaces(old)) {
            left.replaced.push(run);
        } else {
            left.others.push(run);
        }
    }
    Ok(left)
}

/// Where a closed run shows, on the session's clock, and its tracks.
struct Shown {
    start: Tick,
    end: Tick,
    tracks: BTreeSet<TrackId>,
}

impl Shown {
    /// `run` of `captures`; `None` when it shows nothing, has no end, or shows in more than one place.
    fn of(captures: &Captures, state: &ProjectState, run: RunId) -> Result<Option<Self>, DecodeError> {
        let mut puts = state.puts.range(puts_of(run)).map(|(_, put)| put);
        let (Some(put), None) = (puts.next(), puts.next()) else {
            return Ok(None);
        };
        // an end the app did not come to write: it was cut off, and what it read is not known
        let Some(range) = put.range.filter(|range| range.span.end() != Tick(i64::MAX)) else {
            return Ok(None);
        };
        let start = captures.on_session((range.clock, range.span.start()))?;
        let end = captures.on_session((range.clock, range.span.end()))?;
        let tracks = captures.store().described(run)?.tracks.values().map(track_def_id).collect();
        Ok(start.zip(end).map(|(start, end)| Self { start, end, tracks }))
    }

    /// Whether it holds what `old` does: it has the same span and each of its tracks.
    fn replaces(&self, old: &Self) -> bool {
        self.start == old.start && self.end == old.end && old.tracks.is_subset(&self.tracks)
    }
}

/// The places of every put of `run`.
fn puts_of(run: RunId) -> core::ops::RangeInclusive<FactRef> {
    FactRef { run, ordinal: 0 }..=FactRef { run, ordinal: u64::MAX }
}

/// Whether `run` came with a project that is compared with this one.
fn is_compared(state: &ProjectState, run: RunId) -> bool {
    state.puts.range(puts_of(run)).any(|(_, put)| put.from.is_some())
}

/// Whether `def` is as a decoder writes it: what is made of its track has more dimensions.
fn is_output_of(def: &TrackDefOwned, (label, name): (&str, &str)) -> bool {
    let [decoder, output] = def.dimensions.as_slice() else {
        return false;
    };
    def.label == label && decoder.name == DECODER_DIMENSION && decoder.value == name && output.name == OUTPUT_DIMENSION
}
