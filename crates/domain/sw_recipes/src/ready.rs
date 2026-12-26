//! A recipe checked against the modules in use.

use sw_api_types::DataRoot;
use sw_data_api::{DataError, PathError, RecipesErrorOwned, StepRefOwned, StepsErrorOwned};
use sw_items::recipe::{RecipeInputOwned, RecipeOwned, RecipeStepOwned, RecipeTableOwned};
use sw_modules::{InUse, StepModule};
use sw_step_tries::{Chosen, said};
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// A recipe that can run: each step that is on is in use, and its settings count.
pub struct Ready {
    pub(crate) recipe: RecipeOwned,
    /// Where it lies; `None` for one given with the call.
    pub(crate) at: Option<String>,
    pub(crate) steps: Vec<ReadyStep>,
}

/// A step that is on.
pub(crate) struct ReadyStep {
    /// Its place in the recipe.
    pub(crate) place: Index<ww_si::units::Item, u16>,
    pub(crate) chosen: Chosen,
    pub(crate) inputs: Vec<RecipeInputOwned>,
}

impl ReadyStep {
    /// `why` this step made nothing.
    pub(crate) const fn failed(&self, why: StepsErrorOwned) -> RecipesErrorOwned {
        RecipesErrorOwned::Step { step: self.place, why }
    }
}

impl Ready {
    /// The steps of `recipe` that are on, from the modules in use, `modules`; it lies at `at` unless it was given.
    ///
    /// # Errors
    ///
    /// The first step that is not in use or has a setting that does not count, or no step is on.
    pub fn new(modules: &InUse, recipe: RecipeOwned, at: Option<String>) -> Result<Self, RecipesErrorOwned> {
        let steps = steps(modules, &recipe)?;
        if steps.is_empty() {
            return Err(RecipesErrorOwned::NothingOn);
        }
        Ok(Self { recipe, at, steps })
    }

    /// Whether it starts a program that the person allowed.
    #[must_use]
    pub fn starts_a_program(&self) -> bool {
        self.modules().any(|module| module.is_program)
    }

    /// The modules its steps are of, one for each step.
    pub fn modules(&self) -> impl Iterator<Item = &StepModule> {
        self.steps.iter().map(|step| step.chosen.module())
    }
}

/// Checks that `recipe` can be kept: its steps that are on are in use with settings that count, and one answer holds it all.
///
/// # Errors
///
/// The first step at fault, or it is too long.
pub(crate) fn check(modules: &InUse, recipe: &RecipeOwned) -> Result<(), RecipesErrorOwned> {
    if !sw_step_tries::fits(recipe) {
        return Err(RecipesErrorOwned::TooLong);
    }
    steps(modules, recipe).map(drop)
}

fn steps(modules: &InUse, recipe: &RecipeOwned) -> Result<Vec<ReadyStep>, RecipesErrorOwned> {
    let all = (0_u16..).zip(recipe.steps.iter()).filter(|(_, step)| step.is_on);
    all.map(|(place, step)| ready(modules, Index::new(place), step)).collect()
}

fn ready(modules: &InUse, place: Index<ww_si::units::Item, u16>, step: &RecipeStepOwned) -> Result<ReadyStep, RecipesErrorOwned> {
    let failed = |why| RecipesErrorOwned::Step { step: place, why };
    let named = StepRefOwned { module: id(&step.module), id: id(&step.step) };
    let chosen = Chosen::new(modules, &named, &step.settings).map_err(failed)?;
    for (at, input) in (0_u16..).zip(step.inputs.iter()) {
        check_table(&input.table).map_err(|why| {
            let why = said(&format!("{}: {why}", "the table it names"));
            failed(StepsErrorOwned::Table { table: Index::new(at), why })
        })?;
    }
    Ok(ReadyStep { place, chosen, inputs: step.inputs.to_vec() })
}

/// The id `id` as a command names it: the two have the same limit.
fn id<const A: usize, const B: usize>(id: &MaxLen<String, A>) -> MaxLen<String, B> {
    const { assert!(A <= B, "an id of a recipe is one of a command") };
    MaxLen::new(id.as_str().to_owned()).expect("it is within the smaller limit")
}

/// Refuses a table that no table can lie at.
fn check_table(table: &RecipeTableOwned) -> Result<(), DataError> {
    let RecipeTableOwned::At(path) = table else { return Ok(()) };
    let why = match DataRoot::split(path) {
        Some((DataRoot::Data, _)) => return Ok(()),
        Some(_) => PathError::WrongRoot,
        None => PathError::Malformed,
    };
    Err(DataError::Path { why })
}
