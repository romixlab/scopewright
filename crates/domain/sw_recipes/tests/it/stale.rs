//! Whether a table would come out the same now.

use super::{InUse, RECIPE, RESULT, SAMPLE, by, group, input, keep, put_table, ran, ran_as, recipe, sample, scan_of, step, store, usual};
use eventfull_store::Store;
use std::path::Path;
use std::sync::Arc;
use sw_items::recipe::RecipeTableOwned;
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

#[test]
fn a_result_of_several_tables_names_each_and_is_stale_once_any_is_another() {
    const OTHERS: [&str; 2] = ["data/samples/two", "data/samples/three"];
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    for (scan, path) in [SAMPLE, OTHERS[0], OTHERS[1]].into_iter().enumerate() {
        put_table(&store, path, &scan_of(scan), false);
    }
    let mut combine = step("combine", "");
    let tables = core::iter::once(RecipeTableOwned::OnHand).chain(OTHERS.map(|path| RecipeTableOwned::At(super::len(path))));
    let inputs = tables.map(|table| input(0, table, &[("x", 0), ("y", 1)])).collect();
    combine.inputs = super::MaxLen::new(inputs).expect("three");
    let came = ran(&store, recipe(vec![combine])).expect("three scans make one curve");
    keep(&store, came, RESULT, false).expect("kept");
    let made = sw_recipes::made(&store, RESULT, None).expect("a recipe made it");
    let reads: Vec<&str> = made.reads.iter().map(|read| read.path.0.as_str()).collect();
    assert_eq!(reads, [SAMPLE, OTHERS[0], OTHERS[1]]);
    assert_eq!(stale(&store, RESULT), None);
    for path in [SAMPLE, OTHERS[0], OTHERS[1]] {
        put_table(&store, path, &sample(), true);
        assert_eq!(stale(&store, RESULT), Some(format!("another table lies at {path} now")));
        store.undo().expect("one step");
        assert_eq!(stale(&store, RESULT), None, "{path} is back");
    }
}
