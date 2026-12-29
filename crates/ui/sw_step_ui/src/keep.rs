//! The result of a step kept in the project (DATA-17): the step runs once more as a recipe of one step, so what is kept
//! names every table it read, the module's version, the settings and what was found, as every recipe's result does.

use super::StepMade;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_api::sw_data_api::{NewRecipeRunOwned, RecipeFromOwned};
use sw_api::sw_items::recipe::{RecipeColumnOwned, RecipeInputOwned, RecipeOwned, RecipeStepOwned, RecipeTableOwned};
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// `text` as a field of a command, or that it is too long for one.
fn short<const MAX: usize>(text: &str) -> Result<MaxLen<String, MAX>, String> {
    MaxLen::new(text.to_owned())
        .map_err(|_too_long| format!("\"{}\" is longer than the {MAX} bytes it may have.", sw_panels::shown_name(text)))
}

/// `list` as a field of a command, or that it has too many.
fn few<T, const MAX: usize>(list: Vec<T>) -> Result<MaxLen<Vec<T>, MAX>, String> {
    let count = list.len();
    MaxLen::new(list).map_err(|_too_many| format!("The step takes {count} columns or tables, and a result keeps {MAX} at most."))
}

/// What `input` took of its table, as an input of a recipe that runs on the table at `first`.
fn input_of(input: &super::StepInput, first: &DataRefOwned) -> Result<RecipeInputOwned, String> {
    let columns = input.columns.iter();
    let columns = columns.map(|(name, need)| Ok(RecipeColumnOwned { name: short(name)?, need: Index::new(*need) }));
    let table = if input.table == *first {
        RecipeTableOwned::OnHand
    } else {
        RecipeTableOwned::At(short(&input.table.path.0)?)
    };
    Ok(RecipeInputOwned {
        input: Index::new(input.input),
        table,
        columns: few(columns.collect::<Result<_, String>>()?)?,
    })
}

/// The recipe of the one step that `made` tells of, to run on the table at `first`.
///
/// # Errors
///
/// A name or a setting is too long to keep, in a sentence.
pub(super) fn recipe(made: &StepMade, first: &DataRefOwned) -> Result<RecipeOwned, String> {
    let inputs = made.inputs.iter().map(|input| input_of(input, first)).collect::<Result<_, String>>()?;
    let step = RecipeStepOwned {
        module: short(&made.by.module)?,
        step: short(&made.by.entry)?,
        says_version: short(&made.by.version)?,
        is_on: true,
        settings: short(&made.settings)?,
        inputs: few(inputs)?,
    };
    Ok(RecipeOwned { note: MaxLen::default(), steps: few(vec![step])? })
}

/// The run that keeps the result of `recipe` on `table` at `path`; `replace` takes the place of what lies there.
pub(super) fn run_of(recipe: RecipeOwned, table: DataRefOwned, (path, replace): (DataPathOwned, bool)) -> NewRecipeRunOwned {
    NewRecipeRunOwned {
        recipe: RecipeFromOwned::Given(recipe),
        table,
        path,
        replace,
        note: MaxLen::default(),
    }
}
