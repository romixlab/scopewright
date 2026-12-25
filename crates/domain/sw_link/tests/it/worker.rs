//! A worker process whose decoder misbehaves: the host stops it and says why.

use crate::item;
use std::path::Path;
use sw_link::{ANSWER_MAX, Worker, WorkerError};
use sw_process::Death;
use ww_si::Millis;

const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_bad_worker");

fn worker(patience: Millis<u32>) -> Worker {
    Worker::start(Path::new(PROGRAM), ("bad", &[]), patience).expect("the worker starts")
}

/// Why the worker fails on the item `what`, after one it takes.
fn failure(patience: Millis<u32>, what: &[u8]) -> WorkerError {
    let mut worker = worker(patience);
    assert_eq!(worker.feed(vec![item(1, b"good")]).expect("it takes that").puts.len(), 1);
    worker.feed(vec![item(2, what)]).expect_err("it fails")
}

#[test]
fn a_crash_ends_the_worker_and_is_told() {
    let error = failure(ANSWER_MAX, b"crash");
    assert!(matches!(error, WorkerError::Ended(Death::Panic(_))), "{error:?}");
    assert_eq!(error.to_string(), "the decoder crashed");
}

#[test]
fn a_crash_while_the_decoder_is_made_is_told() {
    let error = Worker::start(Path::new(PROGRAM), ("bad", &[1]), ANSWER_MAX).expect_err("it crashes");
    assert!(matches!(error, WorkerError::Ended(Death::Panic(_))), "{error:?}");
}

#[test]
fn a_decoder_that_hangs_is_stopped_with_the_time_it_was_given() {
    let error = failure(Millis::new(3_000), b"hang");
    assert!(matches!(error, WorkerError::Hangs { .. }), "{error:?}");
    assert_eq!(error.to_string(), "the decoder hangs: no answer for 3s");
}

#[test]
fn a_decoder_that_floods_is_stopped_with_the_reason() {
    let error = failure(ANSWER_MAX, b"flood");
    let WorkerError::Refused(why) = error else {
        panic!("a refusal: {error:?}")
    };
    assert!(why.contains("wrote too much"), "{why}");
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn a_decoder_that_fills_its_memory_is_ended_with_the_reason() {
    let error = failure(ANSWER_MAX, b"fill");
    assert!(matches!(error, WorkerError::Ended(Death::Memory)), "{error:?}");
    assert_eq!(error.to_string(), "the decoder crashed: it ran out of memory");
}
