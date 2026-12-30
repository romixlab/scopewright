//! What goes from step to step, and what comes of it.

use super::{RESULT, SAMPLE, SPIKE_ROW, group, input, keep, names, numbers, put_table, ran, recipe, sample, step, store, usual};
use eventfull_dataset::{TableSource as _, Values};
use std::sync::Arc;
use sw_data_api::{RecipesErrorOwned, StepsErrorOwned};
use sw_items::recipe::{RecipeAboutOwned, RecipeTableOwned};
use sw_modules::{InUse, Stopping};
use sw_recipes::Ready;

#[test]
fn each_step_runs_on_what_the_one_before_made() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let before = numbers(&store, SAMPLE, "y");

    let came = ran(&store, usual()).expect("it runs");
    assert_eq!(keep(&store, came, RESULT, false).expect("kept"), [RESULT]);

    let has = names(&store, RESULT);
    assert_eq!(has[..2], ["x", "y"], "the columns keep their places and names: {has:?}");
    assert!(has.iter().any(|name| name == "y fit"), "{has:?}");
    let after = numbers(&store, RESULT, "y");
    assert_eq!(after.len(), before.len());
    assert!(
        before[SPIKE_ROW] > 500.0 && after[SPIKE_ROW].abs() < 5.0,
        "no spike, on no baseline: {}",
        after[SPIKE_ROW]
    );
    assert_eq!(numbers(&store, SAMPLE, "y"), before, "the table it ran on is as it was");

    let made = sw_recipes::made(&store, RESULT, None).expect("a recipe made it");
    let steps: Vec<u16> = made.done.iter().map(|done| done.step.get()).collect();
    assert_eq!((steps.as_slice(), made.next), ([0, 1, 2].as_slice(), None));
    let fit = &made.done[2];
    assert_eq!(fit.bands.len(), 1, "{fit:?}");
    assert!((fit.bands[0].place.value - super::BAND).abs() < 0.5, "{:?}", fit.bands[0]);
    assert_eq!((fit.bands[0].says_across.as_str(), fit.bands[0].says_of.as_str()), ("x", "y"));
    assert!(made.done.iter().all(|done| !done.says_version.is_empty() && !done.says_settings.is_empty()));
}

/// The table that a step after them gets is the one they leave on hand, never a list that a step made beside it.
#[test]
fn the_table_on_hand_after_the_steps_is_what_the_next_one_gets() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let ready = Ready::new(&InUse::own(), recipe(vec![step("spikes", "")]), None).expect("in use");
    let going: Stopping = Arc::new(|| false);
    let on_hand = ready.on_hand(&store, SAMPLE, &going).expect("it runs");
    let at = on_hand.columns().find("y").expect("the column keeps its name");
    let Ok(Values::Numbers(after)) = on_hand.cells(at) else {
        panic!("y has numbers")
    };
    assert_eq!(after.len(), 200);
    assert!(after[SPIKE_ROW].abs() < 100.0, "no spike: {}", after[SPIKE_ROW]);

    let stopped: Stopping = Arc::new(|| true);
    assert_eq!(ready.on_hand(&store, SAMPLE, &stopped).expect_err("told to stop"), RecipesErrorOwned::Stopped);
    let fault = step("spikes", &group("spikes", r#"{"width": "1 row"}"#));
    let gone = Ready::new(&InUse::own(), recipe(vec![fault]), None).expect("in use");
    assert!(gone.on_hand(&store, "data/samples/none", &going).is_err(), "no such table");
}

#[test]
fn a_step_that_is_off_does_not_run() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let mut steps = usual();
    steps.steps.iter_mut().skip(1).for_each(|step| step.is_on = false);
    let came = ran(&store, steps.clone()).expect("it runs");
    keep(&store, came, RESULT, false).expect("kept");
    let made = sw_recipes::made(&store, RESULT, None).expect("a recipe made it");
    assert_eq!(made.done.len(), 1);
    assert_eq!(sw_recipes::get(&store, RESULT).expect("the recipe as it ran"), steps);

    steps.steps.iter_mut().for_each(|step| step.is_on = false);
    assert_eq!(ran(&store, steps).expect_err("nothing runs"), RecipesErrorOwned::NothingOn);
}

/// The step that reads a curve elsewhere has rows of its own, and tells row for row what it lost of the old ones.
#[test]
fn a_table_with_other_rows_takes_the_place_of_the_one_on_hand() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let resample = step("resample", &group("resample", r#"{"step": 5.0}"#));
    let came = ran(&store, recipe(vec![step("spikes", ""), resample, step("smooth", "")])).expect("it runs");
    let paths = keep(&store, came, RESULT, false).expect("kept");
    assert_eq!(paths, [RESULT.to_owned(), format!("{RESULT} Lost between the places")]);
    assert!(numbers(&store, RESULT, "x").len() < 50, "the new rows");
    let old = names(&store, &paths[1]);
    assert_eq!(old[..2], ["x", "y"], "what was lost stands beside the rows it was lost from: {old:?}");
    assert_eq!(numbers(&store, &paths[1], "x").len(), 200);

    let made = sw_recipes::made(&store, RESULT, None).expect("a recipe made it");
    let told = |at: usize| made.done[at].notes.iter().any(|note| note.says_text.contains("these columns are left out"));
    assert!(told(1), "the column of the spikes is gone, and it says so: {:?}", made.done[1].notes);
    assert!(!told(2));
    store.undo().expect("one step");
    assert!(paths.iter().all(|path| store.path_value(path).is_none()), "undone together");
}

/// A step that works on bands gets them from the fit before it, and the curves of the fit are kept.
#[test]
fn the_bands_of_a_fit_take_the_place_of_the_curve_where_they_come_as_a_table() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let mut steps = usual();
    let fit = step("fit", &group("fit", r#"{"bands_table": true}"#));
    steps
        .steps
        .iter_mut()
        .filter(|step| step.step.as_str() == "fit")
        .for_each(|step| *step = fit.clone());
    let came = ran(&store, steps).expect("it runs");
    let paths = keep(&store, came, RESULT, false).expect("kept");
    assert_eq!(paths, [RESULT.to_owned(), format!("{RESULT} Fit")]);
    let has = names(&store, RESULT);
    assert_eq!(has[..3], ["x", "Place error", "Width"], "the place has the name of the axis: {has:?}");
    let places = numbers(&store, RESULT, "x");
    assert!(places.len() == 1 && (places[0] - super::BAND).abs() < 0.5, "{places:?}");
    assert_eq!(numbers(&store, &paths[1], "y fit").len(), 200);
}

#[test]
fn a_step_takes_the_places_of_another_table() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    put_table(&store, "data/samples/two", &sample(), false);
    let mut resample = step("resample", "");
    let other = RecipeTableOwned::At(super::len("data/samples/two"));
    resample.inputs = super::MaxLen::new(vec![
        input(1, other, &[("x", 0)]),
        input(0, RecipeTableOwned::OnHand, &[("y", 1), ("x", 0)]),
    ])
    .expect("two");
    let came = ran(&store, recipe(vec![resample])).expect("inputs and columns in any order");
    keep(&store, came, RESULT, false).expect("kept");
    let made = sw_recipes::made(&store, RESULT, None).expect("a recipe made it");
    let reads: Vec<&str> = made.reads.iter().map(|read| read.path.0.as_str()).collect();
    assert_eq!(reads, [SAMPLE, "data/samples/two"]);
}

#[test]
fn a_recipe_ends_at_the_step_that_fails() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let mut fit = step("fit", "");
    fit.inputs = super::MaxLen::new(vec![input(0, RecipeTableOwned::OnHand, &[("x", 0), ("z", 1)])]).expect("one");
    let mut off = step("no-such-step", "");
    off.is_on = false;
    let error = ran(&store, recipe(vec![off, step("spikes", ""), fit])).expect_err("no column z");
    let RecipesErrorOwned::Step { step: at, why: StepsErrorOwned::Table { table, why } } = &error else {
        panic!("{error:?}")
    };
    assert_eq!((at.get(), table.get()), (2, 0), "its place in the recipe, with the step that is off");
    assert!(why.contains('z'), "{}", **why);

    let error = ran(&store, recipe(vec![step("spikes", &group("spikes", r#"{"width": "99 row"}"#))])).expect_err("out of range");
    assert!(matches!(error, RecipesErrorOwned::Step { .. }), "{error:?}");
    let error = ran(&store, recipe(vec![step("no-such-step", "")])).expect_err("not in use");
    assert!(matches!(error, RecipesErrorOwned::Step { why: StepsErrorOwned::NoSuchStep, .. }), "{error:?}");
}

/// What a figure or a note is about is told by a name, not by a place in a request that nobody sees.
#[test]
fn findings_name_the_columns_they_are_about() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put_table(&store, SAMPLE, &sample(), false);
    let tried = ran(&store, usual()).expect("it runs").tried(3).expect("its tables are read");
    let figures = tried.done.iter().flat_map(|done| done.figures.iter());
    assert!(figures.clone().count() > 0);
    for figure in figures {
        assert!(
            !matches!(&figure.about, RecipeAboutOwned::Column { says_name } if says_name.is_empty()),
            "{figure:?}"
        );
    }
    assert_eq!(tried.tables.len(), 1);
    assert_eq!((tried.tables[0].rows.len(), tried.tables[0].rows_left_out.get()), (3, 197));
    assert_eq!(tried.tables[0].columns[1].says_unit.as_str(), "V");
    assert!(store.path_value(RESULT).is_none(), "a try keeps nothing");
}
