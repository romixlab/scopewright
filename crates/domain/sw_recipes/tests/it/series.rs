//! A recipe on many tables of a project, with one summary of them.

use super::{BAND, InUse, RECIPE, by, group, len, maker, names, numbers, put_table, recipe, sample, step, store, stored, usual};
use core::sync::atomic::{AtomicU32, Ordering};
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, Role, TableSource as _, Values, scan};
use eventfull_store::Store;
use std::path::Path;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data_api::{RecipeBandAskedOwned, RecipeMatchingOwned, RecipeSeriesKeptOwned, RecipeSeriesWentOwned, RecipesErrorOwned};
use sw_items::recipe::RecipeOwned;
use sw_modules::{StartedBy, Stopping};
use sw_recipes::{Lies, NewSeries, Ready, SeriesRuns, put, series_paths, stale};
use sw_step_tries::{Caller, Done, Memory};
use ww_api::prelude::MaxLen;
use ww_si::Count;

const TABLES: [&str; 3] = ["data/series/a", "data/series/b", "data/series/c"];
const SUMMARY: &str = "data/series/all";
const EACH: &str = "data/each";
/// The place of the second band of [overlapping].
const BESIDE: f64 = BAND + 16.0;

/// A curve with one band at `place`.
fn curve(place: f64) -> HeldTable {
    spiked(place, &[])
}

/// [curve] with a spike at each of the rows `spikes`.
fn spiked(place: f64, spikes: &[usize]) -> HeldTable {
    let across: Vec<f64> = (0..200).map(f64::from).collect();
    let noise = [0.02, -0.01, 0.0, 0.01, -0.02].into_iter().cycle();
    let mut values: Vec<f64> = across
        .iter()
        .zip(noise)
        .map(|(x, noise)| 10.0 + 40.0 / (1.0 + ((x - place) / 4.0).powi(2)) + noise)
        .collect();
    for row in spikes {
        values[*row] += 500.0;
    }
    let columns = Columns::new(vec![Column::number("x", "mm").role(Role::Independent), Column::number("y", "V")]).expect("columns");
    HeldTable::new(columns, Conditions::default(), vec![Values::Numbers(across), Values::Numbers(values)]).expect("a table")
}

/// A curve with a band of 40 at [BAND] and one of 30 so near to it that each takes from the other.
fn overlapping() -> HeldTable {
    let across: Vec<f64> = (0..200).map(f64::from).collect();
    let noise = [0.02, -0.01, 0.0, 0.01, -0.02].into_iter().cycle();
    let band = |x: f64, height: f64, place: f64| height / (1.0 + ((x - place) / 4.0).powi(2));
    let value = |(x, noise): (&f64, f64)| 10.0 + band(*x, 40.0, BAND) + band(*x, 30.0, BESIDE) + noise;
    let values = across.iter().zip(noise).map(value).collect();
    let columns = Columns::new(vec![Column::number("x", "mm").role(Role::Independent), Column::number("y", "V")]).expect("columns");
    HeldTable::new(columns, Conditions::default(), vec![Values::Numbers(across), Values::Numbers(values)]).expect("a table")
}

/// A project with the tables [TABLES], the second with its band elsewhere, and the recipe at [RECIPE].
fn project(root: &Path) -> Arc<Store> {
    let store = store(root);
    for (table, place) in TABLES.into_iter().zip([BAND, 60.0, BAND + 1.0]) {
        put_table(&store, table, &curve(place), false);
    }
    put(&store, (RECIPE, false, None), &usual(), &InUse::own(), by()).expect("kept");
    store
}

fn new(tables: &[&str], results: Option<&str>) -> NewSeries {
    let bands = vec![RecipeBandAskedOwned { name: len("A"), place: BAND }];
    NewSeries {
        tables: tables.iter().map(|table| (*table).to_owned()).collect(),
        path: SUMMARY.to_owned(),
        results: results.map(str::to_owned),
        replace: false,
        seen: None,
        note: "made up".to_owned(),
        matching: RecipeMatchingOwned {
            bands: MaxLen::new(bands).expect("one"),
            tolerance: Some(10.0),
            ratios_to: None,
        },
        maker: maker(),
    }
}

type Came = Result<RecipeSeriesKeptOwned, RecipesErrorOwned>;

/// Runs `new` with the recipe `recipe`, which lies at [RECIPE], until `stop_at` results were begun to be written.
fn run_until(store: &Arc<Store>, new: NewSeries, recipe: RecipeOwned, stop_at: u32) -> Came {
    let begun = Arc::new(AtomicU32::new(0));
    let asked = Arc::clone(&begun);
    let stopping: Stopping = Arc::new(move || asked.load(Ordering::SeqCst) >= stop_at);
    let tell = |_: Done, phase: &'static str| {
        if phase == "writing the result" {
            begun.fetch_add(1, Ordering::SeqCst);
        }
    };
    let runs = SeriesRuns {
        store,
        by: StartedBy::Person,
        memory: &Arc::new(Memory::default()),
        caller: Caller { id: ActorId(1), counts_to: ActorId(1), is_person: true },
        may_keep: &|| true,
    };
    let ready = Ready::new(&InUse::own(), recipe, Some(RECIPE.to_owned())).expect("it can run");
    new.run(&ready, &runs, &|| None, &stopping, &tell).map(|kept| kept.answer)
}

fn run(store: &Arc<Store>, new: NewSeries) -> Came {
    let recipe = sw_recipes::get(store, RECIPE).expect("kept");
    run_until(store, new, recipe, u32::MAX)
}

/// The texts of the column `name` of the summary.
fn texts(store: &Store, name: &str) -> Vec<Option<String>> {
    let table = stored(store, SUMMARY);
    let at = table.columns().find(name).expect("the column");
    let mut all = Vec::new();
    let go = scan(&table, &[at], table.all_rows(), |page| {
        let (_, Values::Texts(texts)) = &page.columns()[0] else {
            panic!("{name} has texts")
        };
        all.extend(texts.iter().map(|text| text.as_deref().map(str::to_owned)));
        core::ops::ControlFlow::Continue(())
    });
    go.expect("its rows");
    all
}

#[test]
fn one_that_fails_and_one_without_the_band_stop_no_other() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    let kept = run(&store, new(&[TABLES[0], "data/series/gone", TABLES[1], TABLES[2]], Some(EACH))).expect("a summary");
    let counts = (kept.done, kept.failed, kept.not_reached, kept.is_stopped);
    assert_eq!(counts, (Count::new(3), Count::new(1), Count::new(0), false));
    // what failed comes first
    assert_eq!(kept.tables[0].table.0.as_str(), "data/series/gone");
    assert!(matches!(kept.tables[0].went, RecipeSeriesWentOwned::Failed { .. }), "{:?}", kept.tables[0]);
    assert_eq!(texts(&store, "Table"), ["a", "gone", "b", "c"].map(|name| Some(name.to_owned())));
    let places = numbers(&store, SUMMARY, "A, place");
    assert!((places[0] - BAND).abs() < 0.5 && (places[3] - BAND - 1.0).abs() < 0.5, "{places:?}");
    assert!(places[1].is_nan() && places[2].is_nan(), "a band that is not there is no 0: {places:?}");
    let notes = texts(&store, "Notes");
    assert!(notes[1].as_deref().is_some_and(|note| note.starts_with("Failed: ")), "{notes:?}");
    for name in ["a", "b", "c"] {
        assert!(store.path_value(&format!("{EACH}/{name}")).is_some(), "the result of {name} is kept");
    }
    assert!(store.path_value(&format!("{EACH}/gone")).is_none());
}

#[test]
fn spikes_are_one_count_for_each_table_and_stay_in_its_result() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    put_table(&store, TABLES[0], &spiked(BAND, &[40, 60]), true);
    put_table(&store, TABLES[2], &spiked(BAND, &[150]), true);
    run(&store, new(&TABLES, Some(EACH))).expect("a summary");
    assert_eq!(numbers(&store, SUMMARY, "Spike, count"), [2.0, 0.0, 1.0]);
    let names = names(&store, SUMMARY);
    assert!(!names.iter().any(|name| name.contains("spike at")), "no column for a single spike: {names:?}");
    let made = sw_recipes::made(&store, &format!("{EACH}/a"), None).expect("a recipe made it");
    let heights: Vec<&str> = made.done[0].figures.iter().map(|figure| figure.says_name.as_str()).collect();
    assert_eq!(heights, ["Height of the spike at 40 mm", "Height of the spike at 60 mm"]);
}

/// The fit knows how the errors of its bands go together, and gives the ratio of two with its error. The summary takes the same
/// ratio from the bands that are kept.
#[test]
fn the_error_of_a_ratio_is_that_of_the_fit() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    put_table(&store, TABLES[0], &overlapping(), true);
    let mut asked = new(&TABLES[..1], Some(EACH));
    let bands = [("A", BAND), ("B", BESIDE)].map(|(name, place)| RecipeBandAskedOwned { name: len(name), place });
    asked.matching.bands = MaxLen::new(Vec::from(bands)).expect("two");
    asked.matching.tolerance = Some(5.0);
    asked.matching.ratios_to = Some(BAND);
    run_until(&store, asked, recipe(vec![step("fit", "")]), u32::MAX).expect("a summary");

    let made = sw_recipes::made(&store, &format!("{EACH}/a"), None).expect("a recipe made it");
    let fit = &made.done[0];
    assert_eq!((fit.bands.len(), fit.band_pairs.len()), (2, 1), "the pair is kept with the bands: {fit:?}");
    let one = |name: &str| numbers(&store, SUMMARY, name)[0];
    for (what, number) in [("Area of band", "area"), ("Height of band", "height")] {
        let figure = fit.figures.iter().find(|figure| figure.says_name.starts_with(what)).expect("the fit gives it");
        let (ratio, error) = (one(&format!("B over A, {number}")), one(&format!("B over A, {number} error")));
        let exact = figure.number.error.expect("it converged");
        assert!((ratio - figure.number.value).abs() < 1e-9 * ratio, "{ratio} is not {figure:?}");
        assert!((error - exact).abs() < 1e-6 * exact, "{error} is not {exact}");
        let share = |band: &str| one(&format!("{band}, {number} error")) / one(&format!("{band}, {number}"));
        let alone = ratio * share("A").hypot(share("B"));
        assert!((error - alone).abs() > 1e-3 * error, "as if the bands were independent: {error}");
    }
    let names = names(&store, SUMMARY);
    assert!(!names.iter().any(|name| name.contains("of band ")), "each ratio stands once: {names:?}");
    let notes = texts(&store, "Notes");
    assert!(!notes[0].as_deref().is_some_and(|note| note.contains("A ratio")), "each has its error: {notes:?}");
}

/// The fit gives the ratio of B over A, the highest: the same as that of A over B, and in the names that were asked for.
#[test]
fn a_ratio_that_the_fit_gives_upside_down_stands_once() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    put_table(&store, TABLES[0], &overlapping(), true);
    for (ratios_to, there, gone) in [
        (Some(BESIDE), "A over B, area", "Area of B over A"),
        (None, "Area of B over A", "A over B, area"),
    ] {
        let mut asked = new(&TABLES[..1], None);
        let bands = [("A", BAND), ("B", BESIDE)].map(|(name, place)| RecipeBandAskedOwned { name: len(name), place });
        asked.matching.bands = MaxLen::new(Vec::from(bands)).expect("two");
        asked.matching.tolerance = Some(5.0);
        asked.matching.ratios_to = ratios_to;
        run_until(&store, asked, recipe(vec![step("fit", "")]), u32::MAX).expect("a summary");
        let names = names(&store, SUMMARY);
        let has = |name: &str| names.iter().any(|own| own == name);
        assert!(has(there) && !has(gone), "{names:?}");
        assert!(!names.iter().any(|name| name.contains("band ")), "no band goes by its number: {names:?}");
        store.undo().expect("one step");
    }
}

#[test]
fn all_of_it_is_one_step_of_undo() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    run(&store, new(&TABLES, Some(EACH))).expect("a summary");
    store.undo().expect("one step");
    for path in series_paths(SUMMARY, Some(EACH), TABLES) {
        assert!(store.path_value(&path).is_none(), "{path} went with the others");
    }
    assert!(store.path_value(TABLES[0]).is_some());
}

#[test]
fn a_stop_keeps_what_is_done_and_says_which() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    // stopped as the result of the second is written
    let kept = run_until(&store, new(&TABLES, Some(EACH)), usual(), 2).expect("what was done");
    assert_eq!((kept.is_stopped, kept.done, kept.not_reached), (true, Count::new(1), Count::new(2)));
    let left: Vec<_> = kept.tables.iter().filter(|one| one.went == RecipeSeriesWentOwned::NotReached).collect();
    assert_eq!(left.iter().map(|one| one.table.0.as_str()).collect::<Vec<_>>(), &TABLES[1..]);
    assert_eq!(texts(&store, "Table"), [Some("a".to_owned())]);
    assert!(store.path_value("data/each/a").is_some() && store.path_value("data/each/b").is_none());
}

#[test]
fn a_stop_before_the_first_is_done_keeps_nothing() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    let came = run_until(&store, new(&TABLES, None), usual(), 0);
    assert_eq!(came, Err(RecipesErrorOwned::Stopped));
    assert!(store.path_value(SUMMARY).is_none());
}

#[test]
fn a_summary_is_stale_once_a_table_or_the_recipe_is_another() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    run(&store, new(&TABLES, None)).expect("a summary");
    assert_eq!(stale(&store, SUMMARY), None);
    put_table(&store, TABLES[2], &curve(BAND), true);
    assert_eq!(stale(&store, SUMMARY), Some(format!("another table lies at {} now", TABLES[2])));
    store.undo().expect("one step");
    assert_eq!(stale(&store, SUMMARY), None, "the table is back");
    let other = recipe(vec![step("spikes", &group("spikes", r#"{"width": "1 row"}"#)), step("fit", "")]);
    put(&store, (RECIPE, true, None), &other, &InUse::own(), by()).expect("changed");
    assert_eq!(stale(&store, SUMMARY), Some(format!("the recipe {RECIPE} was changed")));
}

#[test]
fn a_summary_tells_what_it_was_made_from_and_how() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    run(&store, new(&TABLES, Some(EACH))).expect("a summary");
    let made = sw_recipes::made(&store, SUMMARY, None).expect("a recipe made it");
    assert_eq!(made.reads.iter().map(|read| read.path.0.as_str()).collect::<Vec<_>>(), TABLES);
    let last = made.done.last().expect("the summary");
    assert_eq!(usize::from(last.step.get()), usual().steps.len());
    let settings: serde_json::Value = serde_json::from_str(&last.says_settings).expect("settings");
    let asked = &settings[sw_data_api::RECIPE_SERIES_GROUP];
    assert_eq!((asked["tables"][1].as_str(), asked["results"].as_str()), (Some(TABLES[1]), Some(EACH)));
    assert_eq!((asked["bands"][0]["name"].as_str(), asked["tolerance"].as_f64()), (Some("A"), Some(10.0)));
}

#[test]
fn a_path_taken_meanwhile_fails_that_table_alone() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    run(&store, new(&TABLES, Some(EACH))).expect("a summary");
    let paths = series_paths(SUMMARY, Some(EACH), TABLES);
    let seen = Lies::all_at(&store, paths);
    put_table(&store, "data/each/b", &sample(), true);
    let again = NewSeries { replace: true, seen: Some(seen), ..new(&TABLES, Some(EACH)) };
    let kept = run(&store, again).expect("the others are kept");
    assert_eq!((kept.done, kept.failed), (Count::new(2), Count::new(1)));
    assert_eq!(kept.tables[0].table.0.as_str(), TABLES[1]);
    assert_eq!(numbers(&store, "data/each/b", "y").len(), 200);
    assert!(!names(&store, "data/each/b").iter().any(|name| name.contains("fit")), "what came there stays");
    assert!(texts(&store, "Notes")[1].as_deref().is_some_and(|note| note.contains("Its result is not kept")));
}

#[test]
fn what_no_summary_can_be_made_of_is_refused_before_anything_runs() {
    let root = tempfile::tempdir().expect("scratch");
    let store = project(root.path());
    let is_refused = |new: NewSeries| matches!(run(&store, new), Err(RecipesErrorOwned::Series { .. }));
    assert!(is_refused(new(&[], None)), "no table");
    assert!(is_refused(new(&[TABLES[0], TABLES[0]], None)), "one twice");
    assert!(is_refused(new(&TABLES, Some("data/series"))), "a result in the place of its table");
    assert!(
        is_refused(NewSeries { path: "data/each/a".to_owned(), ..new(&TABLES, Some(EACH)) }),
        "the summary among the results"
    );
    let mut far = new(&TABLES, None);
    far.matching.tolerance = Some(-1.0);
    assert!(is_refused(far), "a tolerance below 0");
    assert!(store.path_value(SUMMARY).is_none() && store.path_value("data/each/a").is_none());
}
