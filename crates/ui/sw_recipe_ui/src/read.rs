//! What lies at the path of a panel, read through `data.recipes`.

use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{
    Data as _, DataError, EntryKindOwned, EntryQueryOwned, EntrySort, KindFilter, PathError, RecipeMadeOwned, RecipesErrorOwned,
};
use sw_api::sw_items::recipe::RecipeOwned;
use sw_panels::Failed;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// Most entries read for a menu of tables or of recipes.
const ENTRIES_MAX: usize = 2_000;

/// What lies at a path of the project, and the tables a recipe can run on.
pub(crate) struct Read {
    pub(crate) lies: Lies,
    pub(crate) tables: Vec<DataPathOwned>,
    /// There are more tables than were read.
    pub(crate) has_more: bool,
}

/// Reads what lies `at` a path, and names the tables of the project.
pub(crate) async fn read(api: Caller, at: DataRefOwned) -> Result<Read, Failed> {
    let lies = lies(&api, at).await?;
    let (tables, has_more) = tables(&api).await?;
    Ok(Read { lies, tables, has_more })
}

/// The tables of the project, and whether there are more than were read.
pub(crate) async fn tables(api: &Caller) -> Result<(Vec<DataPathOwned>, bool), Failed> {
    listed(api, KindFilter::Datasets, |kind| matches!(kind, EntryKindOwned::Table { .. })).await
}

/// The recipes of the project, and the one a person chose.
pub(crate) struct ReadRecipes {
    pub(crate) all: Vec<DataPathOwned>,
    /// There are more recipes than were read.
    pub(crate) has_more: bool,
    /// The one asked for; `None` where none was, or no recipe lies there.
    pub(crate) recipe: Option<RecipeOwned>,
}

/// Names the recipes of the project and reads the one `at` a path, where one is asked for.
pub(crate) async fn recipes(api: Caller, at: Option<DataPathOwned>) -> Result<ReadRecipes, Failed> {
    let (all, has_more) = listed(&api, KindFilter::Recipes, |kind| matches!(kind, EntryKindOwned::Recipe { .. })).await?;
    let recipe = match at {
        Some(path) => match lies(&api, DataRefOwned { place: DataPlaceOwned::Project, path }).await? {
            Lies::Recipe(recipe) => Some(recipe),
            Lies::Nothing | Lies::Table | Lies::Result(..) => None,
        },
        None => None,
    };
    Ok(ReadRecipes { all, has_more, recipe })
}

/// The entries of the project that `filter` finds and that `is_it` is true for, and whether there are more than were read.
async fn listed(api: &Caller, filter: KindFilter, is_it: fn(&EntryKindOwned) -> bool) -> Result<(Vec<DataPathOwned>, bool), Failed> {
    let query = || EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: None,
        kind: Some(filter),
        text: None,
        sort: EntrySort::Path,
    };
    let (mut found, mut count, mut after) = (Vec::new(), 0_usize, None);
    loop {
        let page = api.data().list(&api.cx(), query(), after).await?;
        let entries = page.entries.into_inner();
        count += entries.len();
        found.extend(entries.into_iter().filter(|entry| is_it(&entry.kind)).map(|entry| entry.path));
        after = page.next;
        if after.is_none() || count >= ENTRIES_MAX {
            break;
        }
    }
    Ok((found, after.is_some()))
}

/// What lies at a path.
pub(crate) enum Lies {
    /// Nothing.
    Nothing,
    /// A table that no recipe made.
    Table,
    /// A recipe.
    Recipe(RecipeOwned),
    /// A table, the recipe that made it as it ran, and all it says of how it came to be.
    Result(RecipeOwned, Box<RecipeMadeOwned>),
}

impl Lies {
    /// The recipe there, or the one that made the table.
    pub(crate) const fn recipe(&self) -> Option<&RecipeOwned> {
        match self {
            Self::Recipe(recipe) | Self::Result(recipe, _) => Some(recipe),
            Self::Nothing | Self::Table => None,
        }
    }
}

/// Reads what lies `at` a path.
pub(crate) async fn lies(api: &Caller, at: DataRefOwned) -> Result<Lies, Failed> {
    let recipe = match api.data().recipes().get(&api.cx(), at.clone()).await {
        Ok(recipe) => recipe,
        Err(CallError::Api(RecipesErrorOwned::NoRecipe)) => return Ok(Lies::Table),
        Err(CallError::Api(RecipesErrorOwned::Data { why: DataError::Path { why: PathError::NothingThere } })) => return Ok(Lies::Nothing),
        Err(error) => return Err(error.into()),
    };
    let mut made = match api.data().recipes().made(&api.cx(), at.clone(), None).await {
        Ok(made) => made,
        Err(CallError::Api(RecipesErrorOwned::NoRecipe)) => return Ok(Lies::Recipe(recipe)),
        Err(error) => return Err(error.into()),
    };
    let mut done = core::mem::take(&mut made.done).into_inner();
    let mut next = made.next.take();
    while let Some(from) = next {
        let page = api.data().recipes().made(&api.cx(), at.clone(), Some(from)).await?;
        done.extend(page.done.into_inner());
        // an answer that does not go on ends the reading
        next = page.next.filter(|next| next.get() > from.get());
    }
    made.done = MaxLen::new(done).map_err(|_too_many| Failed::new("its record names more steps than a recipe has"))?;
    Ok(Lies::Result(recipe, Box::new(made)))
}
