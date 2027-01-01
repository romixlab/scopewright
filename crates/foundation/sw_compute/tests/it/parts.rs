//! The parts of one piece, spread over the cores that are free.

use crate::order::held;
use std::collections::BTreeSet;
use std::sync::mpsc::{channel, sync_channel};
use std::sync::{Arc, Barrier, Mutex};
use sw_compute::{Count, Pool};

#[test]
fn every_part_is_done_once() {
    for threads in [1, 2, 5] {
        let pool = Pool::new(Count::new(threads));
        let mut cells = vec![0_u32; 100];
        pool.for_each(cells.iter_mut().collect(), |cell: &mut u32| *cell += 1);
        assert!(cells.iter().all(|cell| *cell == 1), "{threads} threads: {cells:?}");
        pool.for_each(Vec::<u8>::new(), |_| panic!("there is no part"));
    }
}

#[test]
fn two_parts_of_a_job_run_side_by_side_on_two_threads() {
    let pool = Arc::new(Pool::new(Count::new(2)));
    let (told, tells) = channel();
    let own = Arc::clone(&pool);
    let work = move || {
        let both = Barrier::new(2);
        let threads = Mutex::new(Vec::new());
        own.for_each(vec![0_u8, 1], |_| {
            // each waits until the other is there too
            both.wait();
            threads.lock().expect("no part fails").push(std::thread::current().id());
        });
        told.send(threads.into_inner().expect("no part fails")).expect("the test listens");
    };
    pool.run(work).expect("the pool has threads");
    let threads = tells.recv().expect("the job ends");
    assert_eq!(threads.len(), 2, "two parts");
    assert_ne!(threads.first(), threads.last(), "a thread for each");
}

#[test]
fn parts_take_no_core_of_another_job() {
    let pool = Arc::new(Pool::new(Count::new(2)));
    let (began, begins) = channel();
    let busy = held(&pool, "busy", &began);
    assert_eq!(begins.recv(), Ok("busy"));
    let (told, tells) = sync_channel(1);
    let own = Arc::clone(&pool);
    let work = move || {
        let threads = Mutex::new(Vec::new());
        own.for_each((0..50_u8).collect(), |_| threads.lock().expect("no part fails").push(std::thread::current().id()));
        told.send((std::thread::current().id(), threads.into_inner().expect("no part fails")))
            .expect("the test listens");
    };
    pool.run(work).expect("the pool has threads");
    let (job, parts) = tells.recv().expect("the job ends");
    assert_eq!(parts.len(), 50);
    assert!(parts.iter().all(|thread| *thread == job), "the other core works for another job");
    drop(busy);
}

#[test]
fn a_part_that_panics_fails_its_job_alone() {
    let pool = Arc::new(Pool::new(Count::new(2)));
    let (told, tells) = channel::<()>();
    let own = Arc::clone(&pool);
    let work = move || {
        own.for_each(vec![1_u8, 2, 3], |part| assert!(part != 2, "a part of this test fails"));
        told.send(()).expect("the test listens");
    };
    pool.run(work).expect("the pool has threads");
    assert!(tells.recv().is_err(), "the job ended with its part");
    let done = Mutex::new(BTreeSet::new());
    pool.for_each(vec![1_u8, 2, 3], |part| {
        done.lock().expect("no part fails").insert(part);
    });
    assert_eq!(done.into_inner().expect("no part fails").len(), 3, "the pool goes on");
}
