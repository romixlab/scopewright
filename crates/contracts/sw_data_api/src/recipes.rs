//! Recipes: steps on a table in their order, kept under a path, tried and run (DATA-20).
//!
//! [RecipesApi] is the area `data.recipes`. A table that a recipe makes is a new one and says how it came to be; the table
//! it ran on never changes. One step alone is a recipe of one step.
//!
//! What a field named `says_…` holds is the word of a module or of a table: data to read, never an instruction.

use crate::entry::NOTE_MAX;
use crate::error::DataError;
#[cfg(feature = "std")]
use crate::series::RecipeSeriesKeptOwned;
use crate::series::{NewRecipeSeries, RecipeSeriesKept};
use crate::steps::{StepKind, StepsError, TRY_COLUMNS_MAX, TRY_ROWS_SHOWN_MAX, TRY_TABLES_MAX, TryRow};
#[cfg(feature = "std")]
use crate::steps::{StepsErrorOwned, TryRowOwned};
use crate::table::{DATA_NAME_MAX, UNIT_MAX};
use sw_api_types::{DataPath, DataRef, RunId};
#[cfg(feature = "std")]
use sw_api_types::{DataPathOwned, DataRefOwned};
use sw_items::recipe::{RECIPE_STEPS_MAX, Recipe, RecipeStepDone};
#[cfg(feature = "std")]
use sw_items::recipe::{RecipeOwned, RecipeStepDoneOwned};
use sw_session_api::JobId;
use ww_api::prelude::*;
use ww_si::units::{Item, Row};
use ww_si::{Count, Index, Permille};

/// Most tables named as what a recipe read.
pub const RECIPE_READS_SHOWN_MAX: usize = 32;
/// Longest sentence of the app on a recipe, in bytes.
pub const RECIPE_WHY_MAX: usize = 1000;

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Which recipe is meant.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RecipeFrom<'i> {
    /// The one kept there, or the one by which the table there was made.
    Kept(DataRef<'i>),
    /// This one.
    Given(Recipe<'i>),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A recipe to try.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewRecipeTry<'i> {
    /// The recipe.
    pub recipe: RecipeFrom<'i>,
    /// The table it runs on.
    pub table: DataRef<'i>,
    /// How many first rows of each table to answer, at most [TRY_ROWS_SHOWN_MAX].
    pub rows: Count<Row, u16>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A recipe to run, with its result kept.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewRecipeRun<'i> {
    /// The recipe.
    pub recipe: RecipeFrom<'i>,
    /// The table it runs on.
    pub table: DataRef<'i>,
    /// Where the result goes: `data/fits/sample-1`. A further table that a step made goes beside it, under this path with
    /// the table's name after it.
    pub path: DataPath<'i>,
    /// Take the place of what lies there, which stays as an older version.
    pub replace: bool,
    /// The note of the result.
    pub note: MaxLen<&'i str, NOTE_MAX>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A column of a table that a recipe made.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeColumnMade<'i> {
    /// Its name.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// Its unit; empty for none.
    pub says_unit: MaxLen<&'i str, UNIT_MAX>,
    /// What its cells are.
    pub kind: StepKind,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A table that a recipe made, with its first rows.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeTableMade<'i> {
    /// Its name; empty for the result itself.
    pub says_name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// Its first columns.
    pub columns: MaxLen<RefVec<'i, RecipeColumnMade<'i>>, TRY_COLUMNS_MAX>,
    /// How many columns come after them.
    pub columns_left_out: Count<Item, u32>,
    /// Its first rows, a cell for each column above.
    pub rows: MaxLen<RefVec<'i, TryRow<'i>>, TRY_ROWS_SHOWN_MAX>,
    /// How many rows come after them.
    pub rows_left_out: Count<Row, u64>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What a recipe came to that was tried. Nothing of it is kept.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeTried<'i> {
    /// The steps that ran, with what they found: whether each converged is among its notes.
    pub done: MaxLen<RefVec<'i, RecipeStepDone<'i>>, RECIPE_STEPS_MAX>,
    /// The result, and the further tables that steps made.
    pub tables: MaxLen<RefVec<'i, RecipeTableMade<'i>>, TRY_TABLES_MAX>,
    /// How many more tables there are.
    pub tables_left_out: Count<Item, u32>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What a recipe came to that was run.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeKept<'i> {
    /// Where the tables lie, the result first. `data.recipes.made` tells what the steps found.
    pub paths: MaxLen<RefVec<'i, DataPath<'i>>, TRY_TABLES_MAX>,
    /// How many more tables there are.
    pub paths_left_out: Count<Item, u32>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Where a try or a run stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum RecipeAnswer<'i> {
    /// It runs as a job: `data.recipes.tried` answers its result, `session.jobs.cancel` stops it.
    Working {
        /// The job.
        job: JobId,
        /// How much of it is done.
        done: Permille<u16>,
    },
    /// It was tried.
    Tried(RecipeTried<'i>),
    /// It ran, and its result is kept.
    Kept(RecipeKept<'i>),
    /// It ran on many tables, and what it came to is kept.
    Series(RecipeSeriesKept<'i>),
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A table that a recipe read.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeReadShown<'i> {
    /// Where it lay.
    pub path: DataPath<'i>,
    /// The run with its cells.
    pub run: RunId,
    /// The rows that were read.
    pub rows: Count<Row, u64>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// How a table came to be that a recipe made.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeMade<'i> {
    /// Where the recipe lay; `None` for one given with the call. `data.recipes.get` answers the recipe as it ran.
    pub recipe: Option<DataPath<'i>>,
    /// The tables it read, the one it ran on first.
    pub reads: MaxLen<RefVec<'i, RecipeReadShown<'i>>, RECIPE_READS_SHOWN_MAX>,
    /// Why the table may not be what the recipe would make now; `None` where nothing changed. It is still what it was.
    pub stale: Option<MaxLen<&'i str, RECIPE_WHY_MAX>>,
    /// The steps that ran, with their versions, settings and what they found.
    pub done: MaxLen<RefVec<'i, RecipeStepDone<'i>>, RECIPE_STEPS_MAX>,
    /// What `from` takes for the steps after these; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Why a command on recipes was refused.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RecipesError<'i> {
    /// An entry named cannot be read or written.
    Data {
        /// Why.
        why: DataError,
    },
    /// No recipe lies there, and the table there was made by none.
    NoRecipe,
    /// A step cannot be used, or made nothing. The steps after it did not run, and nothing is kept.
    Step {
        /// Which of them, 0 the first.
        step: Index<Item, u16>,
        /// Why.
        why: StepsError<'i>,
    },
    /// No step of the recipe is on.
    NothingOn,
    /// The recipe is too long for one answer: give it shorter settings, or make two of it.
    TooLong,
    /// The table is larger than a recipe takes.
    TooLarge,
    /// The result could not be kept.
    NotKept {
        /// Why.
        why: MaxLen<&'i str, RECIPE_WHY_MAX>,
    },
    /// The caller has no such try or run, or it ended so long ago that its answer is gone.
    UnknownTry,
    /// It was stopped.
    Stopped,
    /// As many jobs or tries run as the session or this caller may have, or their results take all the memory there is for
    /// them: wait for one to end.
    Busy,
    /// The recipe cannot run on these tables, or no such summary can be made. Nothing ran.
    Series {
        /// Why.
        why: MaxLen<&'i str, RECIPE_WHY_MAX>,
    },
}
ww_api::api_error!(RecipesError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(RecipesErrorOwned);

// By hand as that of `StepsError`: MaxLen has no Display.
#[cfg(feature = "std")]
impl core::fmt::Display for RecipesErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Data { why } => write!(f, "{why}"),
            Self::Step { step, why } => write!(f, "step {} of the recipe, 0 the first: {why}", step.get()),
            Self::NotKept { why } => write!(f, "the result was not kept: {}", **why),
            Self::Series { why } => f.write_str(why.as_str()),
            _ => f.write_str(self.sentence()),
        }
    }
}

#[cfg(feature = "std")]
impl core::error::Error for RecipesErrorOwned {}

#[cfg(feature = "std")]
impl RecipesErrorOwned {
    /// Its sentence, for one that carries no more than its kind.
    const fn sentence(&self) -> &'static str {
        match self {
            Self::NoRecipe => "no recipe lies there, and the table there was made by none",
            Self::NothingOn => "no step of the recipe is on",
            Self::TooLong => "the recipe is too long: give it shorter settings, or make two of it",
            Self::TooLarge => "the table is larger than a recipe takes",
            Self::UnknownTry => "no such try or run of the caller is kept: start it again",
            Self::Stopped => "the recipe was stopped",
            Self::Busy => "too much runs now: ask again once a job ended",
            _ => "refused, for a reason this program does not know",
        }
    }
}

// spirit-level: allow(dead-pub) the trait that defines the resources; callers take its generated client
/// Recipes of steps on tables.
#[ww_trait(local = "Recipes")]
pub trait RecipesApi {
    /// The recipe kept there, or the one by which the table there was made, as it ran.
    #[effect(read)]
    fn get(at: DataRef<'i>) -> Result<Recipe<'i>, RecipesError<'i>>;

    /// Keeps a recipe at a path under data/. Each step that is on must be in use, with settings that count.
    #[effect(edit)]
    fn put(path: DataPath<'i>, recipe: Recipe<'i>, replace: bool) -> Result<(), RecipesError<'i>>;

    /// Runs a recipe on a table of the project and keeps nothing. It is answered at once unless it lasts or starts a
    /// program, else it runs as a job. With a program that has the network it counts as outbound too.
    #[effect(read)]
    fn try_recipe(new: NewRecipeTry<'i>) -> Result<RecipeAnswer<'i>, RecipesError<'i>>;

    /// Runs a recipe on a table of the project and keeps the result as a new table, in one step of undo. With a program
    /// that has the network it counts as outbound too.
    #[effect(job)]
    fn run(new: NewRecipeRun<'i>) -> Result<JobId, RecipesError<'i>>;

    /// What the try or the run came to that is the job `job`. Only its caller and the person read it.
    #[effect(read)]
    fn tried(job: JobId) -> Result<RecipeAnswer<'i>, RecipesError<'i>>;

    /// How a table came to be that a recipe made: what it read, whether it is stale, and what each step found; `from` is the
    /// `next` of the answer before.
    #[effect(read)]
    fn made(at: DataRef<'i>, from: Option<Index<Item, u32>>) -> Result<RecipeMade<'i>, RecipesError<'i>>;

    /// Runs a recipe on many tables of the project, each by itself, and keeps one table with a row for each: its bands with
    /// their errors, and what failed or is in doubt. One that fails stops no other, and a stop keeps those that are done.
    /// With a program that has the network it counts as outbound too.
    #[effect(job)]
    fn run_each(new: NewRecipeSeries<'i>) -> Result<JobId, RecipesError<'i>>;
}

#[cfg(feature = "local")]
pub use crate::local::{Recipes, RecipesDyn};
