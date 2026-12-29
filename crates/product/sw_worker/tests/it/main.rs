//! The worker's program, started as the app starts it.

mod import;
mod misbehaving;
mod readers;
mod scripts;
mod sounds;

use std::path::Path;
use sw_link::{ANSWER_MAX, WorkOwned, Worker, WorkerError};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

pub(crate) const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_worker");

fn garbage() -> WorkOwned {
    let item = MaxLen::new(vec![0xff; 3]).expect("a short item");
    WorkOwned::Item { port: 0, start: Nanos::new(1), end: Nanos::new(1), item }
}

#[test]
fn every_decoder_runs_in_a_process_and_outlives_a_bad_item() {
    for kind in sw_worker::DECODERS {
        let id = kind.about.id.clone();
        let mut worker = Worker::start(Path::new(PROGRAM), (&id, &kind.params().initial), ANSWER_MAX).expect("the worker starts");
        for _ in 0..2 {
            let step = worker.feed(vec![garbage()]).expect("a bad item is no crash");
            assert!(step.puts.is_empty(), "{id} makes nothing of it");
        }
        worker.finish().expect("it ends well");
    }
}

#[test]
fn a_decoder_the_worker_lacks_is_refused_with_its_name() {
    let refused = Worker::start(Path::new(PROGRAM), ("morse", &[]), ANSWER_MAX).expect_err("no such decoder");
    let WorkerError::Refused(why) = refused else {
        panic!("a refusal: {refused:?}")
    };
    assert!(why.contains("morse"), "{why}");
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let missing = Path::new(PROGRAM).with_file_name("no_such_worker");
    assert!(
        matches!(Worker::start(&missing, ("usb-pd", &[]), ANSWER_MAX), Err(WorkerError::Start(_))),
        "nothing runs"
    );
}
