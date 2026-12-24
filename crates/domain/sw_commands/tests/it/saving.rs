//! A save as a job of the session (PLAT-8): it runs on a task of its own while the session answers, shows in
//! `session.jobs.list`, runs one at a time and to its end, and a copy of a project on disk keeps what was written
//! meanwhile.

use crate::project::{at, wrong_state};
use crate::session::cycle;
use crate::{Bench, TokioTasks};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::SAVE_TASK;
use sw_session_api::{JobInfoOwned, JobStateOwned, Jobs as _, Project as _, Session as _};
use sw_session_host::HeldTasks;

/// Steps the test runtime takes at most for a call to reach a state.
const STEPS_MAX: usize = 64;

/// Background work on the test's runtime, a save's held until the test runs it step by step.
fn held_saves() -> Arc<HeldTasks> {
    Arc::new(HeldTasks::new(SAVE_TASK, Arc::new(TokioTasks)))
}

/// Polls `work` once; whether it ended.
fn step(work: &mut Pin<Box<dyn Future<Output = ()> + Send>>) -> bool {
    futures_lite::future::block_on(futures_lite::future::poll_once(work.as_mut())).is_some()
}

/// The save jobs of the bench's session.
async fn saves(bench: &Bench) -> Vec<JobInfoOwned> {
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("listed").into_inner();
    jobs.into_iter().filter(|job| job.path.as_str().starts_with("session.project.save")).collect()
}

/// Lets the runtime go on until `bench` lists a save job.
async fn until_listed(bench: &Bench) -> JobInfoOwned {
    for _ in 0..STEPS_MAX {
        if let Some(job) = saves(bench).await.pop() {
            return job;
        }
        tokio::task::yield_now().await;
    }
    panic!("no save job within {STEPS_MAX} steps");
}

#[tokio::test(start_paused = true)]
async fn a_save_runs_as_a_job_while_the_session_answers() {
    let tasks = held_saves();
    let bench = Bench::on_files_on(tasks.clone());
    cycle(&bench).await;
    let file = bench.root.path().join("bench.wwt");
    let served = bench.served.clone();
    let to = at(&file);
    let call = tokio::spawn(async move { served.session().project().save_as(&Bench::person(), to).await });

    let job = until_listed(&bench).await;
    assert_eq!((job.path.as_str(), &job.state), ("session.project.save_as", &JobStateOwned::Running), "{job:?}");
    let session = bench.served.session();
    let cx = Bench::person();
    let current = session.current(&cx).await.expect("the session answers while it saves");
    assert_eq!(current.path, None, "not saved yet");
    assert!(!file.exists(), "nothing written before the job runs");
    assert!(wrong_state(&session.project().save(&cx).await), "one save at a time");
    assert!(wrong_state(&session.project().discard_and_close(&cx).await), "no close while a save runs");
    assert!(wrong_state(&session.jobs().cancel(&cx, job.id).await), "a save runs to its end");

    let mut work = tasks.take().expect("a save is held");
    while !step(&mut work) {}
    call.await.expect("the call ends").expect("saved");
    let job = saves(&bench).await.pop().expect("the job stays listed");
    assert_eq!(job.state, JobStateOwned::Done, "{job:?}");
    let current = session.current(&cx).await.expect("the one session");
    assert_eq!((current.path, current.unsaved), (Some(at(&file)), false));
    assert!(file.exists(), "the project lies in its file");
}

#[tokio::test(start_paused = true)]
async fn a_copy_saved_under_a_new_name_keeps_an_act_made_while_it_copied() {
    let tasks = held_saves();
    let bench = Bench::on_files_on(tasks.clone());
    let session = bench.served.session();
    let cx = Bench::person();
    cycle(&bench).await;
    let first = bench.root.path().join("first.wwt");
    let save = |to| {
        let served = bench.served.clone();
        tokio::spawn(async move { served.session().project().save_as(&Bench::person(), to).await })
    };
    let call = save(at(&first));
    until_listed_running(&bench).await;
    let mut work = tasks.take().expect("a save is held");
    while !step(&mut work) {}
    call.await.expect("the call ends").expect("saved");
    session.project().close(&cx).await.expect("saved");
    session.open(&cx, at(&first)).await.expect("opened");

    let second = bench.root.path().join("second.wwt");
    let call = save(at(&second));
    until_listed_running(&bench).await;
    let mut work = tasks.take().expect("a save is held");
    let mut phase = String::new();
    while phase != "opening the copy" {
        assert!(!step(&mut work), "the copy opens after it is made");
        phase = saves(&bench).await.pop().expect("listed").phase.as_str().to_owned();
    }
    cycle(&bench).await;
    while !step(&mut work) {}
    call.await.expect("the call ends").expect("copied");

    let current = session.current(&cx).await.expect("the one session");
    assert_eq!((current.path, current.unsaved), (Some(at(&second)), false), "the session goes on in the copy");
    assert_eq!(bench.acts().await.len(), 2, "the act made during the copy is in the copy");
}

/// Lets the runtime go on until `bench` lists a save job that runs.
async fn until_listed_running(bench: &Bench) {
    for _ in 0..STEPS_MAX {
        if saves(bench).await.iter().any(|job| job.state == JobStateOwned::Running) {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("no running save job within {STEPS_MAX} steps");
}
