//! `updates` over MCP: an agent reads what runs, is told why a check cannot run, checks unasked, and pauses a
//! download, follows updates or restarts the app only once the person approves (PLAT-48).

use crate::{Bench, params};
use serde_json::json;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api_types::AnswerOwned;
use sw_commands::CountingUpdater;
use wire_weaver::CallContext;

#[tokio::test(start_paused = true)]
async fn an_agent_is_told_why_this_session_checks_nothing() {
    let bench = Bench::new().await;
    let status = bench.ok("query", json!({ "path": "updates.status" })).await;
    let refused = status["Ok"]["check_refused"].as_str().expect("a reason");
    assert!(refused.contains("without a window"), "{status}");
    let described = bench.ok("describe", json!({ "path": "updates.restart" })).await;
    assert_eq!(described["effects"], json!(["destructive"]));
}

#[tokio::test(start_paused = true)]
async fn an_agent_acts_on_updates_once_the_person_approves() {
    let mut bench = Bench::new().await;
    let updater = Arc::new(CountingUpdater::default());
    bench.commands.use_updater(updater.clone());
    let status = bench.ok("query", json!({ "path": "updates.status" })).await;
    assert_eq!(status["Ok"]["restart_offered"], json!(true), "{status}");

    bench.ok("execute", json!({ "path": "updates.check", "args": {} })).await;
    assert_eq!(updater.checks(), 1, "a check is not asked about");
    for (path, args) in [
        ("updates.pause", json!({})),
        ("updates.follow", json!({})),
        ("updates.restart", json!({ "anyway": false })),
    ] {
        let before = updater.checks() + updater.pauses() + updater.follows() + updater.restarts();
        let peer = bench.client.peer().clone();
        let call = tokio::spawn(async move { peer.call_tool(params("execute", json!({ "path": path, "args": args }))).await });
        bench.notes.recv().await.expect("a progress notification");
        let approval = bench.pending().await.remove(0);
        assert_eq!(approval.path.as_str(), path);
        let acted = updater.checks() + updater.pauses() + updater.follows() + updater.restarts();
        assert_eq!(acted, before, "{path} waits for the answer");
        let actors = bench.served.actors();
        actors
            .answer(&CallContext::local(), approval.id, AnswerOwned::Once)
            .await
            .expect("the person answers");
        let result = call.await.expect("the call's task").expect("the tool answers");
        assert_ne!(result.is_error, Some(true), "{path}: {result:?}");
    }
    assert_eq!((updater.checks(), updater.pauses(), updater.follows(), updater.restarts()), (1, 1, 1, 1));
}
