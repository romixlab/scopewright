//! Whether a table can be made again with the modules in use.

use super::{InUse, RESULT, SAMPLE, keep, put_table, ran_as, sample, store, usual};
use eventfull_store::Store;
use std::path::Path;
use std::sync::Arc;
use sw_recipes::{Lack, add_lack, cannot_be_made_again};
use ww_api::prelude::MaxLen;

/// A project with a sample and what the usual steps made of it.
fn with_result(root: &Path) -> Arc<Store> {
    let store = store(root);
    put_table(&store, SAMPLE, &sample(), false);
    let came = ran_as(&store, usual(), None, SAMPLE).expect("it runs");
    keep(&store, came, RESULT, false).expect("kept");
    store
}

/// The app's own steps as those of a program of the version `version`.
fn program(version: &str) -> InUse {
    let mut modules = InUse::own();
    modules.steps[0].is_program = true;
    version.clone_into(&mut modules.steps[0].version);
    modules
}

#[test]
fn a_result_without_its_module_stays_and_says_that_it_cannot_be_made_again() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    assert_eq!(cannot_be_made_again(&store, &InUse::own(), RESULT), None);
    let mut gone = InUse::own();
    gone.steps.clear();
    let why = cannot_be_made_again(&store, &gone, RESULT).expect("its module is gone");
    assert!(why.contains("cannot be made again") && why.contains("step 1, 1 the first, is not in use"), "{why}");
    assert_eq!(cannot_be_made_again(&store, &gone, SAMPLE), None, "no recipe made it");
    let made = sw_recipes::made(&store, RESULT, None).expect("all of it is still told");
    assert_eq!(made.done.len(), 3);
    assert!(eventfull_dataset::open(&store, RESULT).is_ok(), "and it still reads");
}

#[test]
fn a_program_of_another_version_is_told_and_another_version_of_the_app_is_not() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    let why = cannot_be_made_again(&store, &program("999.0.0"), RESULT).expect("another version");
    assert!(why.contains("step 1, 1 the first, is of another version"), "{why}");
    assert!(
        !why.contains("999.0.0") && !why.contains(sw_steps::MODULE),
        "what a module says is not told as the app's own: {why}"
    );
    let mut newer = program("999.0.0");
    newer.steps[0].is_program = false;
    assert_eq!(cannot_be_made_again(&store, &newer, RESULT), None);
}

#[test]
fn a_step_that_is_gone_is_told_before_one_of_another_version() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    let mut modules = program("999.0.0");
    modules.steps[0].offers.retain(|step| step.id != "fit");
    let why = cannot_be_made_again(&store, &modules, RESULT).expect("a step is gone");
    assert!(why.contains("step 3, 1 the first, has no such step now"), "{why}");
    let step = &usual().steps[0];
    let lack = Lack::of(&modules.steps, step, "1.0.0").expect("another version");
    assert!(!lack.is_gone());
    assert_eq!(Lack::of(&modules.steps, step, ""), None, "nobody noted a version");
}

#[test]
fn what_is_stale_already_says_both() {
    let root = tempfile::tempdir().expect("scratch");
    let store = with_result(root.path());
    let mut gone = InUse::own();
    gone.steps.clear();
    let mut stale: Option<MaxLen<String, 1000>> = Some(MaxLen::new("another table lies there now".to_owned()).expect("short"));
    add_lack(&mut stale, &store, &gone, RESULT);
    let stale = stale.expect("both");
    assert!(
        stale.contains("cannot be made again") && stale.contains("another table lies there now"),
        "{}",
        stale.as_str()
    );
}
