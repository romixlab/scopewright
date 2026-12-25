//! A spill on a task of its own (PLAT-30): the session answers while the store moves, one spill runs at a time, a save
//! waits for it, and a project closed meanwhile drops the folder it spilled to.

use crate::project::{at, scratch};
use crate::session::cycle;
use crate::{Bench, TokioTasks};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::SPILL_TASK;
use sw_session_api::{JobStateOwned, Jobs as _, KeptOwned, Project as _, Session as _, SpillWhy};
use sw_session_host::HeldTasks;
use tokio::task::JoinHandle;

/// Steps the test runtime takes at most for a call to reach a state.
const STEPS_MAX: usize = 64;

/// Polls `work` once; whether it ended.
fn step(work: &mut Pin<Box<dyn Future<Output = ()> + Send>>) -> bool {
    futures_lite::future::block_on(futures_lite::future::poll_once(work.as_mut())).is_some()
}

/// A bench whose spills `tasks` holds, its session with data in RAM, and a spill of it called.
async fn spilling() -> (Bench, Arc<HeldTasks>, JoinHandle<bool>) {
    let tasks = Arc::new(HeldTasks::new(SPILL_TASK, Arc::new(TokioTasks)));
    let bench = Bench::on_files_on(tasks.clone());
    cycle(&bench).await;
    let call = spill(&bench);
    (bench, tasks, call)
}

/// A call of `session.project.spill` on the bench, whether it answered fine.
fn spill(bench: &Bench) -> JoinHandle<bool> {
    let served = bench.served.clone();
    tokio::spawn(async move { served.session().project().spill(&Bench::person()).await.is_ok() })
}

/// Lets the runtime go on until `tasks` holds a spill's copy, and takes it.
async fn until_held(tasks: &HeldTasks) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    for _ in 0..STEPS_MAX {
        if let Some(work) = tasks.take() {
            return work;
        }
        tokio::task::yield_now().await;
    }
    panic!("no spill on a task of its own within {STEPS_MAX} steps");
}

/// Lets the runtime go on for [STEPS_MAX] steps.
async fn steps() {
    for _ in 0..STEPS_MAX {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_spill_copies_on_a_task_of_its_own_while_the_session_answers() {
    let (bench, tasks, call) = spilling().await;
    let mut work = until_held(&tasks).await;
    let session = bench.served.session();
    let cx = Bench::person();
    let current = session.project().storage(&cx).await.expect("the session answers while it spills");
    assert_eq!(current.kept, KeptOwned::Memory, "not moved yet");
    assert!(scratch(&bench).is_empty(), "nothing written before the copy runs");
    let again = spill(&bench);
    steps().await;
    assert!(!again.is_finished(), "a second spill waits for the one that runs");
    assert!(!call.is_finished(), "the call answers once the store moved");

    while !step(&mut work) {}
    assert!(call.await.expect("the call ends"), "spilled");
    assert!(again.await.expect("the call ends"), "the second finds the store moved");
    assert!(tasks.take().is_none(), "one spill");
    let [folder] = scratch(&bench).try_into().expect("one scratch folder");
    let current = session.project().storage(&cx).await.expect("the one session");
    let KeptOwned::Spilled { path, spill: Some(note) } = current.kept else {
        panic!("spilled with a note")
    };
    assert_eq!(path, at(&folder), "the session says where it lies");
    assert_eq!(note.why, SpillWhy::Asked, "spilled by session.project.spill");
}

#[tokio::test(start_paused = true)]
async fn a_save_waits_for_the_spill_that_runs() {
    let (bench, tasks, call) = spilling().await;
    let mut work = until_held(&tasks).await;
    let file = bench.root.path().join("bench.wwt");
    let served = bench.served.clone();
    let to = at(&file);
    let save = tokio::spawn(async move { served.session().project().save_as(&Bench::person(), to).await });
    steps().await;
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("listed").into_inner();
    let job = jobs.iter().find(|job| job.path.as_str() == "session.project.save_as").expect("the save is a job");
    assert_eq!(job.state, JobStateOwned::Running, "{job:?}");
    assert!(!save.is_finished() && !file.exists(), "the save waits for the spill");

    while !step(&mut work) {}
    assert!(call.await.expect("the call ends"), "spilled");
    save.await.expect("the call ends").expect("saved");
    assert!(file.is_file() && scratch(&bench).is_empty(), "moved on into the file, the scratch file gone");
}

#[tokio::test(start_paused = true)]
async fn a_project_closed_during_a_spill_drops_its_folder() {
    let (bench, tasks, call) = spilling().await;
    let mut work = until_held(&tasks).await;
    let session = bench.served.session();
    let cx = Bench::person();
    session.project().discard_and_close(&cx).await.expect("closed while it spills");

    while !step(&mut work) {}
    assert!(call.await.expect("the call ends"), "the call answers fine");
    assert!(scratch(&bench).is_empty(), "the folder spilled to went with the project");
    let current = session.project().storage(&cx).await.expect("a new session");
    assert_eq!(current.kept, KeptOwned::Memory, "the new untitled project lies in RAM");
}
