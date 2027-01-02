//! What the tries of steps and recipes and the calls of modules come to (AI-41, DATA-20, DATA-26).

use sw_data_api::{MODULE_CALL_TEXT_MAX, ModuleCallErrorOwned, RecipeAnswerOwned, RecipesErrorOwned, StepsErrorOwned};
use sw_data_jobs::{Came, Tries};
use sw_jobs::Ended;
use sw_step_tries::Outcome;
use ww_api::prelude::MaxLen;

/// Why the job failed. A job's error is read as words of the app, so those of the module are in `data.steps.tried` alone.
const FAILED: &str = "the step made nothing: `data.steps.tried` says why";
/// Why the job failed; the words of a module are in `data.recipes.tried` alone.
const RECIPE_FAILED: &str = "the recipe made nothing: `data.recipes.tried` says why";

/// Why the job failed; the words of a module are in `data.module_called` alone.
const CALL_FAILED: &str = "the call of the module came to nothing: `data.module_called` says why and how far it got";

/// What a call of a module comes to: the sentence it answered, empty where it says nothing.
pub type CallOutcome = Result<MaxLen<String, MODULE_CALL_TEXT_MAX>, ModuleCallErrorOwned>;

/// What a try or a run comes to.
pub type RecipeOutcome = Result<RecipeAnswerOwned, RecipesErrorOwned>;

/// What a try in a session comes to.
#[derive(Clone)]
pub enum Tried {
    /// One of a step.
    Step(Outcome),
    /// One of a recipe, or a run that kept its result.
    Recipe(RecipeOutcome),
    /// A call of a module.
    Called(CallOutcome),
    /// Its work panicked.
    BrokeOff,
}

/// The tries of the process.
pub type AllTries<S> = Tries<S, Tried>;

impl Came for Tried {
    fn broke_off() -> Self {
        Self::BrokeOff
    }

    fn ended(&self) -> Ended<'static> {
        match self {
            // what was done before the stop is kept, and `data.recipes.tried` tells of it
            Self::Recipe(Ok(RecipeAnswerOwned::Series(kept))) if kept.is_stopped => Ended::Cancelled,
            Self::Step(Ok(_)) | Self::Recipe(Ok(_)) | Self::Called(Ok(_)) => Ended::Done,
            Self::Called(Err(ModuleCallErrorOwned::Stopped { .. })) => Ended::Cancelled,
            Self::Called(Err(_)) => Ended::Failed(CALL_FAILED),
            Self::Step(Err(StepsErrorOwned::Stopped)) | Self::Recipe(Err(RecipesErrorOwned::Stopped)) => Ended::Cancelled,
            Self::Step(Err(_)) => Ended::Failed(FAILED),
            Self::Recipe(Err(_)) | Self::BrokeOff => Ended::Failed(RECIPE_FAILED),
        }
    }
}
