//! The limits of a session: their defaults, and a face that was given others.

use crate::Bench;
use core::num::NonZeroUsize;
use serde_json::{Value, json};
use sw_settings::{McpSettings, ReplySize};

fn count(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).expect("a test's limit is not zero")
}

/// `n` reads of who the caller is.
fn reads(n: usize) -> Value {
    let calls: Vec<Value> = (0..n).map(|_| json!({ "path": "actors.me" })).collect();
    json!({ "calls": calls })
}

/// The input schema of tool `name` and its description.
async fn tool(bench: &Bench, name: &str) -> (Value, String) {
    let tools = bench.client.peer().list_all_tools().await.expect("tools");
    let tool = tools.into_iter().find(|tool| tool.name == name).expect("the tool is listed");
    let schema = Value::Object(tool.input_schema.as_ref().clone());
    (schema, tool.description.unwrap_or_default().into_owned())
}

#[tokio::test(start_paused = true)]
async fn by_default_a_page_holds_1000_commands_and_a_batch_256_calls() {
    let bench = Bench::new().await;
    let (list, _) = tool(&bench, "list").await;
    assert_eq!(list["properties"]["limit"]["maximum"], 1000);
    let (batch, text) = tool(&bench, "batch").await;
    assert_eq!(batch["properties"]["calls"]["maxItems"], 256);
    assert!(text.contains("up to 256 calls"), "{text}");
    let all = bench.ok("batch", reads(256)).await;
    assert_eq!(all["results"].as_array().expect("results").len(), 256);
    let refused = bench.error("batch", reads(257)).await;
    assert!(refused.contains("1 to 256 calls"), "{refused}");
    assert_eq!(McpSettings::default().reply_max, ReplySize::new(64 * 1024));
}

#[tokio::test(start_paused = true)]
async fn a_face_keeps_to_the_limits_it_was_given() {
    let limits = McpSettings {
        list_page_max: count(3),
        batch_max: count(2),
        ..McpSettings::default()
    };
    let bench = Bench::with(limits).await;
    let page = bench.ok("list", json!({ "limit": 50 })).await;
    assert_eq!(page["commands"].as_array().expect("a list").len(), 3);
    assert!(page["next"].is_string(), "more follow: {page}");
    let (list, _) = tool(&bench, "list").await;
    assert_eq!(list["properties"]["limit"]["maximum"], 3);
    let refused = bench.error("batch", reads(3)).await;
    assert!(refused.contains("1 to 2 calls"), "{refused}");
}

/// The commands `list` names, page by page to its end.
async fn pages(bench: &Bench) -> Vec<Vec<Value>> {
    let mut after = Value::Null;
    let mut pages = Vec::new();
    loop {
        let page = bench.ok("list", json!({ "after": after })).await;
        pages.push(page["commands"].as_array().expect("a list").clone());
        after = page["next"].clone();
        if after.is_null() {
            return pages;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_reply_over_the_limit_is_refused_and_a_page_ends_before_it() {
    let reply_max = ReplySize::new(400);
    let bench = Bench::with(McpSettings { reply_max, ..McpSettings::default() }).await;
    let refused = bench.error("batch", reads(20)).await;
    assert!(refused.contains("over 400"), "{refused}");
    let whole = pages(&Bench::new().await).await;
    let paged = pages(&bench).await;
    for page in &paged {
        assert!(page.len() == 1 || Value::from(page.clone()).to_string().len() <= 500, "{page:?}");
    }
    assert!(paged.len() > whole.len(), "a smaller reply makes more pages");
    assert_eq!(paged.concat(), whole.concat(), "the pages hold every command once");
}

#[tokio::test(start_paused = true)]
async fn a_description_over_the_limit_names_the_types_it_leaves_out_and_types_gives_them() {
    let of = |types: Option<Value>| json!({ "path": "capture.items", "full": true, "types": types });
    let whole = Bench::new().await.ok("describe", of(None)).await;
    assert!(whole.get("left_out").is_none(), "all of it fits");
    let all = whole["$defs"].as_object().expect("definitions");

    let reply_max = ReplySize::new(whole.to_string().len() as u64 * 3 / 4);
    let bench = Bench::with(McpSettings { reply_max, ..McpSettings::default() }).await;
    let cut = bench.ok("describe", of(None)).await;
    assert!(cut.to_string().len() as u64 <= reply_max.get());
    let left_out = cut["left_out"].as_array().expect("names").clone();
    let told = cut["$defs"].as_object().expect("definitions");
    assert!(!left_out.is_empty() && told.len() + left_out.len() == all.len(), "{left_out:?}");
    for name in left_out {
        let one = bench.ok("describe", of(Some(json!([name])))).await;
        let name = name.as_str().expect("a name");
        assert_eq!(one["$defs"][name], all[name], "{name}");
    }

    let unknown = bench.error("describe", of(Some(json!(["NoSuchType"])))).await;
    assert!(unknown.contains("names a type"), "{unknown}");
    let short = bench.error("describe", json!({ "path": "capture.items", "types": ["A"] })).await;
    assert!(short.contains("goes with `full`"), "{short}");
}

#[tokio::test(start_paused = true)]
async fn a_list_of_no_entries_is_refused() {
    let bench = Bench::new().await;
    let refused = bench.error("list", json!({ "limit": 0 })).await;
    assert!(refused.contains("at least 1"), "{refused}");
}

#[tokio::test(start_paused = true)]
async fn a_client_that_opens_no_session_is_let_go() {
    let bench = Bench::new().await;
    let (stream, _client) = tokio::io::duplex(64);
    let ended = bench.mcp.serve(stream).await;
    assert!(matches!(ended, Err(sw_mcp::ServeError::Silent)), "{ended:?}");
}

#[tokio::test(start_paused = true)]
async fn a_message_of_several_megabytes_is_refused_and_the_session_stays() {
    let bench = Bench::new().await;
    let call = bench.client.peer().call_tool(crate::params("query", json!({ "path": "x".repeat(4 << 20) })));
    call.await.expect_err("too long a message");
    bench.ok("query", json!({ "path": "actors.me" })).await;
}
