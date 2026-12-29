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

/// Most tables and grids read for the menu of the table a recipe runs on.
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
    let query = || EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: None,
        kind: Some(KindFilter::Datasets),
        text: None,
        sort: EntrySort::Path,
    };
    let (mut tables, mut count, mut after) = (Vec::new(), 0_usize, None);
    loop {
        let page = api.data().list(&api.cx(), query(), after).await?;
        let entries = page.entries.into_inner();
        count += entries.len();
        let is_table = |kind: &EntryKindOwned| matches!(kind, EntryKindOwned::Table { .. });
        tables.extend(entries.into_iter().filter(|entry| is_table(&entry.kind)).map(|entry| entry.path));
        after = page.next;
        if after.is_none() || count >= ENTRIES_MAX {
            break;
        }
    }
    Ok((tables, after.is_some()))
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
