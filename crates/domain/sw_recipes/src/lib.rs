//! Recipes of steps on tables (DATA-20).
//!
//! - [put] and [get]: a recipe at a path of the project, a value beside its tables.
//! - [Ready]: a recipe checked against the modules in use, before anything starts for it.
//! - [Ready::run]: its steps one after the other on a table in memory; [Ran] is what they came to.
//! - [Ready::on_hand]: the table that a step after them gets, to draw on it.
//! - [Ran::keep]: the result as new tables, listed together. Each holds in the record of its run what it was made by.
//! - [NewSeries]: a recipe on many tables, each by itself, and one table with a row for each of them.
//! - [Lies]: the tables a result takes the place of, as they lay there when that was let.
//! - [made] and [stale]: how a table came to be, and whether it would come out the same now; [result] is all that is kept of it.
//! - [Lack] and [add_lack]: a module that is gone or another one, without which a result cannot be made again.
//!
//! Nothing here allows a module or asks a person: that is done before.

mod again;
mod found;
mod hand;
mod keep;
mod lies;
mod made;
mod ready;
mod run;
mod saved;
mod series;

pub use again::{Lack, add_lack, cannot_be_made_again};
pub use keep::{NewResult, stored};
pub use lies::{Lies, beside};
pub use made::{made, stale};
pub use ready::Ready;
pub use run::{Ran, Runs};
pub use saved::{get, is_recipe, put, recipe_of, result};
pub use series::{NewSeries, SeriesKept, SeriesRuns, series_paths};

use sw_data_api::{DataError, RecipesErrorOwned};

/// A refusal of the project's data as a command on recipes answers it.
const fn data(why: DataError) -> RecipesErrorOwned {
    RecipesErrorOwned::Data { why }
}
