//! The recipes of the session's derived tracks.
//!
//! A save writes one per result of an analysis as an item of the project (`sw_session::recipes`), and an opened
//! project computes again each result whose data it lacks.
//!
//! A result whose job still ran at the save holds only part of its data: opened again, it is computed anew with the
//! same producer and settings, in place of the part. A result that reads another result computed anew is computed
//! anew too, over the new one; so the recipes run in the order of their inputs.

use crate::analysis::{self, Kind};
use crate::work::{Host, Reply};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef};
use sw_capture::Captures;
use sw_items::derived::{DerivedData, DerivedOwned};
use sw_session::TapeError;
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::CallError;

/// The eventfull producers of the analyses this build runs.
fn producers() -> Vec<&'static str> {
    let mut producers = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    producers.push(crate::spectrogram::KIND.producer);
    producers.extend([
        crate::bursts::KIND.producer,
        crate::rate::KIND.producer,
        crate::filter::KIND.producer,
        crate::heat_map::KIND.producer,
        crate::operator::KIND.producer,
    ]);
    producers
}

/// The recipes of the session's results, as a save writes them.
#[derive(Debug, Default)]
pub struct Recipes(Vec<DerivedOwned>);

impl Recipes {
    /// The recipe of every result of `session` now. It takes the session's tapes for a moment: call it before them.
    pub fn of<H: Host>(session: &H) -> Self {
        let mut recipes = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        recipes.extend(analysis::recipes(&crate::spectrogram::KIND, session));
        recipes.extend(analysis::recipes(&crate::bursts::KIND, session));
        recipes.extend(analysis::recipes(&crate::rate::KIND, session));
        recipes.extend(analysis::recipes(&crate::filter::KIND, session));
        recipes.extend(analysis::recipes(&crate::heat_map::KIND, session));
        recipes.extend(analysis::recipes(&crate::operator::KIND, session));
        Self(recipes)
    }

    /// Writes the recipes as the items of the project of `captures`, in place of those it held. The recipes of a
    /// producer this build does not run stay as they are.
    ///
    /// # Errors
    ///
    /// [TapeError] when the store refuses an item.
    pub fn store(&self, captures: &Captures) -> Result<(), TapeError> {
        sw_session::recipes::store(captures, &self.0, &producers())
    }
}

/// Saves into the project of `session` each unsaved result its kind's setting now keeps, inputs before what reads them
/// (TL-230). Call it before [Recipes::of], which names the results still unsaved. Whether it saved any.
pub fn keep<H: Host>(session: &H) -> bool {
    let settings = session.analysis();
    let mut saved = false;
    #[cfg(not(target_arch = "wasm32"))]
    {
        saved |= analysis::keep(&crate::spectrogram::KIND, session, &settings);
    }
    saved |= analysis::keep(&crate::bursts::KIND, session, &settings);
    saved |= analysis::keep(&crate::rate::KIND, session, &settings);
    saved |= analysis::keep(&crate::filter::KIND, session, &settings);
    saved |= analysis::keep(&crate::heat_map::KIND, session, &settings);
    saved | analysis::keep(&crate::operator::KIND, session, &settings)
}

/// Saves derived track `output` into the project of `session` from now on, whatever its kind's setting says (TL-242).
///
/// # Errors
///
/// [SessionError::NotFound] for a track no analysis writes; a wrong state when the store refuses the save.
pub fn keep_derived<H: Host>(session: &H, output: TrackRef) -> Reply<()> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(kept) = analysis::keep_one(&crate::spectrogram::KIND, session, output) {
        return kept;
    }
    analysis::keep_one(&crate::bursts::KIND, session, output)
        .or_else(|| analysis::keep_one(&crate::rate::KIND, session, output))
        .or_else(|| analysis::keep_one(&crate::filter::KIND, session, output))
        .or_else(|| analysis::keep_one(&crate::heat_map::KIND, session, output))
        .or_else(|| analysis::keep_one(&crate::operator::KIND, session, output))
        .unwrap_or(Err(CallError::Api(SessionError::NotFound)))
}

/// Computes again, as jobs of `actor`, the results the store of `session` lacks the data of, then the part of
/// each run of a lane that has none (TL-244): a recipe names its lane by its input track.
///
/// A recipe that does not begin is logged and left: its result shows what the project holds.
pub fn resume<H: Host>((session, actor): (&Arc<H>, ActorId)) {
    let captures = session.tapes().captures().clone();
    let mut pending = sw_session::recipes::load(&captures);
    // The run each result computed anew was written to before, and the run it writes now.
    let mut anew: BTreeMap<RunId, Option<RunId>> = BTreeMap::new();
    while let Some(at) = next(&pending) {
        let recipe = pending.swap_remove(at);
        let input = anew.get(&recipe.input_run).copied();
        // an unsaved result held came along from the store the project lay in before (TL-278)
        let held = |recipe: &DerivedOwned| recipe.data == DerivedData::Whole || captures.store().is_unsaved(recipe.run);
        if held(&recipe) && input.is_none() {
            continue;
        }
        let Some(input_run) = input.unwrap_or(Some(recipe.input_run)) else {
            anew.insert(recipe.run, None);
            continue;
        };
        let input = TrackRef { run: input_run, track: recipe.input_track };
        if recipe.producer.as_str() == crate::operator::KIND.producer {
            // the channels of one run are one job, as a split begins them
            let of_run = |other: &mut DerivedOwned| {
                let same =
                    other.producer == recipe.producer && (other.input_run, other.input_track) == (recipe.input_run, recipe.input_track);
                same && (anew.contains_key(&recipe.input_run) || !held(other))
            };
            let mut together: Vec<DerivedOwned> = pending.extract_if(.., of_run).collect();
            together.push(recipe);
            anew.extend(operators_again((session, actor), &together, input));
            continue;
        }
        anew.insert(recipe.run, again((session, actor), &recipe, input));
    }
    crate::kinds::fill(session, actor);
}

/// The recipe of `pending` to run first: one whose input no other pending recipe writes. `None` once none is left.
fn next(pending: &[DerivedOwned]) -> Option<usize> {
    let first = pending.iter().position(|recipe| pending.iter().all(|other| other.run != recipe.input_run));
    // Recipes that read each other in a ring cannot come from one session; they run as listed.
    first.or_else(|| (!pending.is_empty()).then_some(0))
}

/// Begins the result of `recipe` over `input` again: the run it writes now, `None` when it did not begin.
fn again<H: Host>(session: (&Arc<H>, ActorId), recipe: &DerivedOwned, input: TrackRef) -> Option<RunId> {
    let settings = recipe.settings.as_slice();
    let producer = recipe.producer.as_str();
    #[cfg(not(target_arch = "wasm32"))]
    if producer == crate::spectrogram::KIND.producer {
        return output(&crate::spectrogram::KIND, session, |s| crate::spectrogram::again(s, input, settings));
    }
    if producer == crate::bursts::KIND.producer {
        return output(&crate::bursts::KIND, session, |s| crate::bursts::again(s, input, settings));
    }
    if producer == crate::rate::KIND.producer {
        return output(&crate::rate::KIND, session, |s| {
            crate::follow::again::<eventfull_rate::Producer, _>(s, (input, settings))
        });
    }
    if producer == crate::filter::KIND.producer {
        return output(&crate::filter::KIND, session, |s| {
            crate::follow::again::<eventfull_filter::Producer, _>(s, (input, settings))
        });
    }
    if producer == crate::heat_map::KIND.producer {
        return output(&crate::heat_map::KIND, session, |s| {
            crate::follow::again::<eventfull_histogram::Producer, _>(s, (input, settings))
        });
    }
    not_resumed(producer, &"a producer this build does not run");
    None
}

/// Begins the operators of `recipes` over `input` again, as one job: the run each was written to before, and the run it
/// writes now, `None` when they did not begin.
fn operators_again<H: Host>(session: (&Arc<H>, ActorId), recipes: &[DerivedOwned], input: TrackRef) -> Vec<(RunId, Option<RunId>)> {
    let settings: Vec<&[u8]> = recipes.iter().map(|recipe| recipe.settings.as_slice()).collect();
    match crate::operator::again(session, input, &settings) {
        Ok(runs) => recipes.iter().zip(runs).map(|(recipe, run)| (recipe.run, Some(run))).collect(),
        Err(error) => {
            not_resumed(crate::operator::KIND.producer, &error);
            recipes.iter().map(|recipe| (recipe.run, None)).collect()
        }
    }
}

/// Runs `begin` and gives the run of the result of `kind` it began.
fn output<H: Host, S>(
    kind: &Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    begin: impl FnOnce((&Arc<H>, ActorId)) -> Reply<JobId>,
) -> Option<RunId> {
    match begin((session, actor)) {
        Ok(job) => analysis::output_of(kind, &**session, job),
        Err(error) => {
            not_resumed(kind.path, &error);
            None
        }
    }
}

/// A result of `what` was not computed again because of `why`.
fn not_resumed(what: &str, why: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "analysis.not_resumed",
        "a result of {what} was not computed again: {why}",
        what: str = logweaver_marks::Text::format(format_args!("{what}")).as_str(),
        why: str = logweaver_marks::Text::format(format_args!("{why}")).as_str()
    );
}
