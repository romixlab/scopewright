//! `data.recipes.run_each` as an agent calls it: a recipe on many tables, and one table with a row for each (DATA-20).

use super::modules::{WATCHED, watched};
use super::recipes::{
    RECIPE, SAMPLES, agent, at, band, changed, described, job_of, let_after, note, of, put_curve, put_table, putting, recipe, step, usual,
};
use super::{OWN, bench_on, bench_with};
use crate::Bench;
use crate::data::use_asks;
use crate::exports::start;
use futures_lite::future::block_on;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_exports_api::{ExportWhatOwned, TableExportOwned};
use sw_modules::InUse;
use sw_session_api::{History as _, JobStateOwned, Jobs as _, Session as _};
use sw_session_host::HeldTasks;
use sw_settings::DataAsk;
use ww_api::prelude::MaxLen;

const SUMMARY: &str = "data/all";
const EACH: &str = "data/each";

/// A call that runs `from` on the `tables`, its results in [EACH].
fn running(from: &Value, tables: &[&str]) -> Value {
    let tables: Vec<Value> = tables.iter().map(|table| at(table)).collect();
    let matching = json!({"bands": [{"name": "A", "place": 60.0}], "tolerance": 5.0, "ratios_to": null});
    json!({"new": {
        "recipe": from, "tables": tables, "path": SUMMARY, "results": EACH, "replace": false, "note": "a series", "matching": matching,
    }})
}

#[tokio::test(start_paused = true)]
async fn a_recipe_runs_on_each_table_and_gives_one_summary() {
    let bench = bench_with(Vec::new());
    for path in SAMPLES {
        put_table(&bench, path).await;
    }
    assert_eq!(agent(&bench, "put", putting(&usual(), false)).await, json!({"Ok": []}));
    let tables = [SAMPLES[0], "data/samples/gone", SAMPLES[1], SAMPLES[2]];
    let job = job_of(&agent(&bench, "run_each", running(&json!({"Kept": at(RECIPE)}), &tables)).await);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let kept = agent(&bench, "tried", of(job)).await;
    let kept = &kept["Ok"]["Series"];
    assert_eq!(kept["summary"], json!(SUMMARY), "{kept}");
    assert_eq!(kept["tables"][0]["table"], json!("data/samples/gone"), "what failed comes first: {kept}");
    assert!(kept["tables"][0]["went"]["Failed"]["says_why"].is_string(), "{kept}");
    assert_eq!(kept["tables"][1]["went"]["Done"]["result"], json!("data/each/one"), "{kept}");

    let told = described(&bench, SUMMARY).await;
    let names: Vec<&str> = told.columns.iter().map(|column| column.column.name.0.as_str()).collect();
    assert_eq!(names.get(..2), Some(&["Table", "Notes"][..]));
    assert!(names.contains(&"A, height") && names.contains(&"A, height error"), "{names:?}");
    assert!(told.note.as_str().starts_with("a series"), "{}", told.note.as_str());
    assert!(told.stale.is_none());

    assert_eq!(
        agent(&bench, "put", putting(&recipe(&[usual()["steps"][0].clone()]), true)).await,
        json!({"Ok": []})
    );
    let stale = described(&bench, SUMMARY).await.stale.expect("the recipe is another");
    assert_eq!(stale.as_str(), "the recipe data/recipes/usual was changed");

    bench.served.session().history().undo(&Bench::agent()).await.expect("the recipe is back");
    bench.served.session().history().undo(&Bench::agent()).await.expect("the series is one step");
    for path in [SUMMARY, "data/each/one", "data/each/two", "data/each/three"] {
        let made = agent(&bench, "made", json!({"at": at(path), "from": null})).await;
        assert_eq!(made["Err"]["Data"]["why"], json!({"Path": {"why": "NothingThere"}}), "{path}");
    }
}

/// The CSV of the summary of a table with two bands, A and B, that the last step of `recipe` fitted.
async fn csv_of_two_bands(recipe: &Value) -> String {
    let bench = Bench::on_files();
    bench.commands.use_modules(InUse::own());
    put_curve(&bench, SAMPLES[0], |x| band(x, 40.0) + band(x, 80.0)).await;
    let mut args = running(&json!({"Given": recipe}), &SAMPLES[..1]);
    args["new"]["matching"] = json!({
        "bands": [{"name": "A", "place": 40.0}, {"name": "B", "place": 80.0}], "tolerance": 5.0, "ratios_to": 80.0,
    });
    let job = job_of(&agent(&bench, "run_each", args).await);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);

    let path = DataPathOwned(MaxLen::new(SUMMARY.to_owned()).expect("short"));
    let what = ExportWhatOwned::Table(TableExportOwned { path });
    let job = start(&bench, &Bench::person(), &what, ("all.csv", &[])).await.expect("started");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let csv = std::fs::read_to_string(bench.root.path().join("projects").join("all.csv")).expect("the file");
    assert!(csv.contains("A over B, area error"), "{csv}");
    csv
}

/// The row of the table in `csv`.
fn row_of(csv: &str) -> &str {
    let is_its = |line: &&str| line.starts_with("one,") || line.starts_with("\"one\",");
    csv.lines().find(is_its).expect("a row for the table")
}

/// Who reads the summary in another program finds there why a ratio has no error.
#[tokio::test(start_paused = true)]
async fn the_csv_of_a_summary_says_why_a_ratio_has_no_error() {
    let mut fit = step(OWN, "fit");
    // a fit that ends before it converged gives no errors
    fit["settings"] = json!(json!({"tech.vhrd.scopewright-steps.fit": {"rounds_max": 1}}).to_string());
    let csv = csv_of_two_bands(&recipe(&[step(OWN, "spikes"), step(OWN, "baseline"), fit])).await;
    let why = "A ratio has no error where one of its two bands has none.";
    assert!(row_of(&csv).contains(why), "the row of the table says why: {csv}");
}

#[tokio::test(start_paused = true)]
async fn the_csv_of_a_summary_has_the_errors_of_bands_fitted_together() {
    let csv = csv_of_two_bands(&usual()).await;
    assert!(!row_of(&csv).contains("has no error") && !row_of(&csv).contains("fitted together"), "{csv}");
}

#[tokio::test(start_paused = true)]
async fn a_cancel_halfway_keeps_the_tables_that_are_done() {
    let tasks = Arc::new(HeldTasks::new("sw-recipe", Arc::new(crate::TokioTasks)));
    let cancels: Arc<OnceLock<Box<dyn Fn() + Send + Sync>>> = Arc::default();
    let (rests, cancel) = (Arc::new(AtomicU32::new(0)), cancels.clone());
    let counted = rests.clone();
    let module = watched(move |_| {
        // two rests on the first table, and the first on the second
        if counted.fetch_add(1, Ordering::SeqCst) == 2 {
            cancel.get().expect("set before the step runs")();
        }
    });
    let bench = bench_on(tasks.clone(), vec![module]);
    for path in SAMPLES {
        put_table(&bench, path).await;
    }
    let from = json!({"Given": recipe(&[step(WATCHED, "rest")])});
    let job = job_of(&agent(&bench, "run_each", running(&from, &SAMPLES)).await);
    let served = bench.served.clone();
    let cancel = move || block_on(async { served.session().jobs().cancel(&Bench::agent(), job).await }).expect("its own job");
    assert!(cancels.set(Box::new(cancel)).is_ok());
    tasks.take().expect("the run waits").await;
    assert_eq!(bench.ended(job).await, JobStateOwned::Cancelled);
    assert_eq!(rests.load(Ordering::SeqCst), 3, "the third table is not begun");
    let kept = agent(&bench, "tried", of(job)).await;
    let kept = &kept["Ok"]["Series"];
    assert_eq!(kept["is_stopped"], json!(true), "{kept}");
    let went: Vec<&Value> = kept["tables"].as_array().expect("the tables").iter().map(|table| &table["table"]).collect();
    assert_eq!(went, [&json!(SAMPLES[1]), &json!(SAMPLES[2]), &json!(SAMPLES[0])], "those not reached first");
    let told = described(&bench, SUMMARY).await;
    assert!(told.note.as_str().contains("Stopped after 1 of 3 tables"), "{}", told.note.as_str());
}

/// The call names a folder, so the question names the tables in it whose place is taken.
#[tokio::test(start_paused = true)]
async fn a_yes_to_replace_the_results_is_for_what_lay_there() {
    let bench = bench_with(Vec::new());
    use_asks(&bench, &[DataAsk::Remove], false);
    put_table(&bench, SAMPLES[0]).await;
    put_table(&bench, "data/each/one").await;
    let mut args = running(&json!({"Given": usual()}), &SAMPLES[..1]);
    let taken = agent(&bench, "run_each", args.clone()).await;
    assert_eq!(
        taken["Err"]["Data"]["why"],
        json!({"Path": {"why": "Taken"}}),
        "nothing is replaced unasked: {taken}"
    );
    args["new"]["replace"] = json!(true);
    let meanwhile = async {
        let says = "wants to replace \"each/one\": you put in or changed at least one of them";
        assert_eq!(bench.pending().await[0].says.as_str(), says, "nothing lies where the summary goes");
        note(&bench, "data/each/one", "mine, before the yes").await;
    };
    assert_eq!(let_after(&bench, ("run_each", args.clone()), meanwhile).await, changed());
    let job = job_of(&let_after(&bench, ("run_each", args), async {}).await);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let made = agent(&bench, "made", json!({"at": at("data/each/one"), "from": null})).await;
    assert!(made["Ok"]["done"].is_array(), "the result is there: {made}");
}

#[tokio::test(start_paused = true)]
async fn a_series_that_makes_no_sense_begins_no_job() {
    let bench = bench_with(Vec::new());
    put_table(&bench, SAMPLES[0]).await;
    let from = json!({"Given": usual()});
    for tables in [&[][..], &[SAMPLES[0], SAMPLES[0]][..]] {
        let refused = agent(&bench, "run_each", running(&from, tables)).await;
        assert!(refused["Err"]["Series"]["why"].is_string(), "{refused}");
    }
}
