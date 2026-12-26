//! A step tried: at once or as a job, on tables that fit, with settings that count.

use super::modules::{HOSTILE, WATCHED, failing, hostile, watched};
use super::{BASELINE, Does, OWN, agent, asked, asked_past_the_gate, bench_on, bench_with, number, table, trying};
use crate::{Bench, TokioTasks};
use futures_lite::future::block_on;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, OnceLock};
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, Steps as _, StepsErrorOwned, TryAnswerOwned};
use sw_api_types::{ActorKind, Face};
use sw_session_api::{JobId, JobStateOwned, Jobs as _, Session as _};
use sw_session_host::HeldTasks;
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::Permille;

/// The name of the work that runs a step.
const TASK: &str = "sw-try-step";
/// The most tries running or kept that one agent has.
const TRIES_OF_ONE_MAX: usize = 4;
/// The most tries running or kept in all.
const TRIES_MAX: usize = 16;
/// The connection of another agent.
const OTHER: Connection = Connection(2);

#[tokio::test(start_paused = true)]
async fn a_short_try_is_answered_at_once_and_keeps_nothing() {
    let bench = bench_with(Vec::new());
    let made = &agent(&bench, "try_step", trying(OWN, "baseline", table(50), &Value::Null)).await["Ok"]["Made"];
    assert!(made["kept"].as_str().is_some_and(|kept| kept.starts_with("nothing")), "{made}");
    assert_ne!(made["notes"], json!([]), "whether it settled is among the notes");
    let out = &made["tables"][0];
    assert_eq!(number(&out["rows_of"]), 0);
    assert_eq!(out["columns"][0]["says_unit"], "V");
    let replaces = &out["columns"][0]["is"]["Replaces"];
    assert_eq!(
        (number(&replaces["table"]), number(&replaces["column"])),
        (0, 1),
        "the column as the call counts it"
    );
    assert_eq!((out["rows"].as_array().map(Vec::len), number(&out["rows_left_out"])), (Some(3), 47));
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("the jobs");
    assert!(jobs.is_empty(), "no job is left of it: {jobs:?}");
}

/// The place of a column is the one of the call, also where the call names the columns in another order than the step.
#[tokio::test(start_paused = true)]
async fn the_columns_may_come_in_any_order() {
    let bench = bench_with(Vec::new());
    let usual = agent(&bench, "try_step", trying(OWN, "baseline", table(50), &Value::Null)).await;
    let mut args = trying(OWN, "baseline", table(50), &Value::Null);
    args["new"]["inputs"][0]["columns"] = json!([{"column": "y", "need": 1}, {"column": "x", "need": 0}]);
    let turned = agent(&bench, "try_step", args).await;
    let out = |answer: &Value| answer["Ok"]["Made"]["tables"][0].clone();
    assert_eq!(out(&turned)["rows"], out(&usual)["rows"]);
    assert_eq!(number(&out(&turned)["columns"][0]["is"]["Replaces"]["column"]), 0, "y comes first in this call");
}

#[tokio::test(start_paused = true)]
async fn settings_count_and_a_wrong_one_is_named() {
    let bench = bench_with(Vec::new());
    let tried = async |settings: Value| agent(&bench, "try_step", trying(OWN, "baseline", table(50), &settings)).await;
    let usual = tried(Value::Null).await;
    assert_eq!(tried(json!({BASELINE: {"stiffness": 1e5}})).await, usual, "the default given is the default");
    let stiff = tried(json!({BASELINE: {"stiffness": 1e9}})).await;
    assert!(stiff["Ok"]["Made"].is_object(), "{stiff}");
    assert_ne!(stiff["Ok"]["Made"]["tables"], usual["Ok"]["Made"]["tables"], "the setting reached the step");

    for (settings, group, field) in [
        // the step refuses the value, its type does, no such field, no such group
        (json!({BASELINE: {"stiffness": -1.0}}), BASELINE, "stiffness"),
        (json!({BASELINE: {"degree": 99}}), BASELINE, "degree"),
        (json!({BASELINE: {"stifness": 1.0}}), BASELINE, "stifness"),
        (json!({"org.example.other": {"a": 1}}), "org.example.other", ""),
    ] {
        let refused = tried(settings.clone()).await;
        let setting = &refused["Err"]["Setting"];
        assert_eq!((&setting["group"], &setting["field"]), (&json!(group), &json!(field)), "{settings}: {refused}");
        assert_ne!(setting["says_reason"], json!(""), "{settings}");
    }
    let mut args = trying(OWN, "baseline", table(50), &Value::Null);
    args["new"]["settings"] = json!("stiffness = 5");
    let refused = agent(&bench, "try_step", args).await;
    assert!(refused["Err"]["Settings"]["why"].is_string(), "{refused}");
}

/// The names of a setting may be the caller's or a module's: they stand in quotes, as its reason does.
#[test]
fn a_setting_is_named_in_quotes() {
    let refused = |field: &str| StepsErrorOwned::Setting {
        group: MaxLen::new("org.example.group".to_owned()).expect("a short text"),
        field: MaxLen::new(field.to_owned()).expect("a short text"),
        says_reason: MaxLen::new("it is below 0".to_owned()).expect("a short text"),
    };
    assert_eq!(
        refused("level").to_string(),
        r#"the setting "level" of "org.example.group" cannot be used: "it is below 0""#
    );
    assert_eq!(refused("").to_string(), r#"the settings "org.example.group" cannot be used: "it is below 0""#);
}

#[tokio::test(start_paused = true)]
async fn a_table_that_cannot_go_in_is_refused_with_its_place() {
    let bench = bench_with(Vec::new());
    let tried = async |table: Value| agent(&bench, "try_step", trying(OWN, "baseline", table, &Value::Null)).await;
    let kept = tried(json!({"Kept": {"place": "Project", "path": "data/sweep"}})).await;
    assert_eq!(kept["Err"], json!("KeptTable"));
    assert!(StepsErrorOwned::KeptTable.to_string().contains("give its columns and rows"), "it names the way out");

    let mut moments = table(5);
    moments["Given"]["columns"][0]["kind"] = json!("Time");
    moments["Given"]["columns"][0]["unit"] = json!("");
    let mut short = table(5);
    short["Given"]["rows"][2]["cells"] = json!([{"Number": 1.0}]);
    let mut texts = table(5);
    texts["Given"]["rows"][2]["cells"][1] = json!({"Text": "high"});
    let mut unnamed = table(5);
    unnamed["Given"]["columns"][1]["name"] = json!("z");
    for (what, table) in [
        ("moments of the session", moments),
        ("a short row", short),
        ("a text among numbers", texts),
        ("a column that is not there", unnamed),
        ("no rows", table(0)),
    ] {
        let refused = tried(table).await;
        let why = &refused["Err"]["Table"];
        assert_eq!(number(&why["table"]), 0, "{what}: {refused}");
        assert!(why["why"].as_str().is_some_and(|why| !why.is_empty()), "{what}: {refused}");
    }
    let none = agent(&bench, "try_step", trying(OWN, "no-such", table(5), &Value::Null)).await;
    assert_eq!(none["Err"], json!("NoSuchStep"));
}

/// Many cells are refused before a step starts, also when each table alone is small enough.
#[tokio::test(start_paused = true)]
async fn the_cells_of_all_tables_have_one_limit() {
    let bench = bench_with(Vec::new());
    let mut wide = table(6_300);
    let given = &mut wide["Given"];
    let columns: Vec<_> = (0..8)
        .map(|at| json!({"name": format!("c{at}"), "unit": "", "kind": "Number", "role": "Measured"}))
        .collect();
    given["columns"] = json!(columns);
    let row = json!({"cells": vec!["Missing"; 8]});
    given["rows"] = json!(vec![row; 6_300]);
    let input = json!({"input": 0, "table": wide, "columns": []});
    let mut args = trying(OWN, "baseline", table(1), &Value::Null);
    args["new"]["inputs"] = json!([input.clone(), input]);
    let refused = agent(&bench, "try_step", args).await;
    assert_eq!(number(&refused["Err"]["Table"]["table"]), 1, "the second is over it: {refused}");
}

/// Joins another agent on [OTHER].
fn join_other(bench: &Bench) -> CallContext {
    join(bench, OTHER, "other")
}

/// Joins the agent `name` on `connection`.
fn join(bench: &Bench, connection: Connection, name: &str) -> CallContext {
    let joining = Joining {
        name,
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let now = bench.commands.clock().now();
    bench.commands.actors().join(connection, &joining, now).expect("it joins");
    CallContext::local().with_connection(ConnectionId(connection.0))
}

/// The job of a try that runs.
fn job_of(answer: &Value) -> JobId {
    let job = &answer["Ok"]["Working"]["job"];
    serde_json::from_value::<u32>(job.clone()).map(JobId).unwrap_or_else(|_| panic!("no job: {answer}"))
}

#[tokio::test(start_paused = true)]
async fn a_program_runs_as_a_job_that_tells_how_far_it_is() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let looks: Arc<OnceLock<Box<dyn Fn() -> TryAnswerOwned + Send + Sync>>> = Arc::default();
    let (kept, look) = (seen.clone(), looks.clone());
    let module = watched(move |number| {
        let answer = look.get().expect("set before the step runs")();
        kept.lock().expect("one at a time").push((number, answer));
    });
    let bench = bench_on(tasks.clone(), vec![module]);
    let job = job_of(&agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await);
    let served = bench.served.clone();
    let look = move || block_on(async { served.data().steps().tried(&Bench::agent(), job).await }).expect("it runs");
    assert!(looks.set(Box::new(look)).is_ok());

    let other = join_other(&bench);
    let theirs = async |cx: CallContext| bench.served.data().steps().tried(&cx, job).await;
    assert!(matches!(theirs(Bench::agent()).await, Ok(TryAnswerOwned::Working { .. })));
    assert!(matches!(theirs(other.clone()).await, Err(CallError::Api(StepsErrorOwned::UnknownTry))));

    tasks.take().expect("the step waits to run").await;
    let working = |done| TryAnswerOwned::Working { job, done: Permille::new(done) };
    assert_eq!(*seen.lock().expect("it ended"), [(1, working(0)), (2, working(250))]);
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    for cx in [Bench::agent(), Bench::person()] {
        assert!(matches!(theirs(cx).await, Ok(TryAnswerOwned::Made(_))), "its caller and the person read the result");
    }
    assert!(matches!(theirs(other).await, Err(CallError::Api(StepsErrorOwned::UnknownTry))), "nobody else does");
}

#[tokio::test(start_paused = true)]
async fn a_cancel_stops_the_step_midway() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let cancels: Arc<OnceLock<Box<dyn Fn() + Send + Sync>>> = Arc::default();
    let (kept, cancel) = (seen.clone(), cancels.clone());
    let module = watched(move |number| {
        kept.lock().expect("one at a time").push(number);
        cancel.get().expect("set before the step runs")();
    });
    let bench = bench_on(tasks.clone(), vec![module]);
    let job = job_of(&agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await);
    let served = bench.served.clone();
    let cancel = move || block_on(async { served.session().jobs().cancel(&Bench::agent(), job).await }).expect("its own job");
    assert!(cancels.set(Box::new(cancel)).is_ok());
    tasks.take().expect("the step waits to run").await;
    assert_eq!(*seen.lock().expect("it ended"), [1], "it does not get to its second rest");
    assert_eq!(bench.ended(job).await, JobStateOwned::Cancelled);
    let told = bench.served.data().steps().tried(&Bench::agent(), job).await;
    assert!(matches!(told, Err(CallError::Api(StepsErrorOwned::Stopped))), "{told:?}");
}

/// The stop reaches a program in the middle of a call, which then fails: the try was stopped, the step did not fail.
#[tokio::test(start_paused = true)]
async fn a_cancel_in_the_middle_of_a_call_is_no_failure() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let cancels: Arc<OnceLock<Box<dyn Fn() + Send + Sync>>> = Arc::default();
    let cancel = cancels.clone();
    let module = failing(move || {
        if let Some(cancel) = cancel.get() {
            cancel();
        }
    });
    let bench = bench_on(tasks.clone(), vec![module]);
    let begin = async || job_of(&agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await);
    let failed = begin().await;
    tasks.take().expect("the step waits to run").await;
    assert!(matches!(bench.ended(failed).await, JobStateOwned::Failed { .. }), "without a stop it failed");

    let job = begin().await;
    let served = bench.served.clone();
    let cancel = move || block_on(async { served.session().jobs().cancel(&Bench::agent(), job).await }).expect("its own job");
    assert!(cancels.set(Box::new(cancel)).is_ok());
    tasks.take().expect("the step waits to run").await;
    assert_eq!(bench.ended(job).await, JobStateOwned::Cancelled);
    let told = bench.served.data().steps().tried(&Bench::agent(), job).await;
    assert!(matches!(told, Err(CallError::Api(StepsErrorOwned::Stopped))), "{told:?}");
}

#[tokio::test(start_paused = true)]
async fn a_step_that_panics_ends_its_try() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), vec![failing(|| panic!("a fault of the step"))]);
    let job = job_of(&agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await);
    let ran = tokio::spawn(tasks.take().expect("the step waits to run")).await;
    assert!(ran.is_err_and(|error| error.is_panic()));
    assert!(matches!(bench.ended(job).await, JobStateOwned::Failed { .. }), "the job does not run for ever");
    let told = bench.served.data().steps().tried(&Bench::agent(), job).await;
    let Err(CallError::Api(StepsErrorOwned::Step { says_reason })) = told else {
        panic!("it says why: {told:?}")
    };
    assert!(says_reason.contains("broke off"), "{}", says_reason.as_str());
}

/// The list of jobs is read as the app's words, so it holds none of the module's.
#[tokio::test(start_paused = true)]
async fn a_job_that_failed_says_so_in_the_words_of_the_app() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), vec![hostile(Does::Refuses, |_| {})]);
    let job = job_of(&agent(&bench, "try_step", trying(HOSTILE, "pose", table(5), &Value::Null)).await);
    tasks.take().expect("the step waits to run").await;
    let JobStateOwned::Failed { error } = bench.ended(job).await else {
        panic!("it fails")
    };
    assert!(error.contains("data.steps.tried") && !error.contains("Ignore"), "{}", error.as_str());
}

#[tokio::test(start_paused = true)]
async fn tries_that_wait_have_a_limit() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), vec![watched(|_| {})]);
    let begin = async || agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await;
    let mut jobs = Vec::new();
    let refused = loop {
        let answer = begin().await;
        if answer.get("Err").is_some() {
            break answer;
        }
        jobs.push(job_of(&answer));
        assert!(jobs.len() < 100, "no limit");
    };
    assert_eq!(refused["Err"], json!("Busy"));
    // the piece held last is that of the last try
    tasks.take().expect("a step waits to run").await;
    assert_eq!(bench.ended(*jobs.last().expect("some run")).await, JobStateOwned::Done);
    assert!(begin().await["Ok"]["Working"].is_object(), "one that ended makes room");
}

/// The try that began first may end last: its result is the newest, and others make room.
#[tokio::test(start_paused = true)]
async fn the_result_that_came_first_makes_room() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), vec![watched(|_| {})]);
    let begin = async || job_of(&agent(&bench, "try_step", trying(WATCHED, "rest", table(5), &Value::Null)).await);
    let slow = begin().await;
    let slow_work = tasks.take().expect("the step waits to run");
    let mut quick = Vec::new();
    for _ in 1..TRIES_OF_ONE_MAX {
        quick.push(begin().await);
        tasks.take().expect("the step waits to run").await;
    }
    slow_work.await;
    begin().await;
    let tried = async |job: JobId| bench.served.data().steps().tried(&Bench::agent(), job).await;
    assert!(matches!(tried(slow).await, Ok(TryAnswerOwned::Made(_))), "it ended a moment ago");
    assert!(
        matches!(tried(quick[0]).await, Err(CallError::Api(StepsErrorOwned::UnknownTry))),
        "this one ended first"
    );
}

/// How a try that rests begins for `cx`: a job, or why not.
async fn begins(bench: &Bench, cx: CallContext) -> Value {
    let args = trying(WATCHED, "rest", table(5), &Value::Null);
    asked(bench.commands.clone(), cx, "try_step", args).await.expect("it reaches the command")
}

/// One agent takes no place of another, and all agents together none of those kept for the person.
#[tokio::test(start_paused = true)]
async fn each_agent_has_a_share_of_the_tries_and_the_person_a_part() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks, vec![watched(|_| {})]);
    let agents = [
        Bench::agent(),
        join_other(&bench),
        join(&bench, Connection(3), "third"),
        join(&bench, Connection(4), "fourth"),
    ];
    let mut run = 0;
    for (at, cx) in agents.into_iter().enumerate() {
        let mut own = 0;
        while begins(&bench, cx).await["Ok"]["Working"].is_object() {
            own += 1;
            assert!(own <= TRIES_OF_ONE_MAX, "agent {at} has more than its share");
        }
        run += own;
        assert!(at == 3 || own == TRIES_OF_ONE_MAX, "agent {at} has its share: {own}");
    }
    assert!(run < TRIES_MAX, "a part is left");
    for _ in run..TRIES_MAX {
        assert!(begins(&bench, Bench::person()).await["Ok"]["Working"].is_object(), "it is the person's");
    }
    assert_eq!(begins(&bench, Bench::person()).await["Err"], json!("Busy"));
}

/// Whoever begins many tries loses its own answers for them, not those of others.
#[tokio::test(start_paused = true)]
async fn the_answers_of_others_stay() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), vec![watched(|_| {})]);
    let other = join_other(&bench);
    let mut kept = Vec::new();
    for cx in [other, Bench::person()] {
        kept.push((cx, job_of(&begins(&bench, cx).await)));
        tasks.take().expect("the step waits to run").await;
    }
    for _ in 0..2 * TRIES_MAX {
        job_of(&begins(&bench, Bench::agent()).await);
        tasks.take().expect("the step waits to run").await;
    }
    for (cx, job) in kept {
        let told = bench.served.data().steps().tried(&cx, job).await;
        assert!(matches!(told, Ok(TryAnswerOwned::Made(_))), "{told:?}");
    }
}

/// A table that is not what the step takes is named with what is wrong, and no program starts for it.
#[tokio::test(start_paused = true)]
async fn what_the_step_does_not_take_is_refused_before_a_start() {
    let started = Arc::new(Mutex::new(0));
    let told = started.clone();
    let bench = bench_with(vec![hostile(Does::Finds, move |_| *told.lock().expect("one at a time") += 1)]);
    let mut texts = table(1);
    texts["Given"]["columns"][1] = json!({"name": "y", "unit": "", "kind": "Text", "role": "Label"});
    texts["Given"]["rows"][0]["cells"][1] = json!({"Text": "high"});
    let mut unnamed = table(5);
    unnamed["Given"]["name"] = json!("");
    let both = json!([{"column": "x", "need": 0}, {"column": "y", "need": 1}]);
    let input = |input: u16, table: Value, columns: Value| json!({"input": input, "table": table, "columns": columns});
    for (inputs, table, why) in [
        (json!([]), 0, "input 0 of the step takes 1 tables, and 0 are given"),
        (
            json!([input(0, table(5), both.clone()), input(0, table(5), both.clone())]),
            1,
            "takes 1 tables, and 2 are given",
        ),
        (json!([input(1, table(5), both.clone())]), 0, "the step has no input 1"),
        (
            json!([input(0, table(5), json!([{"column": "x", "need": 0}]))]),
            0,
            "need 1 takes 1 columns, and 0 are given",
        ),
        (json!([input(0, table(5), json!([{"column": "x", "need": 7}]))]), 0, "the input has no need 7"),
        (
            json!([input(0, table(5), json!([{"column": "x", "need": 0}, {"column": "x", "need": 1}]))]),
            0,
            "the column x goes in twice",
        ),
        (json!([input(0, texts, both.clone())]), 0, "need 1 takes numbers, and the column y holds"),
        (json!([input(0, unnamed, both.clone())]), 0, "its name is blank"),
    ] {
        let mut args = trying(HOSTILE, "pose", super::table(1), &Value::Null);
        args["new"]["inputs"] = inputs;
        let refused = agent(&bench, "try_step", args).await;
        let said = &refused["Err"]["Table"];
        assert!(said["why"].as_str().is_some_and(|said| said.contains(why)), "{why}: {refused}");
        assert_eq!(number(&said["table"]), table, "{why}");
    }
    assert_eq!(*started.lock().expect("all ended"), 0, "no program starts for it");
}

/// What it is sent may leave this PC. The person's own call is not held.
#[tokio::test(start_paused = true)]
async fn a_program_with_the_network_asks_the_person_first() {
    let bench = bench_with(vec![hostile(Does::Finds, |_| {}).with_network(true)]);
    let args = || trying(HOSTILE, "pose", table(5), &Value::Null);
    let call = tokio::spawn(asked(bench.commands.clone(), Bench::agent(), "try_step", args()));
    let pending = bench.pending().await;
    assert_eq!(pending.len(), 1);
    assert!(!call.is_finished(), "nothing is sent before the answer");
    bench.approve_next().await;
    let answer = call.await.expect("no panic").expect("allowed");
    assert!(answer["Ok"]["Made"].is_object(), "{answer}");

    let own = agent(&bench, "try_step", trying(OWN, "baseline", table(50), &Value::Null)).await;
    assert!(own["Ok"]["Made"].is_object(), "a step of the app sends nothing, so nobody is asked");
    let persons = asked(bench.commands.clone(), Bench::person(), "try_step", args()).await.expect("not held");
    assert!(persons["Ok"]["Made"].is_object(), "{persons}");
}

/// The program that was allowed with the network after the call was judged gets nothing of it.
#[tokio::test(start_paused = true)]
async fn a_program_gets_no_table_that_was_judged_to_stay_here() {
    let started = Arc::new(Mutex::new(0));
    let told = started.clone();
    let module = hostile(Does::Finds, move |_| *told.lock().expect("one at a time") += 1);
    let args = || trying(HOSTILE, "pose", table(5), &Value::Null);
    let bench = bench_with(vec![module.clone().with_network(true)]);
    let refused = asked_past_the_gate(bench.commands.clone(), Bench::agent(), "try_step", args()).await;
    let refused = refused.expect_err("nobody judged it as one that sends the table away");
    assert!(refused.to_string().contains("got the network"), "{refused}");
    assert_eq!(*started.lock().expect("all ended"), 0);

    let bench = bench_with(vec![module]);
    let answer = asked_past_the_gate(bench.commands.clone(), Bench::agent(), "try_step", args()).await;
    assert!(answer.expect("it sends nothing")["Ok"]["Made"].is_object());
}

/// A part of the programs that run at once is kept for the person, so each start says for whom it is.
#[tokio::test(start_paused = true)]
async fn a_program_is_started_for_the_one_who_asks() {
    use sw_modules::StartedBy;
    let started = Arc::new(Mutex::new(Vec::new()));
    let told = started.clone();
    let bench = bench_with(vec![hostile(Does::Finds, move |by| told.lock().expect("one at a time").push(by))]);
    for cx in [Bench::agent(), Bench::person()] {
        let args = trying(HOSTILE, "pose", table(5), &Value::Null);
        asked(bench.commands.clone(), cx, "try_step", args).await.expect("it reaches the command");
    }
    assert_eq!(*started.lock().expect("both ended"), [StartedBy::Other, StartedBy::Person]);
}
