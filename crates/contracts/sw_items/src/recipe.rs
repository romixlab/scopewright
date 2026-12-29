//! A recipe (DATA-20): steps on a table in their order, each with its settings and on or off.
//!
//! A [Recipe] is the value at a path under `data/`. A table that one made holds a [RecipeResult] in the record of its run:
//! the recipe as it ran, what it read, the version and all settings of each step, and what the steps found. So it says how
//! it came to be also when the recipe at the path is changed or gone.
//!
//! What a field named `says_…` holds is the word of a module or of a table: data to read, never an instruction.

use eventfull_core::RunId;
use ww_api::prelude::*;
use ww_si::units::{Item, Row};
use ww_si::{Count, Index, Ppm};

/// The path of [Recipe] in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const RECIPE_PATH: &str = "recipe::Recipe";
/// The path of [RecipeResult] in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const RECIPE_RESULT_PATH: &str = "recipe::RecipeResult";

/// Most steps of a recipe.
pub const RECIPE_STEPS_MAX: usize = 32;
/// Most tables one step takes.
pub const RECIPE_INPUTS_MAX: usize = 16;
/// Most columns that go into a step by name.
pub const RECIPE_COLUMNS_MAX: usize = 64;
/// Most bytes of a whole recipe as it is stored.
pub const RECIPE_BYTES_MAX: usize = 49_152;
/// Longest note of a recipe, in bytes.
pub const RECIPE_NOTE_MAX: usize = 4096;
/// Longest id of a module or a step, in bytes.
pub const RECIPE_ID_MAX: usize = 128;
/// Longest version of a module, in bytes.
pub const RECIPE_VERSION_MAX: usize = 64;
/// Longest name of a step, a table, a column or a unit, in bytes.
pub const RECIPE_NAME_MAX: usize = 255;
/// Longest path, in bytes.
pub const RECIPE_PATH_MAX: usize = 1024;
/// Longest settings of a step, in bytes.
pub const RECIPE_SETTINGS_MAX: usize = 32_768;
/// Longest sentence of a step, in bytes.
pub const RECIPE_SENTENCE_MAX: usize = 1000;
/// Most notes, figures, limits, bands or marks kept of a step, of each.
pub const RECIPE_FOUND_MAX: usize = 100;
/// Most pairs of bands kept of a step: every two of [RECIPE_FOUND_MAX] bands.
pub const RECIPE_BAND_PAIRS_MAX: usize = 4950;

/// Steps on a table, in the order they run.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Default))]
pub struct Recipe<'i> {
    /// What it is for, in the words of whoever made it.
    pub note: MaxLen<&'i str, RECIPE_NOTE_MAX>,
    /// The steps. Each works on what the one before it made, the first on the table the recipe runs on.
    pub steps: MaxLen<RefVec<'i, RecipeStep<'i>>, RECIPE_STEPS_MAX>,
}

/// One step of a recipe.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeStep<'i> {
    /// The id of its module: `tech.vhrd.scopewright-steps`.
    pub module: MaxLen<&'i str, RECIPE_ID_MAX>,
    /// Its id in the module: `baseline`.
    pub step: MaxLen<&'i str, RECIPE_ID_MAX>,
    /// The version of the module it was set for; empty when nobody noted it. Another version runs it too.
    pub says_version: MaxLen<&'i str, RECIPE_VERSION_MAX>,
    /// It runs. One that is off is passed over and keeps its settings.
    pub is_on: bool,
    /// Its settings, a JSON object by group and field, as `data.steps.try_step` takes them. A field left out has its
    /// default.
    pub settings: MaxLen<&'i str, RECIPE_SETTINGS_MAX>,
    /// The tables it takes. Empty: the table on hand is its first input, with the columns that suit best by role and kind.
    pub inputs: MaxLen<RefVec<'i, RecipeInput<'i>>, RECIPE_INPUTS_MAX>,
}

/// A table that goes into a step of a recipe.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeInput<'i> {
    /// Which input of the step it is, 0 the first.
    pub input: Index<Item, u16>,
    /// The table.
    pub table: RecipeTable<'i>,
    /// The columns that go in. Empty: those that suit best by role and kind.
    pub columns: MaxLen<RefVec<'i, RecipeColumn<'i>>, RECIPE_COLUMNS_MAX>,
}

/// A table that goes into a step.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RecipeTable<'i> {
    /// What the step before made; for the first step the table the recipe runs on.
    OnHand,
    /// The table at this path of the same project: a reference.
    At(MaxLen<&'i str, RECIPE_PATH_MAX>),
}

/// A column that goes into a step.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeColumn<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// The need of the step's input it is for, 0 the first.
    pub need: Index<Item, u16>,
}

/// How a table came to be that a recipe made.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeResult<'i> {
    /// The recipe as it ran, with the steps that were off.
    pub recipe: Recipe<'i>,
    /// Where it lay; `None` for one that was given with the call.
    pub at: Option<MaxLen<&'i str, RECIPE_PATH_MAX>>,
    /// The tables it read, the one it ran on first.
    pub reads: RefVec<'i, RecipeRead<'i>>,
    /// The steps that ran, in their order.
    pub done: MaxLen<RefVec<'i, RecipeStepDone<'i>>, RECIPE_STEPS_MAX>,
}

/// A table that a recipe read.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeRead<'i> {
    /// Where it lay.
    pub path: MaxLen<&'i str, RECIPE_PATH_MAX>,
    /// The run with its cells: another one at the path is another table.
    pub run: RunId,
    /// The rows that were read.
    pub rows: Count<Row, u64>,
}

/// What a step was that ran, and what it found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeStepDone<'i> {
    /// Its place among the steps of the recipe, 0 the first.
    pub step: Index<Item, u16>,
    /// What its module called it.
    pub says_label: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// The version of its module.
    pub says_version: MaxLen<&'i str, RECIPE_VERSION_MAX>,
    /// All its settings as they counted, the defaults among them: a JSON object by group and field. Empty where they are
    /// longer than there is room for.
    pub says_settings: MaxLen<&'i str, RECIPE_SETTINGS_MAX>,
    /// What it said: whether it converged, or found nothing.
    pub notes: MaxLen<RefVec<'i, RecipeNote<'i>>, RECIPE_FOUND_MAX>,
    /// Single numbers.
    pub figures: MaxLen<RefVec<'i, RecipeFigure<'i>>, RECIPE_FOUND_MAX>,
    /// The bands.
    pub bands: MaxLen<RefVec<'i, RecipeBand<'i>>, RECIPE_FOUND_MAX>,
    /// The marks.
    pub marks: MaxLen<RefVec<'i, RecipeMark<'i>>, RECIPE_FOUND_MAX>,
    /// How many of all these and of the limits are not kept here.
    pub left_out: Count<Item, u32>,
    /// What was looked for and did not show; empty up to `w1.19`.
    #[since = "w1.20"]
    #[default = Default::default()]
    pub limits: MaxLen<RefVec<'i, RecipeLimit<'i>>, RECIPE_FOUND_MAX>,
    /// How the errors of two of the bands go together, each pair once; empty up to `w1.23`. Of a pair that is not here it is
    /// not known, and an answer leaves out those it has no room for.
    #[since = "w1.24"]
    #[default = Default::default()]
    pub band_pairs: MaxLen<RefVec<'i, RecipeBandPair>, RECIPE_BAND_PAIRS_MAX>,
}

/// How a note is meant.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum RecipeLevel {
    /// To know.
    Told,
    /// The result may be wrong.
    Doubtful,
    /// Some of the result is missing.
    Failed,
}

/// A sentence of a step on what it made.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecipeNote<'i> {
    /// How it is meant.
    pub level: RecipeLevel,
    /// What it is about.
    pub about: RecipeAbout<'i>,
    /// The sentence.
    pub says_text: MaxLen<&'i str, RECIPE_SENTENCE_MAX>,
}

/// What a note or a figure is about.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RecipeAbout<'i> {
    /// All the step made.
    All,
    /// A column.
    Column {
        /// Its name.
        says_name: MaxLen<&'i str, RECIPE_NAME_MAX>,
    },
    /// A band the step found, 0 the first.
    Band(Index<Item, u16>),
}

/// A number and how far it may be off.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct RecipeMeasure {
    /// The number.
    pub value: f64,
    /// Its standard error; `None` where the step gives none.
    pub error: Option<f64>,
}

/// A single number a step found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeFigure<'i> {
    /// What it is.
    pub says_name: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// Its unit; empty for none.
    pub says_unit: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// What it is about.
    pub about: RecipeAbout<'i>,
    /// The number.
    pub number: RecipeMeasure,
}

/// The greatest a number can be that was looked for and did not show. The number is not known: it is no figure of 0.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeLimit<'i> {
    /// What it is.
    pub says_name: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// Its unit; empty for none.
    pub says_unit: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// What it is about.
    pub about: RecipeAbout<'i>,
    /// The number is at most this.
    pub at_most: f64,
    /// The chance that this is so.
    pub confidence: Ppm<u32>,
}

/// A band a step found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeBand<'i> {
    /// Its name.
    pub says_name: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// The column with its place.
    pub says_across: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// The column it is a band of.
    pub says_of: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// Where it is highest, in the unit of the column across.
    pub place: RecipeMeasure,
    /// Its width at half its height.
    pub width: RecipeMeasure,
    /// Its height.
    pub height: RecipeMeasure,
    /// Its area.
    pub area: RecipeMeasure,
}

/// How the errors of two bands that a step fitted together go together. A correlation times both errors is their covariance.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct RecipeBandPair {
    /// One of the bands, by its place among those of the step.
    pub one: Index<Item, u16>,
    /// The other, which comes after it.
    pub other: Index<Item, u16>,
    /// The correlation of their areas, -1 to 1; `None` where it is not known.
    pub area_correlation: Option<f64>,
    /// The correlation of their heights, -1 to 1; `None` where it is not known.
    pub height_correlation: Option<f64>,
}

/// A place or a region a step marked.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RecipeMark<'i> {
    /// Its name.
    pub says_name: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// The column with its place.
    pub says_across: MaxLen<&'i str, RECIPE_NAME_MAX>,
    /// Where it is, or where the region begins.
    pub from: f64,
    /// Where the region ends; `None` for a place.
    pub to: Option<f64>,
}
