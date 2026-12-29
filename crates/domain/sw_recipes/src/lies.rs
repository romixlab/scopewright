//! What a result takes the place of: the table at its path, and those beside it that came from the same run.

use crate::saved;
use eventfull_store::Store;
use sw_data::seen::{Lying, Mark};
use sw_items::recipe::RecipeResultOwned;
use ww_si::Count;
use ww_si::units::Item;

/// Most entries looked through for tables beside a result. One after them is not replaced: the new table gets another name.
const LOOKED_THROUGH_MAX: Count<Item, u32> = Count::new(1_000);

/// How the table at `path` was made; `None` for one that no recipe made, or where none lies.
pub(crate) fn made_with(store: &Store, path: &str) -> Option<RecipeResultOwned> {
    store.path_value(path).and_then(|there| saved::result_of(store, &there).ok())
}

/// The paths of the tables beside the one at `path` that the same run of a recipe made, which a new result there replaces with
/// it; none where no recipe made that one.
#[must_use]
pub fn beside(store: &Store, path: &str) -> Vec<String> {
    let Some(((folder, _), result)) = path.rsplit_once('/').zip(made_with(store, path)) else {
        return Vec::new();
    };
    let first = format!("{path} ");
    // a space comes before all else in a name, so that these follow the result at once
    let near = store.paths_below(folder, Some(path), LOOKED_THROUGH_MAX).paths.into_iter();
    let near = near.take_while(|near| near.starts_with(&first)).filter(|near| !near[first.len()..].contains('/'));
    near.filter(|near| made_with(store, near).as_ref() == Some(&result)).collect()
}

/// What a result takes the place of, as it lay there at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lies {
    /// The path of each table and what lay there, those of the results first.
    each: Vec<(String, Mark)>,
    all: Mark,
}

impl Lies {
    /// What lies at `path` of `store`, and [beside] it.
    #[must_use]
    pub fn at(store: &Store, path: &str) -> Self {
        Self::all_at(store, vec![path.to_owned()])
    }

    /// What lies at each of `paths` of `store`, and [beside] each.
    #[must_use]
    pub fn all_at(store: &Store, mut paths: Vec<String>) -> Self {
        let beside: Vec<String> = paths.iter().flat_map(|path| beside(store, path)).collect();
        paths.extend(beside);
        let marked = |path: String| {
            let mark = Lying::at(store, &[&path]).mark;
            (path, mark)
        };
        let each: Vec<_> = paths.into_iter().map(marked).collect();
        // last: what changed since one of them was marked makes this another
        let all = Lying::at(store, &each.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>()).mark;
        Self { each, all }
    }

    /// Tells all of them from any other state.
    #[must_use]
    pub const fn mark(&self) -> &Mark {
        &self.all
    }

    /// What lay at `path`; `None` for a path that is none of them.
    pub(crate) fn mark_of(&self, path: &str) -> Option<Mark> {
        self.each.iter().find(|(own, _)| own == path).map(|(_, mark)| *mark)
    }
}
