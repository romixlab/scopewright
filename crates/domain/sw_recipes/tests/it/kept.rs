//! Recipes and their results at paths of a project.

use super::{InUse, RECIPE, RESULT, SAMPLE, by, group, keep, put_table, ran, ran_as, recipe, sample, step, store, usual};
use sw_data_api::{DataError, PathError, RecipesErrorOwned, StepsErrorOwned};
use sw_recipes::{get, put};

const TAKEN: RecipesErrorOwned = RecipesErrorOwned::Data { why: DataError::Path { why: PathError::Taken } };

#[test]
fn a_recipe_is_kept_changed_and_undone() {
    let root = tempfile::tempdir().expect("scratch");
    let (first, second) = (usual(), recipe(vec![step("baseline", &group("baseline", r#"{"degree": 3}"#))]));
    {
        let store = store(root.path());
        put(&store, (RECIPE, false, None), &first, &InUse::own(), by()).expect("kept");
        assert_eq!(put(&store, (RECIPE, false, None), &second, &InUse::own(), by()).expect_err("in use"), TAKEN);
        put(&store, (RECIPE, true, None), &second, &InUse::own(), by()).expect("changed");
    }
    let store = store(root.path());
    assert_eq!(get(&store, RECIPE).expect("it opens again"), second);
    store.undo().expect("one step");
    assert_eq!(get(&store, RECIPE).expect("the one before"), first);
    store.undo().expect("one step");
    let none = RecipesErrorOwned::Data { why: DataError::Path { why: PathError::NothingThere } };
    assert_eq!(get(&store, RECIPE).expect_err("none"), none);
}

#[test]
fn only_a_recipe_that_can_run_is_kept() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let put = |recipe: &_| put(&store, (RECIPE, false, None), recipe, &InUse::own(), by());
    let mut gone = step("no-such-step", "");
    let why = put(&recipe(vec![step("spikes", ""), gone.clone()])).expect_err("not in use");
    assert!(matches!(why, RecipesErrorOwned::Step { step, why: StepsErrorOwned::NoSuchStep } if step.get() == 1));
    let wrong = step("spikes", &group("spikes", r#"{"no_such_field": 1}"#));
    assert!(matches!(put(&recipe(vec![wrong])).expect_err("no such field"), RecipesErrorOwned::Step { .. }));

    // a step of a module that is gone can stay in a recipe, switched off
    gone.is_on = false;
    put(&recipe(vec![step("spikes", ""), gone])).expect("kept");
}

#[test]
fn a_recipe_is_no_table_and_a_table_no_recipe() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    put(&store, (RECIPE, false, None), &usual(), &InUse::own(), by()).expect("kept");
    assert_eq!(get(&store, SAMPLE).expect_err("imported"), RecipesErrorOwned::NoRecipe);
    assert_eq!(sw_recipes::made(&store, SAMPLE, None).expect_err("imported"), RecipesErrorOwned::NoRecipe);
    assert_eq!(sw_recipes::made(&store, RECIPE, None).expect_err("a recipe"), RecipesErrorOwned::NoRecipe);
    let why = ran_as(&store, usual(), None, RECIPE).expect_err("a recipe has no rows");
    assert!(matches!(why, RecipesErrorOwned::Data { why: DataError::Table { .. } }), "{why:?}");
}

#[test]
fn a_result_takes_no_place_it_should_not() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let resampled = || recipe(vec![step("resample", &group("resample", r#"{"step": 5.0}"#))]);
    let came = || ran(&store, resampled()).expect("it runs");
    assert_eq!(keep(&store, came(), SAMPLE, true).expect_err("the table it ran on"), TAKEN);

    let beside = format!("{RESULT} Lost between the places");
    put_table(&store, &beside, &sample(), false);
    let numbered = format!("{beside} 2");
    assert_eq!(
        keep(&store, came(), RESULT, false).expect("kept"),
        [RESULT, &numbered],
        "what a person put in stays"
    );
    assert_eq!(keep(&store, came(), RESULT, false).expect_err("in use"), TAKEN);
    assert_eq!(
        keep(&store, came(), RESULT, true).expect("run again"),
        [RESULT, &numbered],
        "its own table is replaced"
    );
}

#[test]
fn a_run_that_stops_lists_nothing() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let new = sw_recipes::NewResult {
        path: RESULT.into(),
        replace: false,
        seen: None,
        note: String::new(),
        maker: super::maker(),
    };
    let came = ran(&store, usual()).expect("it runs");
    let stopped = came.keep(&store, new, &|| None, &mut || core::ops::ControlFlow::Break(()));
    assert_eq!(stopped.expect_err("stopped"), RecipesErrorOwned::Stopped);
    assert!(store.path_value(RESULT).is_none());
}

/// A further table takes the place of its older self alone, not of what a person puts there while the result is written.
#[test]
fn what_comes_beside_a_result_as_it_is_written_stays() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let resampled = || recipe(vec![step("resample", &group("resample", r#"{"step": 5.0}"#))]);
    let came = || ran(&store, resampled()).expect("it runs");
    let kept = keep(&store, came(), RESULT, false).expect("kept");
    let (result, beside) = (store.path_value(RESULT), kept[1].clone());
    let new = sw_recipes::NewResult {
        path: RESULT.into(),
        replace: true,
        seen: None,
        note: String::new(),
        maker: super::maker(),
    };
    let (theirs, at) = (store.clone(), beside.clone());
    let puts = move || {
        put_table(&theirs, &at, &sample(), true);
        None
    };
    let refused = came().keep(&store, new, &puts, &mut || core::ops::ControlFlow::Continue(()));
    let changed = DataError::Path { why: PathError::Changed };
    assert_eq!(refused.expect_err("another table lies there"), RecipesErrorOwned::Data { why: changed });
    assert_eq!(store.path_value(RESULT), result, "nothing is listed");
    assert_eq!(super::names(&store, &beside), ["x", "y"], "what a person put in stays");
}

/// A table of the same run that lay elsewhere when the replacing was let is no part of that.
#[test]
fn a_table_that_was_not_shown_is_not_replaced() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let resampled = || recipe(vec![step("resample", &group("resample", r#"{"step": 5.0}"#))]);
    let came = || ran(&store, resampled()).expect("it runs");
    let kept = keep(&store, came(), RESULT, false).expect("kept");
    assert_eq!(sw_recipes::beside(&store, RESULT), [kept[1].clone()]);
    let value = store.path_value(&kept[1]).expect("there");
    sw_data::edit::remove(&store, by(), [kept[1].as_str()], None).expect("removed");
    let shown = sw_recipes::Lies::at(&store, RESULT);
    let back = eventfull_core::PutPathOwned { path: kept[1].clone(), value: value.clone(), moved_from: None };
    store.edit_paths_as(by(), vec![eventfull_core::PathEditOwned::Put(back)]).expect("put back");
    let new = sw_recipes::NewResult {
        path: RESULT.into(),
        replace: true,
        seen: Some(shown),
        note: String::new(),
        maker: super::maker(),
    };
    let paths = came().keep(&store, new, &|| None, &mut || core::ops::ControlFlow::Continue(())).expect("kept");
    assert_eq!(paths[1].path, format!("{} 2", kept[1]));
    assert_eq!(store.path_value(&kept[1]), Some(value), "it stays");
}
