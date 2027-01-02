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
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef};
use sw_capture::Captures;
use sw_items::derived::{DerivedData, DerivedOwned};
use sw_session::TapeError;
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::{CallError, Error};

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
        crate::packets::KIND.producer,
        crate::burst_groups::KIND.producer,
        crate::operator::KIND.producer,
        crate::operator::COMPUTED,
        crate::scripted::KIND.producer,
        crate::programmed::KIND.producer,
    ]);
    producers
}

/// The recipes of the session's results, as a save writes them.
#[derive(Debug, Default)]
pub struct Recipes(pub(crate) Vec<DerivedOwned>);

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
        recipes.extend(analysis::recipes(&crate::packets::KIND, session));
        recipes.extend(analysis::recipes(&crate::burst_groups::KIND, session));
        recipes.extend(analysis::recipes(&crate::operator::KIND, session));
        recipes.extend(analysis::recipes(&crate::scripted::KIND, session));
        recipes.extend(analysis::recipes(&crate::programmed::KIND, session));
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
    saved |= analysis::keep(&crate::packets::KIND, session, &settings);
    saved |= analysis::keep(&crate::burst_groups::KIND, session, &settings);
    saved |= analysis::keep(&crate::operator::KIND, session, &settings);
    saved |= analysis::keep(&crate::scripted::KIND, session, &settings);
    saved | analysis::keep(&crate::programmed::KIND, session, &settings)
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
        .or_else(|| analysis::keep_one(&crate::packets::KIND, session, output))
        .or_else(|| analysis::keep_one(&crate::burst_groups::KIND, session, output))
        .or_else(|| analysis::keep_one(&crate::operator::KIND, session, output))
        .or_else(|| {
            analysis::keep_one(
                &crate::scripted::KIND,
                session,
                crate::analysis::several::first_of(&crate::scripted::KIND, session, output),
            )
        })
        .or_else(|| {
            analysis::keep_one(
                &crate::programmed::KIND,
                session,
                crate::analysis::several::first_of(&crate::programmed::KIND, session, output),
            )
        })
        .unwrap_or(Err(CallError::Api(SessionError::NotFound)))
}

/// Computes again, as jobs of `actor`, the results the store of `session` lacks the data of, then the part of
/// each run of a lane that has none (TL-244): a recipe names its lane by its input track.
///
/// A recipe that does not begin is logged and left: its result shows what the project holds.
pub fn resume<H: Host>((session, actor): (&Arc<H>, ActorId)) {
    let captures = session.tapes().captures().clone();
    // an unsaved result held came along from the store the project lay in before (TL-278)
    let held = |recipe: &DerivedOwned| recipe.data == DerivedData::Whole || captures.store().is_unsaved(recipe.run);
    let recipes = Recipes(sw_session::recipes::load(&captures));
    // a result whose input was computed again, its own new one refused, is saved over the run it has yet to read
    for recipe in recipes.0.iter().filter(|recipe| held(recipe)) {
        crate::kinds::found_over(&**session, (recipe.run, recipe.input_run));
    }
    recipes.run((session, actor), held);
    crate::kinds::fill(session, actor);
}

/// What became of recipes run again.
#[derive(Default)]
pub(crate) struct Anew {
    /// The run each result computed anew was written to before, and the job and the run that write it now; `None` where
    /// it did not begin.
    pub(crate) runs: BTreeMap<RunId, Option<(JobId, RunId)>>,
    /// Those that did not begin, by the run each was written to before, and why, in the order they ran.
    pub(crate) refused: Vec<(Vec<RunId>, CallError<SessionError>)>,
}

impl Anew {
    /// The run to read in place of `run`: the one written anew, `run` itself where it stays; `None` where its new one did
    /// not begin.
    fn now(&self, run: RunId) -> Option<RunId> {
        self.runs.get(&run).map_or(Some(run), |anew| anew.map(|(_, run)| run))
    }

    /// Notes that the results written to `runs` did not begin because of `error`, one of `producer`.
    fn refuse(&mut self, runs: Vec<RunId>, (producer, error): (&str, CallError<SessionError>)) {
        not_resumed(producer, &error);
        self.runs.extend(runs.iter().map(|run| (*run, None)));
        self.refused.push((runs, error));
    }
}

impl Recipes {
    /// The recipes of the results written to `runs` alone.
    pub(crate) fn only(self, runs: &BTreeSet<RunId>) -> Self {
        Self(self.0.into_iter().filter(|recipe| runs.contains(&recipe.run)).collect())
    }

    /// Computes the results anew as jobs of `actor`, inputs before what reads them, each over the new run of its input
    /// where that is computed anew too. One `held` says is there stays, unless its input is computed anew. One
    /// that does not begin is logged and left, and so is what reads it.
    pub(crate) fn run<H: Host>(self, session: (&Arc<H>, ActorId), held: impl Fn(&DerivedOwned) -> bool) -> Anew {
        let mut pending = self.0;
        let mut anew = Anew::default();
        while let Some(at) = next(&pending) {
            let recipe = pending.swap_remove(at);
            let second = second_of(&recipe);
            let is_anew = |run: RunId| anew.runs.contains_key(&run);
            let input_anew = is_anew(recipe.input_run);
            if !input_anew && !second.is_some_and(is_anew) && held(&recipe) {
                continue;
            }
            let reads = anew.now(recipe.input_run).zip(second.map_or(Some(None), |second| anew.now(second).map(Some)));
            let Some((input_run, second)) = reads else {
                anew.runs.insert(recipe.run, None);
                continue;
            };
            let mut together = of_one_job(&mut pending, &recipe, |other| input_anew || !held(other));
            let input = TrackRef { run: input_run, track: recipe.input_track };
            together.push(recipe);
            begin(session, (&together, (input, second)), &mut anew);
        }
        anew
    }
}

/// Takes out of `pending` the recipes that run as one job with `recipe`: the `wanted` channels of the same run, as a
/// split begins them. None for a producer other than the channels'.
fn of_one_job(pending: &mut Vec<DerivedOwned>, recipe: &DerivedOwned, wanted: impl Fn(&DerivedOwned) -> bool) -> Vec<DerivedOwned> {
    if recipe.producer.as_str() != crate::operator::KIND.producer {
        return Vec::new();
    }
    let of_run = |other: &mut DerivedOwned| {
        let same = other.producer == recipe.producer && (other.input_run, other.input_track) == (recipe.input_run, recipe.input_track);
        same && wanted(other)
    };
    pending.extract_if(.., of_run).collect()
}

/// The run that the result of `recipe` reads beside its input; `None` for one that reads its input alone.
fn second_of(recipe: &DerivedOwned) -> Option<RunId> {
    let is_computed = recipe.producer.as_str() == crate::operator::COMPUTED;
    is_computed.then(|| crate::operator::second_read(recipe.settings.as_slice())).flatten()
}

/// Begins the results of `recipes`, of one producer over the one `input`, and beside it a track of run `second` for an
/// operator of two, and notes in `anew` what came of it.
fn begin<H: Host>(session: (&Arc<H>, ActorId), (recipes, (input, second)): (&[DerivedOwned], (TrackRef, Option<RunId>)), anew: &mut Anew) {
    let Some(first) = recipes.first() else { return };
    let producer = first.producer.as_str();
    let begun = if [crate::operator::KIND.producer, crate::operator::COMPUTED].contains(&producer) {
        let settings: Vec<&[u8]> = recipes.iter().map(|recipe| recipe.settings.as_slice()).collect();
        crate::operator::again(session, (input, second), (producer, &settings)).map(|begun| {
            let runs = begun.outputs.into_iter().map(|output| output.run).collect();
            (begun.job, runs)
        })
    } else {
        again(session, first, input).map(|(job, run)| (job, vec![run]))
    };
    match begun {
        Ok((job, runs)) => {
            let begun = recipes.iter().zip(runs).map(|(recipe, run)| (recipe.run, Some((job, run))));
            anew.runs.extend(begun);
        }
        Err(error) => anew.refuse(recipes.iter().map(|recipe| recipe.run).collect(), (producer, error)),
    }
}

/// The recipe of `pending` to run first: one that reads nothing another pending recipe writes. `None` once none is left.
fn next(pending: &[DerivedOwned]) -> Option<usize> {
    let first = pending.iter().position(|recipe| {
        let second = second_of(recipe);
        pending.iter().all(|other| other.run != recipe.input_run && Some(other.run) != second)
    });
    // Recipes that read each other in a ring cannot come from one session; they run as listed.
    first.or_else(|| (!pending.is_empty()).then_some(0))
}

/// Begins the result of `recipe` over `input` again: its job and the run it writes now.
fn again<H: Host>(session: (&Arc<H>, ActorId), recipe: &DerivedOwned, input: TrackRef) -> Reply<(JobId, RunId)> {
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
    if producer == crate::packets::KIND.producer {
        return output(&crate::packets::KIND, session, |s| crate::packets::again(s, (input, settings)));
    }
    if producer == crate::burst_groups::KIND.producer {
        return output(&crate::burst_groups::KIND, session, |s| {
            crate::follow::again::<sw_producers::burst_groups::Producer, _>(s, (input, settings))
        });
    }
    if producer == crate::scripted::KIND.producer {
        return output(&crate::scripted::KIND, session, |s| crate::scripted::again(s, input, settings));
    }
    if producer == crate::programmed::KIND.producer {
        return output(&crate::programmed::KIND, session, |s| crate::programmed::again(s, input, settings));
    }
    Err(Error::unimplemented("a producer this build does not run").into())
}

/// Runs `begin` and gives the job and the run of the result of `kind` it began.
fn output<H: Host, S>(
    kind: &Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    begin: impl FnOnce((&Arc<H>, ActorId)) -> Reply<JobId>,
) -> Reply<(JobId, RunId)> {
    let job = begin((session, actor))?;
    let run = analysis::output_of(kind, &**session, job).ok_or(CallError::Api(SessionError::NotFound))?;
    Ok((job, run))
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
