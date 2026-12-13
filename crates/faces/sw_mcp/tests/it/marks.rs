//! What a tool call leaves in the app's own log.

use crate::{Bench, cycle, params};
use logweaver_marks::fakes::{Collect, Owned};
use logweaver_marks::{Drain, Filter, Level};
use rmcp::model::{CallToolRequest, ClientRequest};
use rmcp::service::PeerRequestOptions;
use serde_json::json;

/// The tool calls in the log: tool, outcome and path of each.
fn calls() -> Vec<[String; 3]> {
    let mut log = Collect::default();
    Drain::new().drain(&mut log);
    let ids: Vec<_> = log.callsites.iter().filter(|(_, site)| site.name() == "mcp.call").map(|(id, _)| *id).collect();
    let calls = log.marks.iter().filter(|mark| ids.contains(&mark.callsite));
    calls
        .map(|mark| match mark.args.as_slice() {
            [
                (_, Owned::Str(tool)),
                (_, Owned::Str(outcome)),
                (_, Owned::U64(_)),
                (_, Owned::Str(path)),
            ] => [tool.clone(), outcome.clone(), path.clone()],
            other => panic!("tool, outcome, time and path: {other:?}"),
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_tool_call_is_logged_with_its_path_and_outcome() {
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let bench = Bench::new().await;
    bench.ok("query", json!({ "path": "actors.me" })).await;
    let long = "x".repeat(300);
    bench.error("query", json!({ "path": long })).await;
    let cut = "x".repeat(80);
    assert_eq!(calls(), [["query", "ok", "actors.me"], ["query", "error", cut.as_str()]]);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_tool_call_is_logged() {
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let mut bench = Bench::new().await;
    let request = ClientRequest::CallToolRequest(CallToolRequest::new(params("execute", cycle())));
    let call = bench
        .client
        .peer()
        .send_cancellable_request(request, PeerRequestOptions::no_options())
        .await
        .expect("sent");
    bench.notes.recv().await.expect("a progress notification");
    call.cancel(None).await.expect("cancelled");
    while !bench.pending().await.is_empty() {
        tokio::task::yield_now().await;
    }
    tokio::task::yield_now().await;
    assert_eq!(calls(), [["execute", "cancelled", "devices.PW-1.plug.vbus_cycle"]]);
}
