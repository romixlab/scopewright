//! `data.recipes` as an agent calls it: a recipe kept, tried and run on the tables of a project (DATA-20).

use super::modules::{Does, HOSTILE, WATCHED, hostile, watched};
use super::places::join_other;
use super::{OWN, asked, asked_of, bench_with, is_told_clean, is_within, number, table, trying};
use crate::Bench;
use crate::data::use_asks;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};
use sw_api::Scopewright as _;
use sw_api::ScopewrightByPath;
use sw_api::sw_data_api::{EntryDetailOwned, OriginOwned};
use sw_commands::Commands;
use sw_modules::InUse;
use sw_session_api::{History as _, JobId, JobStateOwned, Project as _, Session as _};
use sw_session_host::HeldTasks;
use sw_settings::DataAsk;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath;
use wire_weaver::call::Error;

pub(super) const RECIPE: &str = "data/recipes/usual";
pub(super) const SAMPLES: [&str; 3] = ["data/samples/one", "data/samples/two", "data/samples/three"];

fn by_path(commands: Commands) -> Arc<dyn ByPath> {
    Arc::new(ScopewrightByPath::new(commands.served()).with_api(sw_commands::api()))
}

/// The answer to `data.recipes.NAME`, within the size of a reply.
async fn recipes(bench: &Bench, cx: CallContext, name: &str, args: Value) -> Result<Value, Error> {
    let answer = asked_of(&*by_path(bench.commands.clone()), cx, ("recipes", name), args).await?;
    is_within(&answer, name);
    Ok(answer)
}

/// What the agent is answered.
pub(super) async fn agent(bench: &Bench, name: &str, args: Value) -> Value {
    recipes(bench, Bench::agent(), name, args).await.expect("it reaches the command")
}

pub(super) fn at(path: &str) -> Value {
    json!({"place": "Project", "path": path})
}

pub(super) fn step(module: &str, id: &str) -> Value {
    json!({"module": module, "step": id, "says_version": "", "is_on": true, "settings": "", "inputs": []})
}

pub(super) fn recipe(steps: &[Value]) -> Value {
    json!({"note": "", "steps": steps})
}

/// Spikes, baseline and a fit of bands.
pub(super) fn usual() -> Value {
    recipe(&[step(OWN, "spikes"), step(OWN, "baseline"), step(OWN, "fit")])
}

pub(super) fn putting(recipe: &Value, replace: bool) -> Value {
    json!({"path": RECIPE, "recipe": recipe, "replace": replace})
}

fn running(from: &Value, table: &str, path: &str) -> Value {
    json!({"new": {"recipe": from, "table": at(table), "path": path, "replace": false, "note": ""}})
}

fn trying_on(from: &Value, table: &str) -> Value {
    json!({"new": {"recipe": from, "table": at(table), "rows": "3 row"}})
}

/// A band at `place`, 40 high and 8 wide.
pub(super) fn band(x: f64, place: f64) -> f64 {
    40.0 / (1.0 + ((x - place) / 4.0).powi(2))
}

/// Puts a table with a band into the project of `bench` as an agent does: a text imported at `path`.
pub(super) async fn put_table(bench: &Bench, path: &str) {
    put_curve(bench, path, |x| band(x, 60.0)).await;
}

/// [put_table] with the bands `bands` on its floor.
pub(super) async fn put_curve(bench: &Bench, path: &str, bands: impl Fn(f64) -> f64) {
    use sw_api::sw_data_api::{CellKindOwned, ColumnNameOwned, ColumnRoleOwned, DataCellOwned, NewColumnOwned, NewRowOwned};
    use sw_api::sw_data_api::{Data as _, NewCellsOwned, NewDatasetOwned, NewShapeOwned};
    use ww_api::prelude::MaxLen;
    let column = |name: &str, unit: &str, role| NewColumnOwned {
        name: ColumnNameOwned(MaxLen::new(name.into()).expect("short")),
        unit: MaxLen::new(unit.into()).expect("short"),
        kind: CellKindOwned::Number,
        role,
    };
    let columns = vec![
        column("x", "mm", ColumnRoleOwned::Independent),
        column("y", "V", ColumnRoleOwned::Measured),
    ];
    let at = || sw_api::sw_api_types::DataPathOwned(MaxLen::new(path.into()).expect("short"));
    let new = NewDatasetOwned {
        path: at(),
        shape: NewShapeOwned::Table { columns: MaxLen::new(columns).expect("two") },
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    };
    let row = |at: u32| {
        let x = f64::from(at);
        let noise = [0.02, -0.01, 0.0, 0.01, -0.02][at as usize % 5];
        let y = 10.0 + x / 50.0 + bands(x) + noise;
        NewRowOwned {
            cells: MaxLen::new(vec![DataCellOwned::Number(x), DataCellOwned::Number(y)]).expect("two"),
        }
    };
    let (data, cx) = (bench.served.data(), Bench::person());
    data.create(&cx, new).await.expect("made");
    let rows = NewCellsOwned::Rows(MaxLen::new((0..120).map(row).collect()).expect("a page"));
    data.append(&cx, at(), None, rows).await.expect("added");
    data.finish(&cx, at()).await.expect("whole");
}

/// The job that a run answers.
pub(super) fn job_of(answer: &Value) -> JobId {
    JobId(u32::try_from(number(&answer["Ok"])).expect("a job"))
}

pub(super) fn of(job: JobId) -> Value {
    json!({"job": job.0})
}

/// One recipe over three samples, kept with the project, and taken back a step at a time.
#[tokio::test(start_paused = true)]
async fn a_recipe_runs_over_all_samples_and_stays_with_the_project() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = crate::project::at(&kept.path().join("samples.wwt"));
    let bench = Bench::on_files();
    bench.commands.use_modules(InUse::own());
    let results: Vec<String> = SAMPLES.iter().map(|path| path.replace("samples", "fits")).collect();
    for path in SAMPLES {
        put_table(&bench, path).await;
    }
    assert_eq!(agent(&bench, "put", putting(&usual(), false)).await, json!({"Ok": []}));
    let from = json!({"Kept": at(RECIPE)});
    let tried = agent(&bench, "try_recipe", trying_on(&from, SAMPLES[0])).await;
    let tried = &tried["Ok"]["Tried"];
    assert_eq!(tried["done"].as_array().map(Vec::len), Some(3), "{tried}");
    assert_eq!(tried["tables"][0]["rows"].as_array().map(Vec::len), Some(3));
    let none = agent(&bench, "made", json!({"at": at(&results[0]), "from": null})).await;
    assert!(none["Err"]["Data"].is_object(), "a try keeps nothing: {none}");

    for (sample, result) in SAMPLES.iter().zip(&results) {
        let job = job_of(&agent(&bench, "run", running(&from, sample, result)).await);
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        let kept = agent(&bench, "tried", of(job)).await;
        assert_eq!(kept["Ok"]["Kept"]["paths"], json!([result]), "{kept}");
    }
    let (session, person) = (bench.served.session(), Bench::person());
    session.project().save_as(&person, file.clone()).await.expect("saved");
    drop(bench);

    let bench = Bench::on_files();
    bench.commands.use_modules(InUse::own());
    let session = bench.served.session();
    session.open(&person, file).await.expect("opened");
    bench.agent_to_front().await;
    assert_eq!(agent(&bench, "get", json!({"at": at(RECIPE)})).await["Ok"], usual());
    for (sample, result) in SAMPLES.iter().zip(&results) {
        let made = agent(&bench, "made", json!({"at": at(result), "from": null})).await;
        let made = &made["Ok"];
        assert_eq!((&made["recipe"], &made["reads"][0]["path"]), (&json!(RECIPE), &json!(sample)));
        assert_eq!((&made["stale"], &made["next"]), (&Value::Null, &Value::Null));
        assert_eq!(made["done"][2]["bands"].as_array().map(Vec::len), Some(1), "{made}");
        assert_ne!(made["done"][2]["says_version"], json!(""));
    }
    let whole: BTreeSet<_> = results.iter().map(|path| (path.clone(), false)).collect();
    assert_eq!(listed(&bench).await, whole);
    let shorter = recipe(&[step(OWN, "spikes")]);
    assert_eq!(agent(&bench, "put", putting(&shorter, true)).await, json!({"Ok": []}));
    assert!(listed(&bench).await.iter().all(|(_, is_stale)| *is_stale), "the recipe is another one now");
    let told = described(&bench, &results[0]).await;
    assert_eq!(told.origin, OriginOwned::Recipe);
    assert_eq!(told.stale.expect("it is stale").as_str(), "the recipe data/recipes/usual was changed");
}

/// A module that is taken back or gone takes no result with it: it is told, and all that was found stays.
#[tokio::test(start_paused = true)]
async fn a_result_whose_module_is_gone_stays_and_says_that_it_can_not_be_made_again() {
    let bench = bench_with(Vec::new());
    put_table(&bench, SAMPLES[0]).await;
    let run = running(&json!({"Given": usual()}), SAMPLES[0], "data/fits/one");
    let job = job_of(&agent(&bench, "run", run).await);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let asked = json!({"at": at("data/fits/one"), "from": null});
    let before = agent(&bench, "made", asked.clone()).await;
    assert_eq!(before["Ok"]["stale"], Value::Null);

    bench.commands.use_modules(InUse { steps: Vec::new(), ..InUse::own() });
    let mut after = agent(&bench, "made", asked).await;
    let why = after["Ok"]["stale"].take();
    assert!(why.as_str().is_some_and(|why| why.contains("cannot be made again")), "{why}");
    assert_eq!(after, before, "nothing of it is lost");
    let told = described(&bench, "data/fits/one").await;
    assert!(told.stale.is_some_and(|why| why.contains("cannot be made again")));
    let raw = described(&bench, SAMPLES[0]).await;
    assert!(raw.stale.is_none(), "no recipe made it");
}

/// What `data.describe` tells the person of the entry at `path`.
pub(super) async fn described(bench: &Bench, path: &str) -> EntryDetailOwned {
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
    use sw_api::sw_data_api::Data as _;
    let path = DataPathOwned(ww_api::prelude::MaxLen::new(path.to_owned()).expect("short"));
    let at = DataRefOwned { place: DataPlaceOwned::Project, path };
    bench.served.data().describe(&Bench::person(), at, None).await.expect("described")
}

/// The results of the samples as the list of entries tells them: their paths, and whether each is stale.
async fn listed(bench: &Bench) -> BTreeSet<(String, bool)> {
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned};
    use sw_api::sw_data_api::{Data as _, EntryQueryOwned, EntrySort, KindFilter};
    use ww_api::prelude::MaxLen;
    let query = EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: Some(DataPathOwned(MaxLen::new("data/fits".to_owned()).expect("short"))),
        kind: Some(KindFilter::Datasets),
        text: None,
        sort: EntrySort::Path,
    };
    let page = bench.served.data().list(&Bench::agent(), query, None).await.expect("listed");
    page.entries.iter().map(|entry| (entry.path.0.to_string(), entry.is_stale)).collect()
}

#[tokio::test(start_paused = true)]
async fn a_result_is_taken_back_in_one_step() {
    let bench = bench_with(Vec::new());
    put_table(&bench, SAMPLES[0]).await;
    let mut even = step(OWN, "resample");
    even["settings"] = json!(json!({"tech.vhrd.scopewright-steps.resample": {"step": 5.0}}).to_string());
    let from = json!({"Given": recipe(&[even])});
    let job = job_of(&agent(&bench, "run", running(&from, SAMPLES[0], "data/even")).await);
    bench.ended(job).await;
    let kept = agent(&bench, "tried", of(job)).await;
    let paths = kept["Ok"]["Kept"]["paths"].as_array().expect("paths").clone();
    assert_eq!(paths.len(), 2, "the table and what was lost of it");
    bench.served.session().history().undo(&Bench::agent()).await.expect("its last act");
    for path in &paths {
        let made = agent(&bench, "made", json!({"at": at(path.as_str().expect("a path")), "from": null})).await;
        assert_eq!(made["Err"]["Data"]["why"], json!({"Path": {"why": "NothingThere"}}), "{path}");
    }
    let raw = agent(&bench, "made", json!({"at": at(SAMPLES[0]), "from": null})).await;
    assert_eq!(raw, json!({"Err": "NoRecipe"}), "the table it ran on is there");
}

#[tokio::test(start_paused = true)]
async fn what_modules_say_of_their_steps_is_answered_clean() {
    let bench = bench_with(vec![hostile(Does::TalksOn, |_| {})]);
    put_table(&bench, SAMPLES[0]).await;
    let steps: Vec<Value> = (0..8).map(|_| step(HOSTILE, "pose")).collect();
    let from = json!({"Given": recipe(&steps)});
    let mut tried = agent(&bench, "try_recipe", trying_on(&from, SAMPLES[0])).await;
    // one that ended before its answer is answered with its result
    if tried["Ok"]["Working"].is_object() {
        let job = super::tries::job_of(&tried);
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        tried = agent(&bench, "tried", of(job)).await;
    }
    is_told_clean(&tried);

    let job = job_of(&agent(&bench, "run", running(&from, SAMPLES[0], "data/posed")).await);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let (mut from, mut seen) = (Value::Null, Vec::new());
    loop {
        let made = agent(&bench, "made", json!({"at": at("data/posed"), "from": from})).await;
        is_told_clean(&made);
        let done = made["Ok"]["done"].as_array().expect("steps");
        assert!(!done.is_empty(), "each page gets on");
        seen.extend(done.iter().map(|step| number(&step["step"])));
        assert!(done.iter().all(|step| number(&step["left_out"]) > 0), "what has no room is counted");
        from = made["Ok"]["next"].clone();
        if from.is_null() {
            break;
        }
    }
    assert_eq!(seen, (0..8).collect::<Vec<u64>>());
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_for_its_caller_and_its_area() {
    let bench = bench_with(Vec::new());
    put_table(&bench, SAMPLES[0]).await;
    let run = running(&json!({"Given": usual()}), SAMPLES[0], "data/fits/one");
    let job = job_of(&agent(&bench, "run", run).await);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let unknown = json!({"Err": "UnknownTry"});
    let others = recipes(&bench, join_other(&bench), "tried", of(job)).await.expect("it reaches the command");
    assert_eq!(others, unknown);
    assert_eq!(super::agent(&bench, "tried", of(job)).await, unknown, "a try of a step is another thing");
    assert!(recipes(&bench, Bench::person(), "tried", of(job)).await.expect("answered")["Ok"]["Kept"].is_object());

    let tasks = Arc::new(HeldTasks::new(super::tries::TASK, Arc::new(crate::TokioTasks)));
    let bench = super::bench_on(tasks.clone(), vec![watched(|_| ())]);
    let begun = super::agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await;
    let job = super::tries::job_of(&begun);
    tasks.take().expect("the step waits to run").await;
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert_eq!(agent(&bench, "tried", of(job)).await, unknown);
}

/// What it is sent may leave this PC, also where the recipe is only named.
#[tokio::test(start_paused = true)]
async fn a_recipe_with_a_program_on_the_network_asks_the_person_first() {
    let bench = bench_with(vec![hostile(Does::Finds, |_| {}).with_network(true)]);
    put_table(&bench, SAMPLES[0]).await;
    let sends = recipe(&[step(OWN, "spikes"), step(HOSTILE, "pose")]);
    assert_eq!(agent(&bench, "put", putting(&sends, false)).await, json!({"Ok": []}), "to keep one sends nothing");
    for (from, path) in [(json!({"Kept": at(RECIPE)}), "data/a"), (json!({"Given": sends}), "data/b")] {
        for (name, args) in [
            ("try_recipe", trying_on(&from, SAMPLES[0])),
            ("run", running(&from, SAMPLES[0], path)),
        ] {
            let root = by_path(bench.commands.clone());
            let call = tokio::spawn(async move { asked_of(&*root, Bench::agent(), ("recipes", name), args).await });
            assert_eq!(bench.pending().await.len(), 1, "{name}");
            assert!(!call.is_finished(), "nothing is sent before the answer");
            bench.approve_next().await;
            let answer = call.await.expect("no panic").expect("allowed");
            assert!(answer["Ok"].is_object() || answer["Ok"].is_number() || answer["Ok"].is_string(), "{answer}");
        }
    }
    let mut off = step(HOSTILE, "pose");
    off["is_on"] = json!(false);
    let stays = json!({"Given": recipe(&[step(OWN, "spikes"), off])});
    let tried = agent(&bench, "try_recipe", trying_on(&stays, SAMPLES[0])).await;
    assert!(tried["Ok"]["Tried"].is_object(), "a step that is off sends nothing: {tried}");
}

/// A recipe that was changed since the person was asked sends nothing to a program they were not asked about.
#[tokio::test(start_paused = true)]
async fn a_recipe_changed_after_the_question_does_not_run() {
    let started = Arc::new(Mutex::new(0));
    let told = started.clone();
    let module = hostile(Does::Finds, move |_| *told.lock().expect("one at a time") += 1);
    let bench = bench_with(vec![module.with_network(true)]);
    put_table(&bench, SAMPLES[0]).await;
    agent(&bench, "put", putting(&recipe(&[step(OWN, "spikes")]), false)).await;
    let from = json!({"Kept": at(RECIPE)});
    let past: Arc<dyn ByPath> = Arc::new(ScopewrightByPath::new(bench.commands.clone()).with_api(sw_commands::api()));
    let quiet = asked_of(&*past, Bench::agent(), ("recipes", "try_recipe"), trying_on(&from, SAMPLES[0])).await;
    assert!(quiet.expect("it sends nothing")["Ok"]["Tried"].is_object());

    agent(&bench, "put", putting(&recipe(&[step(HOSTILE, "pose")]), true)).await;
    for (name, args) in [
        ("try_recipe", trying_on(&from, SAMPLES[0])),
        ("run", running(&from, SAMPLES[0], "data/posed")),
    ] {
        let refused = asked_of(&*past, Bench::agent(), ("recipes", name), args).await.expect_err("nobody judged it so");
        assert!(refused.to_string().contains("got the network"), "{refused}");
    }
    assert_eq!(*started.lock().expect("all ended"), 0);
}

/// The project may close while a run is under way: what it comes to is for no other project.
#[tokio::test(start_paused = true)]
async fn a_run_ends_with_its_project() {
    let closes: Arc<OnceLock<Box<dyn Fn() + Send + Sync>>> = Arc::default();
    let (close, seen) = (closes.clone(), Arc::new(Mutex::new(Vec::new())));
    let kept = seen.clone();
    let module = watched(move |number| {
        kept.lock().expect("one at a time").push(number);
        close.get().expect("set before the step runs")();
    });
    let tasks = Arc::new(HeldTasks::new("sw-recipe", Arc::new(crate::TokioTasks)));
    let bench = Bench::on_files_on(tasks.clone());
    let mut modules = InUse::own();
    modules.steps.push(module);
    bench.commands.use_modules(modules);
    put_table(&bench, SAMPLES[0]).await;
    let run = running(&json!({"Given": recipe(&[step(WATCHED, "rest")])}), SAMPLES[0], "data/rested");
    agent(&bench, "run", run).await;
    let served = bench.served.clone();
    let close = move || {
        let session = served.session();
        futures_lite::future::block_on(async { session.project().discard_and_close(&Bench::person()).await }).expect("closed");
    };
    assert!(closes.set(Box::new(close)).is_ok());
    tasks.take().expect("the run waits").await;
    assert_eq!(*seen.lock().expect("it ended"), [1], "it does not get to its second rest");
    let made = asked(bench.commands.clone(), Bench::person(), "list", json!({"from": null})).await;
    assert!(made.is_ok(), "the session goes on with a new project");
    let made = recipes(&bench, Bench::person(), "made", json!({"at": at("data/rested"), "from": null}))
        .await
        .expect("answered");
    assert_eq!(made["Err"]["Data"]["why"], json!({"Path": {"why": "NothingThere"}}));
}

/// What the agent's call of `name` came to that asks the person, who sees `meanwhile` happen and then says yes.
pub(super) async fn let_after(bench: &Bench, (name, args): (&'static str, Value), meanwhile: impl Future<Output = ()>) -> Value {
    let root = by_path(bench.commands.clone());
    let call = tokio::spawn(async move { asked_of(&*root, Bench::agent(), ("recipes", name), args).await });
    assert_eq!(bench.pending().await.len(), 1, "{name}");
    meanwhile.await;
    bench.approve_next().await;
    call.await.expect("no panic").expect("it reaches the command")
}

pub(super) fn changed() -> Value {
    json!({"Err": {"Data": {"why": {"Path": {"why": "Changed"}}}}})
}

/// The person says something else of the table at `path`, which makes a new version of it.
pub(super) async fn note(bench: &Bench, path: &str, text: &str) {
    use sw_api::sw_data_api::{Data as _, EntryChangeOwned};
    use ww_api::prelude::MaxLen;
    let change = EntryChangeOwned {
        path: None,
        note: Some(MaxLen::new(text.to_owned()).expect("short")),
        conditions: None,
        limits: None,
    };
    let at = sw_api::sw_api_types::DataPathOwned(MaxLen::new(path.to_owned()).expect("short"));
    bench.served.data().set(&Bench::person(), at, change).await.expect("noted");
}

#[tokio::test(start_paused = true)]
async fn a_recipe_takes_the_place_of_another_only_as_it_was_shown() {
    let bench = bench_with(Vec::new());
    use_asks(&bench, &[DataAsk::Remove], false);
    let person = async |recipe: &Value, replace| {
        let put = recipes(&bench, Bench::person(), "put", putting(recipe, replace)).await;
        assert_eq!(put.expect("answered"), json!({"Ok": []}));
    };
    person(&recipe(&[step(OWN, "spikes")]), false).await;
    let newer = recipe(&[step(OWN, "baseline")]);
    let call = ("put", putting(&usual(), true));
    assert_eq!(let_after(&bench, call.clone(), person(&newer, true)).await, changed());
    assert_eq!(agent(&bench, "get", json!({"at": at(RECIPE)})).await["Ok"], newer, "what came meanwhile stays");
    assert_eq!(let_after(&bench, call, async {}).await, json!({"Ok": []}));
    assert_eq!(agent(&bench, "get", json!({"at": at(RECIPE)})).await["Ok"], usual());
}

/// Also with a program on the network, whose question is the same one.
#[tokio::test(start_paused = true)]
async fn a_result_takes_the_place_of_a_table_only_as_it_was_shown() {
    const RESULT: &str = "data/fits/one";
    let tasks = Arc::new(HeldTasks::new("sw-recipe", Arc::new(crate::TokioTasks)));
    let bench = super::bench_on(tasks.clone(), vec![hostile(Does::Finds, |_| {}).with_network(true)]);
    use_asks(&bench, &[DataAsk::Remove], false);
    put_table(&bench, SAMPLES[0]).await;
    put_table(&bench, RESULT).await;
    let imported = agent(&bench, "made", json!({"at": at(RESULT), "from": null})).await;
    for (turn, steps) in [vec![step(OWN, "spikes")], vec![step(HOSTILE, "pose")]].into_iter().enumerate() {
        let mut args = running(&json!({"Given": recipe(&steps)}), SAMPLES[0], RESULT);
        args["new"]["replace"] = json!(true);
        let call = ("run", args);
        let said = format!("before the yes {turn}");
        assert_eq!(let_after(&bench, call.clone(), note(&bench, RESULT, &said)).await, changed());

        let job = job_of(&let_after(&bench, call.clone(), async {}).await);
        note(&bench, RESULT, &format!("before the end {turn}")).await;
        tasks.take().expect("the run waits").await;
        bench.ended(job).await;
        assert_eq!(agent(&bench, "tried", of(job)).await, changed());
        let there = agent(&bench, "made", json!({"at": at(RESULT), "from": null})).await;
        assert_eq!(there, imported, "what a person put in stays");

        let job = job_of(&let_after(&bench, call, async {}).await);
        tasks.take().expect("the run waits").await;
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        assert_eq!(agent(&bench, "tried", of(job)).await["Ok"]["Kept"]["paths"], json!([RESULT]));
        bench
            .served
            .session()
            .history()
            .undo(&Bench::agent())
            .await
            .expect("the table is the person's again");
    }
}

/// The call names the result alone, so the question names what goes with it.
#[tokio::test(start_paused = true)]
async fn a_yes_to_replace_a_result_is_for_the_tables_beside_it_too() {
    const RESULT: &str = "data/even";
    const BESIDE: &str = "data/even Lost between the places";
    let tasks = Arc::new(HeldTasks::new("sw-recipe", Arc::new(crate::TokioTasks)));
    let bench = super::bench_on(tasks.clone(), Vec::new());
    use_asks(&bench, &[DataAsk::Remove], false);
    put_table(&bench, SAMPLES[0]).await;
    let mut even = step(OWN, "resample");
    even["settings"] = json!(json!({"tech.vhrd.scopewright-steps.resample": {"step": 5.0}}).to_string());
    let mut args = running(&json!({"Given": recipe(&[even])}), SAMPLES[0], RESULT);
    args["new"]["replace"] = json!(true);
    let ran = async |job: JobId| {
        tasks.take().expect("the run waits").await;
        bench.ended(job).await;
        agent(&bench, "tried", of(job)).await
    };
    let both = json!([RESULT, BESIDE]);
    for turn in ["first", "over its own"] {
        let job = job_of(&agent(&bench, "run", args.clone()).await);
        assert_eq!(ran(job).await["Ok"]["Kept"]["paths"], both, "{turn}: nobody is asked");
    }

    note(&bench, BESIDE, "mine").await;
    let call = ("run", args);
    let says = "wants to replace \"even\" and what was made with it, \"even Lost between the places\": you put in or changed at \
                least one of them";
    let meanwhile = async {
        assert_eq!(bench.pending().await[0].says.as_str(), says);
        note(&bench, BESIDE, "mine, before the yes").await;
    };
    assert_eq!(let_after(&bench, call.clone(), meanwhile).await, changed());

    let job = job_of(&let_after(&bench, call.clone(), async {}).await);
    note(&bench, BESIDE, "mine, before the end").await;
    assert_eq!(ran(job).await, changed());
    assert_eq!(described(&bench, BESIDE).await.note.as_str(), "mine, before the end");

    let job = job_of(&let_after(&bench, call, async {}).await);
    assert_eq!(ran(job).await["Ok"]["Kept"]["paths"], both);
}
