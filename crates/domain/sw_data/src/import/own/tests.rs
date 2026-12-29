//! The app's own readers over a real link, called without an import around them.

use super::{Ends, Own, Process};
use crate::import::error::ImportError;
use crate::import::played::{Played, Player};
use core::ops::ControlFlow;
use eventfull_reader_api::ReaderModule as _;
use eventfull_table_api::{JobErrorOwned, JobId};
use futures_lite::future::block_on;
use std::sync::Arc;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

/// The readers of the app, served on a thread.
fn own() -> Own {
    let player: Player = Arc::new(|hears, says| {
        eventfull_table_program::serve_readers_over(sw_readers::built_in(), hears, says, || Ok(())).ok();
    });
    let (played, from, to) = Played::start(&player).expect("pipes");
    let shape = sw_readers::built_in().shape().expect("it describes itself");
    let pipes = || sw_process::on_runtime(to, from);
    let started = Own::over((Process::Played(played), pipes), &shape, sw_link::ANSWER_MAX, &|| ControlFlow::Continue(()));
    started.expect("nobody stops it").expect("it starts")
}

#[test]
fn the_readers_of_the_app_answer_every_call_after_one_they_refuse() {
    let (own, cx) = (own(), CallContext::local());
    for _ in 0..2 {
        let refused = block_on(own.take(&cx, JobId(7))).expect_err("there is no such job");
        assert_eq!(refused.into_api().ok(), Some(JobErrorOwned::NoJob));
    }
    block_on(own.cancel(&cx, JobId(7))).expect("a job that is not there is no error");
    assert!(own.program().said().is_empty());
}

#[test]
fn a_call_on_a_closed_link_is_told_by_what_closed_it() {
    let ends = || {
        let player: Player = Arc::new(|hears, says| drop((hears, says)));
        let (played, _from, _to) = Played::start(&player).expect("pipes");
        Ends::of(Process::Played(played))
    };
    let why = |ends: &Ends| {
        let failed = ends.failed(Error::from(wire_weaver_client::Error::Disconnected));
        let cause = failed.into_cause().expect("it has a cause");
        *cause.downcast::<ImportError>().expect("an error of the import")
    };
    // the process is still there, so the link closed over what it said
    assert!(matches!(why(&ends()), ImportError::Nonsense(_)));
    // the process closed its pipes
    let left = ends();
    left.seen.closed();
    assert!(matches!(why(&left), ImportError::Gone { .. }));
}
