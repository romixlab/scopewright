//! The line of jobs. Each job of these tests waits on channels alone: what it tells is what the pool let it do.

use futures_channel::oneshot;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};
use sw_compute::{Count, Pool, give_way, is_computing, next_turn};

/// Work that tells its `name` as it begins, and ends once the answer is sent to or dropped.
pub(crate) fn held(pool: &Pool, name: &'static str, began: &Sender<&'static str>) -> SyncSender<()> {
    let (release, released) = sync_channel::<()>(1);
    let began = began.clone();
    let work = move || {
        began.send(name).expect("the test listens");
        released.recv().ok();
    };
    pool.run(work).expect("the pool has threads");
    release
}

/// An async job that goes on turn after turn until `stop` is set; it tells its first turn.
fn endless(pool: &Pool, stop: &Arc<AtomicBool>) -> (Receiver<()>, Receiver<()>) {
    let (began, begins) = channel();
    let (ended, ends) = channel();
    let stop = Arc::clone(stop);
    let work = async move {
        began.send(()).expect("the test listens");
        while !stop.load(Ordering::Acquire) {
            next_turn().await;
        }
        ended.send(()).expect("the test listens");
    };
    pool.spawn(Box::pin(work)).expect("the pool has threads");
    (begins, ends)
}

#[test]
fn two_threads_run_two_jobs_and_the_others_follow_in_their_order() {
    let pool = Pool::new(Count::new(2));
    let (began, begins) = channel();
    let first = held(&pool, "first", &began);
    let second = held(&pool, "second", &began);
    let third = held(&pool, "third", &began);
    let fourth = held(&pool, "fourth", &began);
    let mut two = [begins.recv().expect("one begins"), begins.recv().expect("another begins")];
    two.sort_unstable();
    assert_eq!(two, ["first", "second"], "the first two in line, side by side");
    assert_eq!(begins.try_recv(), Err(TryRecvError::Empty), "both cores are taken");
    drop(second);
    assert_eq!(begins.recv(), Ok("third"), "the next in line, while the first still runs");
    drop(first);
    assert_eq!(begins.recv(), Ok("fourth"), "and the one after it");
    drop((third, fourth));
}

#[test]
fn a_short_job_ends_while_long_ones_hold_every_core() {
    let pool = Pool::new(Count::new(2));
    let stop = Arc::new(AtomicBool::new(false));
    let long = [endless(&pool, &stop), endless(&pool, &stop)];
    for (begins, _) in &long {
        begins.recv().expect("a long job begins");
    }
    let (told, tells) = channel();
    pool.spawn(Box::pin(async move { told.send("short").expect("the test listens") }))
        .expect("the pool has threads");
    assert_eq!(tells.recv(), Ok("short"), "it got its turn: neither long job ended before");
    for (_, ends) in &long {
        assert_eq!(ends.try_recv(), Err(TryRecvError::Empty), "the long jobs go on");
    }
    stop.store(true, Ordering::Release);
    for (_, ends) in &long {
        assert_eq!(ends.recv(), Ok(()), "and end once they are stopped");
    }
}

#[test]
fn work_that_blocks_lets_a_short_job_go_first() {
    let pool = Pool::new(Count::new(1));
    let stop = Arc::new(AtomicBool::new(false));
    let (ended, ends) = channel();
    let work = {
        let stop = Arc::clone(&stop);
        move || {
            while !stop.load(Ordering::Acquire) {
                give_way();
            }
            ended.send(()).expect("the test listens");
        }
    };
    pool.run(work).expect("the pool has threads");
    let (told, tells) = channel();
    pool.run(move || told.send("short").expect("the test listens")).expect("the pool has threads");
    assert_eq!(tells.recv(), Ok("short"), "on the one core of the long work, which goes on only once it is stopped");
    stop.store(true, Ordering::Release);
    assert_eq!(ends.recv(), Ok(()));
}

#[test]
fn a_stopped_job_leaves_its_core_to_the_next() {
    let pool = Pool::new(Count::new(2));
    let (began, begins) = channel();
    let busy = held(&pool, "busy", &began);
    let stopped = held(&pool, "stopped", &began);
    begins.recv().expect("one begins");
    begins.recv().expect("another begins");
    let next = held(&pool, "next", &began);
    assert_eq!(begins.try_recv(), Err(TryRecvError::Empty), "it waits for a core");
    drop(stopped);
    assert_eq!(begins.recv(), Ok("next"), "the core of the stopped job, while the other still works");
    drop((busy, next));
}

#[test]
fn a_job_that_waits_for_its_input_takes_no_core() {
    let pool = Pool::new(Count::new(1));
    let (input, came) = oneshot::channel::<u8>();
    let (told, tells) = channel();
    let answer = told.clone();
    let follows = async move {
        answer.send(0).expect("the test listens");
        answer.send(came.await.expect("the test sends it")).expect("the test listens");
    };
    pool.spawn(Box::pin(follows)).expect("the pool has threads");
    assert_eq!(tells.recv(), Ok(0), "it began");
    pool.run(move || told.send(1).expect("the test listens")).expect("the pool has threads");
    assert_eq!(tells.recv(), Ok(1), "another job had the one core meanwhile");
    input.send(2).expect("the job waits");
    assert_eq!(tells.recv(), Ok(2), "woken, it goes on");
}

#[test]
fn a_thread_of_its_own_waits_for_its_turn() {
    let pool = Arc::new(Pool::new(Count::new(1)));
    let (began, begins) = channel();
    let busy = held(&pool, "busy", &began);
    assert_eq!(begins.recv(), Ok("busy"));
    let (own, ready) = (Arc::clone(&pool), began.clone());
    let thread = std::thread::spawn(move || {
        ready.send("ready").expect("the test listens");
        let _turn = own.enter();
        let _within = own.enter();
        assert!(is_computing(), "it has the core");
        ready.send("entered").expect("the test listens");
    });
    assert_eq!(begins.recv(), Ok("ready"));
    assert_eq!(begins.try_recv(), Err(TryRecvError::Empty), "the one core is taken");
    drop(busy);
    assert_eq!(begins.recv(), Ok("entered"));
    thread.join().expect("it ends");
    let after = held(&pool, "after", &began);
    assert_eq!(begins.recv(), Ok("after"), "its core came back once, and only once");
    drop(after);
}

#[test]
fn a_job_that_panics_gives_its_core_back() {
    let pool = Pool::new(Count::new(1));
    pool.run(|| panic!("a job of this test fails")).expect("the pool has threads");
    pool.spawn(Box::pin(async { panic!("an async job of this test fails") }))
        .expect("the pool has threads");
    let (told, tells) = channel();
    pool.run(move || told.send(()).expect("the test listens")).expect("the pool has threads");
    assert_eq!(tells.recv(), Ok(()), "the next job runs");
}

#[test]
fn a_pool_that_drops_drops_the_jobs_it_did_not_begin() {
    let pool = Pool::new(Count::new(1));
    let (began, begins) = channel();
    let busy = held(&pool, "busy", &began);
    assert_eq!(begins.recv(), Ok("busy"));
    let (told, tells) = channel::<()>();
    pool.run(move || told.send(()).expect("the test listens")).expect("the pool has threads");
    drop(pool);
    assert!(tells.recv().is_err(), "the job went without a run");
    drop(busy);
}
