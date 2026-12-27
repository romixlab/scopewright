//! Whether a table would come out the same now.

use super::{InUse, RECIPE, RESULT, SAMPLE, by, group, keep, put_table, ran_as, sample, step, store, usual};
use eventfull_store::Store;
use std::path::Path;
use std::sync::Arc;
use sw_recipes::{put, stale};

/// A project with a sample, the recipe at [RECIPE] and its result.
fn with_result(root: &Path) -> Arc<Store> {
    let store = store(root);
    put_table(&store, SAMPLE, &sample(), false);
    put(&store, (RECIPE, false, None), &usual(), &InUse::own(), by()).expect("kept");
    run(&store, SAMPLE, RESULT, false);
    store
}

fn run(store: &Arc<Store>, table: &str, path: &str, replace: bool) {
    let recipe = sw_recipes::get(store, RECIPE).expect("kept");
    let came = ran_as(store, recipe, Some(RECIPE), table).expect("it runs");
    keep(store, came, path, replace).expect("kept");
}

#[test]
fn a_result_is_stale_once_its_table_is_another() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    assert_eq!((stale(&store, RESULT), stale(&store, SAMPLE)), (None, None));
    put_table(&store, SAMPLE, &sample(), true);
    let why = stale(&store, RESULT).expect("another table");
    assert_eq!(why, format!("another table lies at {SAMPLE} now"));
    let made = sw_recipes::made(&store, RESULT, None).expect("a recipe made it");
    assert_eq!(made.stale.as_ref().map(|why| why.as_str()), Some(why.as_str()));
    store.undo().expect("one step");
    assert_eq!(stale(&store, RESULT), None, "the table is back");
    put_table(&store, SAMPLE, &sample(), true);
    run(&store, SAMPLE, RESULT, true);
    assert_eq!(stale(&store, RESULT), None, "run again");
}

#[test]
fn a_result_is_stale_once_its_recipe_does_another_thing() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    let change = |recipe: &_| put(&store, (RECIPE, true, None), recipe, &InUse::own(), by()).expect("changed");
    let mut recipe = usual();
    recipe.note = super::len("another note");
    let mut off = step("smooth", "");
    off.is_on = false;
    recipe.steps = super::MaxLen::new(recipe.steps.iter().cloned().chain([off]).collect()).expect("few");
    change(&recipe);
    assert_eq!(stale(&store, RESULT), None, "the same steps run");
    recipe.steps[0].settings = super::len(&group("spikes", r#"{"width": "1 row"}"#));
    change(&recipe);
    assert_eq!(stale(&store, RESULT), Some(format!("the recipe {RECIPE} was changed")));
}

#[test]
fn a_result_of_a_stale_table_is_stale() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    run(&store, RESULT, "data/fits/again", false);
    assert_eq!(stale(&store, "data/fits/again"), None);
    put_table(&store, SAMPLE, &sample(), true);
    let why = stale(&store, "data/fits/again").expect("its table is stale");
    assert!(why.contains(RESULT) && why.contains(SAMPLE), "{why}");
}
