//! `query`, `execute` and `batch`: each call runs as the session's own agent, through the gate.

use crate::{Bench, cycle};
use serde_json::json;

#[tokio::test(start_paused = true)]
async fn the_session_is_its_own_agent() {
    let bench = Bench::new().await;
    let me = bench.ok("query", json!({ "path": "actors.me" })).await;
    let ok = &me["Ok"];
    assert_eq!(ok["name"], "claude-code#1", "{me}");
    assert_eq!(ok["kind"], "Agent", "{me}");
    assert_eq!(ok["client"], "claude-code 2.1.0", "{me}");
}

#[tokio::test(start_paused = true)]
async fn query_reads_and_refuses_what_acts() {
    let bench = Bench::new().await;
    let vbus = bench.ok("query", json!({ "path": "devices.pw0.plug.vbus" })).await;
    assert_eq!(vbus, json!(true));
    let refused = bench.error("query", cycle()).await;
    assert!(refused.contains("execute") && refused.contains("actuate"), "{refused}");
    assert!(bench.pending().await.is_empty(), "query refuses before the gate asks anyone");
    assert!(bench.device.cycles().is_empty());
}

#[tokio::test(start_paused = true)]
async fn arguments_that_do_not_fit_are_named() {
    let bench = Bench::new().await;
    let wrong = bench
        .error("execute", json!({ "path": "devices.pw0.plug.vbus_cycle", "args": { "of": "1 s" } }))
        .await;
    assert!(wrong.contains("of"), "{wrong}");
    let extra = bench.error("execute", json!({ "path": "actors.me", "argz": {} })).await;
    assert!(extra.contains("`path`, `args` and `value`"), "{extra}");
}

#[tokio::test(start_paused = true)]
async fn a_batch_runs_in_order_and_stops_at_the_first_error() {
    let bench = Bench::new().await;
    let calls = json!([
        { "path": "devices.pw0.plug.vbus" },
        { "path": "capture.nope" },
        { "path": "actors.me" }
    ]);
    let answer = bench.ok("batch", json!({ "calls": calls })).await;
    assert_eq!(answer["results"], json!([true]));
    assert_eq!(answer["failed"]["at"], 1);
    assert!(answer["failed"]["error"].as_str().expect("text").contains("capture.nope"), "{answer}");
}

#[tokio::test(start_paused = true)]
async fn a_refused_write_answers_the_error_of_the_api() {
    let bench = Bench::new().await;
    let write = |value: u16| json!({ "path": "devices.pw0.bank[0].threshold", "value": value });
    let refused = bench.ok("execute", write(5000)).await;
    assert_eq!(refused["Err"], "OverThreshold");
    assert_eq!(bench.device.bank_threshold(0), Some(0), "nothing written");
    assert_eq!(bench.ok("execute", write(700)).await, json!(null));
    assert_eq!(bench.device.bank_threshold(0), Some(700));
}

/// An agent that has not read the errors' schema knows what went wrong.
#[tokio::test(start_paused = true)]
async fn an_error_says_what_it_means() {
    let bench = Bench::new().await;
    let idle = bench.ok("execute", json!({ "path": "capture.stop" })).await;
    assert_eq!(idle["Err"], "NotRecording");
    assert!(idle["means"].as_str().is_some_and(|means| means.contains("does not record")), "{idle}");
    let track = json!({ "run": { "record": "00".repeat(16), "nonce": 1 }, "track": 1 });
    let unknown = bench.ok("query", json!({ "path": "capture.summary", "args": { "track": track } })).await;
    let means = unknown["means"].as_str().expect("words");
    assert!(means.contains(' ') && !means.contains('{'), "the words of the error it wraps: {unknown}");
    let done = bench.ok("query", json!({ "path": "session.current" })).await;
    assert!(done.get("means").is_none(), "{done}");
}
