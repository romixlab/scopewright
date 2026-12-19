//! What a tool call leaves in the app's own log.

use crate::{Bench, cycle, params};
use logweaver_marks::fakes::{Collect, Owned};
use logweaver_marks::{AsyncEnd, Callsite, Drain, Filter, Level, ThreadId};
use rmcp::model::{CallToolRequest, ClientRequest};
use rmcp::service::PeerRequestOptions;
use serde_json::json;
use std::sync::OnceLock;
use tokio::sync::{Mutex, MutexGuard};

/// An instant of this thread, to tell its marks from another test's: `Drain` takes every thread's marks at once.
static THIS_THREAD: Callsite = Callsite::instant("test.thread").at(module_path!(), file!(), line!());

/// The thread calling it, by the id logweaver gave it.
fn this_thread() -> ThreadId {
    logweaver_marks::instant(&THIS_THREAD)
        .id()
        .expect("an instant on an enabled callsite has an id")
        .thread
}

/// Only one of this file's tests marks at a time: `Drain` clears every thread's marks when it runs, so a second
/// test's drain, mid the first's, would take its marks before it reads them.
async fn exclusive() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock().await
}

/// The tool calls in the log: tool, path, its outcome (`None` for one dropped without an end) and how it ended.
fn calls() -> Vec<(String, String, Option<String>, AsyncEnd)> {
    let thread = this_thread();
    let mut log = Collect::default();
    Drain::new().drain(&mut log);
    let ids: Vec<_> = log.callsites.iter().filter(|(_, site)| site.name() == "mcp.call").map(|(id, _)| *id).collect();
    log.marks
        .iter()
        .filter(|mark| ids.contains(&mark.callsite) && mark.id.thread == thread)
        .map(|mark| {
            let end = mark.async_end.expect("mcp.call is an async span");
            match mark.args.as_slice() {
                [(_, Owned::Str(tool)), (_, Owned::Str(path))] => (tool.clone(), path.clone(), None, end),
                [(_, Owned::Str(tool)), (_, Owned::Str(path)), (_, Owned::Str(outcome))] => {
                    (tool.clone(), path.clone(), Some(outcome.clone()), end)
                }
                other => panic!("tool, path and maybe outcome: {other:?}"),
            }
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_tool_call_is_logged_with_its_path_and_outcome() {
    let _exclusive = exclusive().await;
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let bench = Bench::new().await;
    bench.ok("query", json!({ "path": "actors.me" })).await;
    let long = "x".repeat(300);
    bench.error("query", json!({ "path": long })).await;
    let cut = "x".repeat(80);
    assert_eq!(
        calls(),
        [
            ("query".to_owned(), "actors.me".to_owned(), Some("ok".to_owned()), AsyncEnd::Ended),
            ("query".to_owned(), cut, Some("error".to_owned()), AsyncEnd::Ended),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_tool_call_is_logged_as_dropped() {
    let _exclusive = exclusive().await;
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
    assert_eq!(calls(), [("execute".to_owned(), "devices.pw0.plug.vbus_cycle".to_owned(), None, AsyncEnd::Dropped)]);
}
