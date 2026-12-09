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
    let vbus = bench.ok("query", json!({ "path": "devices.PW-1.plug.vbus" })).await;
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
        .error("execute", json!({ "path": "devices.PW-1.plug.vbus_cycle", "args": { "of": "1 s" } }))
        .await;
    assert!(wrong.contains("of"), "{wrong}");
    let extra = bench.error("execute", json!({ "path": "actors.me", "argz": {} })).await;
    assert!(extra.contains("`path`, `args` and `value`"), "{extra}");
}

#[tokio::test(start_paused = true)]
async fn a_batch_runs_in_order_and_stops_at_the_first_error() {
    let bench = Bench::new().await;
    let calls = json!([
        { "path": "devices.PW-1.plug.vbus" },
        { "path": "capture.nope" },
        { "path": "actors.me" }
    ]);
    let answer = bench.ok("batch", json!({ "calls": calls })).await;
    assert_eq!(answer["results"], json!([true]));
    assert_eq!(answer["failed"]["at"], 1);
    assert!(answer["failed"]["error"].as_str().expect("text").contains("capture.nope"), "{answer}");
    let too_many: Vec<_> = (0..=sw_mcp::BATCH_MAX).map(|_| json!({ "path": "actors.me" })).collect();
    let refused = bench.error("batch", json!({ "calls": too_many })).await;
    assert!(refused.contains("1 to 32"), "{refused}");
}
