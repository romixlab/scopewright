//! `updates` over MCP: an agent reads what runs, is told why a check cannot run, and restarts the app once the
//! person approves (PLAT-48).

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
async fn an_agent_checks_and_restarts_once_the_person_approves() {
    let mut bench = Bench::new().await;
    let updater = Arc::new(CountingUpdater::default());
    bench.commands.use_updater(updater.clone());
    let status = bench.ok("query", json!({ "path": "updates.status" })).await;
    assert_eq!(status["Ok"]["restart_offered"], json!(true), "{status}");

    for (path, args) in [("updates.check", json!({})), ("updates.restart", json!({ "anyway": false }))] {
        let peer = bench.client.peer().clone();
        let call = tokio::spawn(async move { peer.call_tool(params("execute", json!({ "path": path, "args": args }))).await });
        bench.notes.recv().await.expect("a progress notification");
        let approval = bench.pending().await.remove(0);
        assert_eq!(approval.path.as_str(), path);
        let actors = bench.served.actors();
        actors
            .answer(&CallContext::local(), approval.id, AnswerOwned::Once)
            .await
            .expect("the person answers");
        let result = call.await.expect("the call's task").expect("the tool answers");
        assert_ne!(result.is_error, Some(true), "{path}: {result:?}");
    }
    assert_eq!((updater.checks(), updater.restarts()), (1, 1));
}
