//! How many tries run and wait to be read, whose they are, and when they end with their caller.

use super::modules::{WATCHED, watched};
use super::tries::{TASK, job_of};
use super::{OWN, agent, asked, bench_on, table, trying};
use crate::{Bench, TokioTasks};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, Steps as _, StepsErrorOwned, TryAnswerOwned};
use sw_api_types::{ActorKind, Face};
use sw_session_api::{JobId, JobStateOwned, Jobs as _, Session as _};
use sw_session_host::HeldTasks;
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};

/// The connection of another agent.
const OTHER: Connection = Connection(2);
/// The most tries running or kept that one agent has.
const TRIES_OF_ONE_MAX: usize = 4;
/// The most tries running or kept in all.
const TRIES_MAX: usize = 16;

/// Joins another agent on [OTHER].
pub fn join_other(bench: &Bench) -> CallContext {
    join(bench, OTHER, "other")
}

/// Joins the agent `name` on `connection`.
fn join(bench: &Bench, connection: Connection, name: &str) -> CallContext {
    let joining = Joining { name, kind: ActorKind::Agent, face: Face::Mcp, client: None };
    let now = bench.commands.clock().now();
    bench.commands.actors().join(connection, &joining, now).expect("it joins");
    CallContext::local().with_connection(ConnectionId(connection.0))
}

/// How a try that rests begins for `cx`: a job, or why not.
async fn begins(bench: &Bench, cx: CallContext) -> Value {
    let args = trying(WATCHED, "rest", table(5), &Value::Null);
    asked(bench.commands.clone(), cx, "try_step", args).await.expect("it reaches the command")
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

/// The call of a small table and a step of the app, which `tasks` of the bench hold.
fn begins_short(bench: &Bench, cx: CallContext) -> tokio::task::JoinHandle<Value> {
    let args = trying(OWN, "baseline", table(50), &Value::Null);
    let call = asked(bench.commands.clone(), cx, "try_step", args);
    tokio::spawn(async move { call.await.expect("it reaches the command") })
}

/// The work of the try that `tasks` held last, once there is one.
async fn held(tasks: &HeldTasks) -> futures_lite::future::Boxed<()> {
    for _ in 0..100 {
        if let Some(work) = tasks.take() {
            return work;
        }
        tokio::task::yield_now().await;
    }
    panic!("no step waits to run");
}

/// How many jobs the person sees.
async fn jobs_listed(bench: &Bench) -> usize {
    bench.served.session().jobs().list(&Bench::person()).await.expect("the jobs").len()
}

/// The call of a short try waits for a while, and is then answered with a job as any other.
#[tokio::test(start_paused = true)]
async fn a_short_try_that_lasts_becomes_a_job() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), Vec::new());
    let call = begins_short(&bench, Bench::agent());
    held(&tasks).await.await;
    let answer = call.await.expect("no panic");
    assert!(answer["Ok"]["Made"].is_object(), "it ended while the call waited: {answer}");
    assert_eq!(jobs_listed(&bench).await, 0, "and leaves no job");

    let call = begins_short(&bench, Bench::agent());
    // the clock moves on by itself while nothing else does
    let waited = tokio::time::timeout(std::time::Duration::from_secs(60), call).await;
    let job = job_of(&waited.expect("the call does not wait for ever").expect("no panic"));
    held(&tasks).await.await;
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let told = bench.served.data().steps().tried(&Bench::agent(), job).await;
    assert!(matches!(told, Ok(TryAnswerOwned::Made(_))), "{told:?}");
}

/// Small tries take places as large ones do, also while their calls wait.
#[tokio::test(start_paused = true)]
async fn short_tries_have_the_same_limit() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), Vec::new());
    let mut work = Vec::new();
    let mut calls = Vec::new();
    for _ in 0..TRIES_OF_ONE_MAX {
        calls.push(begins_short(&bench, Bench::agent()));
        work.push(held(&tasks).await);
    }
    assert_eq!(begins_short(&bench, Bench::agent()).await.expect("no panic")["Err"], json!("Busy"));
    for (call, work) in calls.into_iter().zip(work) {
        work.await;
        assert!(call.await.expect("no panic")["Ok"]["Made"].is_object());
    }
    let call = begins_short(&bench, Bench::agent());
    held(&tasks).await.await;
    assert!(call.await.expect("no panic")["Ok"]["Made"].is_object(), "the places are free again");
}

/// A caller that hangs up stops the step it waited for.
#[tokio::test(start_paused = true)]
async fn a_short_try_ends_with_its_call() {
    let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
    let bench = bench_on(tasks.clone(), Vec::new());
    let call = begins_short(&bench, Bench::agent());
    let work = held(&tasks).await;
    call.abort();
    assert!(call.await.is_err_and(|error| error.is_cancelled()));
    work.await;
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("the jobs");
    let states: Vec<_> = jobs.iter().map(|job| job.state.clone()).collect();
    assert_eq!(states, [JobStateOwned::Cancelled]);
}

/// A stop ends what the agent began, and so does its leaving. A stopped agent may read, but begins no try.
#[tokio::test(start_paused = true)]
async fn the_tries_of_an_agent_end_with_it() {
    for leaves in [false, true] {
        let tasks = Arc::new(HeldTasks::new(TASK, Arc::new(TokioTasks)));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let bench = bench_on(tasks.clone(), vec![watched(move |number| kept.lock().expect("one at a time").push(number))]);
        let persons = job_of(&begins(&bench, Bench::person()).await);
        let persons_work = tasks.take().expect("the step waits to run");
        let job = job_of(&begins(&bench, Bench::agent()).await);
        if leaves {
            bench.commands.actors().leave(crate::AGENT);
        } else {
            let stopped = bench.commands.actors().stop(Connection::LOCAL, Some(Bench::agent_id()));
            stopped.expect("the person stops it");
            for (module, id, rows) in [(WATCHED, "rest", 5), (OWN, "baseline", 50)] {
                let args = trying(module, id, table(rows), &Value::Null);
                let refused = asked(bench.commands.clone(), Bench::agent(), "try_step", args).await;
                let refused = refused.expect_err("a stopped agent begins none");
                assert!(refused.to_string().contains("stopped"), "{refused}");
            }
        }
        tasks.take().expect("the step waits to run").await;
        assert!(seen.lock().expect("it ended").is_empty(), "it does no work; leaves: {leaves}");
        assert_eq!(bench.ended(job).await, JobStateOwned::Cancelled, "leaves: {leaves}");
        persons_work.await;
        assert_eq!(bench.ended(persons).await, JobStateOwned::Done, "that of the person goes on");
    }
}
