//! The size of the pool, changed while it works, and the priority of its threads.

use crate::order::held;
use std::sync::mpsc::{TryRecvError, channel};
use sw_compute::{Count, Pool, THREADS_MAX};

#[test]
fn more_threads_take_what_waits_at_once() {
    let pool = Pool::new(Count::new(1));
    let (began, begins) = channel();
    let first = held(&pool, "first", &began);
    let second = held(&pool, "second", &began);
    assert_eq!(begins.recv(), Ok("first"));
    assert_eq!(begins.try_recv(), Err(TryRecvError::Empty), "one core");
    pool.set_threads(Count::new(2));
    assert_eq!(begins.recv(), Ok("second"), "the first still runs");
    drop((first, second));
}

#[test]
fn fewer_threads_take_no_new_job_until_enough_ended() {
    let pool = Pool::new(Count::new(2));
    let (began, begins) = channel();
    let first = held(&pool, "first", &began);
    let second = held(&pool, "second", &began);
    begins.recv().expect("one begins");
    begins.recv().expect("another begins");
    pool.set_threads(Count::new(1));
    let third = held(&pool, "third", &began);
    let fourth = held(&pool, "fourth", &began);
    drop(first);
    assert_eq!(begins.try_recv(), Err(TryRecvError::Empty), "the second has the one core there is now");
    drop(second);
    assert_eq!(begins.recv(), Ok("third"));
    assert_eq!(begins.try_recv(), Err(TryRecvError::Empty), "one at a time");
    drop(third);
    assert_eq!(begins.recv(), Ok("fourth"));
    drop(fourth);
}

#[test]
fn a_pool_has_at_least_one_thread_and_not_too_many() {
    let pool = Pool::new(Count::new(0));
    assert_eq!(pool.threads().get(), 1);
    pool.set_threads(Count::new(u32::MAX));
    assert_eq!(pool.threads(), THREADS_MAX);
}

/// Another thread of the process, such as the one that writes a recording, keeps its priority.
#[cfg(target_os = "linux")]
#[test]
fn only_the_threads_of_the_pool_are_nicer() {
    let nice = || rustix::process::getpriority_process(None).expect("every thread has one");
    let before = nice();
    let pool = Pool::new(Count::new(2));
    let (told, tells) = channel();
    pool.run(move || told.send(nice()).expect("the test listens")).expect("the pool has threads");
    let computes = tells.recv().expect("the job runs");
    assert!(computes >= 10, "a thread that computes has a nice value of 10 or more, not {computes}");
    assert_eq!(nice(), before, "the thread that asked keeps its own");
}
