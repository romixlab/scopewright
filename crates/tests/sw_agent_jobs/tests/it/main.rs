//! The counter itself, with an agent without a model: a job is done by the start text as it is, and not by a broken one.
//! The bench, the socket, the bridge and the log are those of a real run.

mod by_hand;
mod left_over;

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use sw_agent_jobs::jobs::{self, Job};
use sw_agent_jobs::{Failed, Order, Ran, Stop, run};
use sw_guide::START;

/// Runs the job `error-link` with the scripted agent, with `start` in place of the guide's start text when given.
fn ran(folder: &Path, start: Option<&str>) -> Result<Ran, Failed> {
    let start = start.map(|text| {
        let file = folder.join("start.md");
        std::fs::write(&file, text).expect("the start text written");
        file
    });
    let jobs: Vec<&'static Job> = jobs::all().filter(|job| job.name == "error-link").collect();
    let order = Order {
        agent: PathBuf::from(env!("CARGO_BIN_EXE_scripted_agent")),
        model: "none".to_owned(),
        start,
        bridge: PathBuf::from(env!("CARGO_BIN_EXE_sw_agent_jobs")),
        programs: PathBuf::new(),
        logs: folder.join("logs"),
        at_once: NonZeroUsize::MIN,
        step: Duration::from_millis(1),
        stop: Stop::never(),
    };
    Ok(run(&jobs, 1, &order, &|_line| {})?.remove(0))
}

#[test]
fn a_job_is_done_by_the_start_text_and_not_by_a_broken_one() {
    let folder = tempfile::tempdir().expect("a folder");
    let whole = ran(folder.path(), None).expect("it runs");
    assert_eq!(
        (whole.missing.as_deref(), whole.counted.calls, whole.counted.refused),
        (None, 4, 0),
        "{:?}",
        whole.counted
    );

    let told = "gives a link for your answer: topic `views`";
    assert!(START.contains(told), "the start text says where to read how to link");
    let broken = START.replace(told, "gives a link for your answer: topic `linking`");
    let failed = ran(folder.path(), Some(&broken)).expect("it runs");
    assert_eq!(failed.missing.as_deref(), Some("the answer does not say 7"));
    assert_eq!(
        (failed.counted.calls, failed.counted.refused),
        (1, 1),
        "the topic that does not exist is counted as refused"
    );
}
