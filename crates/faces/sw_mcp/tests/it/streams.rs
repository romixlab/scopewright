//! Streams and sinks over MCP (AI-11): `follow` takes items and goes on from its cursor, `send` feeds a sink through
//! the gate with its policy and acts.

use crate::{Bench, params};
use serde_json::{Value, json};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api_types::{AnswerOwned, ApprovalOwned, SessionTime, TimeRange};
use sw_fake_device::{NUMBERED_SESSION, TICKS, sample_time, vbus_cycle_args, vbus_cycle_path};
use wire_weaver::CallContext;
use ww_si::{Bytes, Millis, Nanos};

/// The values of a follow's items.
fn values(reply: &Value) -> Vec<&Value> {
    reply["items"].as_array().expect("a list of items").iter().map(|item| &item["value"]).collect()
}

#[tokio::test(start_paused = true)]
async fn a_counted_stream_goes_on_from_its_cursor() {
    let bench = Bench::new().await;
    let first = bench.ok("follow", json!({ "path": "devices.nb0.numbered", "limit": 2 })).await;
    assert_eq!(values(&first), [&json!(1), &json!(2)]);
    assert_eq!(first["items"][1]["pos"], 1);
    assert_eq!(first["next"], json!({ "session": NUMBERED_SESSION, "pos": 2 }));
    assert_eq!((first["more"].as_bool(), first["ended"].as_bool()), (Some(true), Some(false)));

    let rest = bench.ok("follow", json!({ "path": "devices.nb0.numbered", "from": first["next"] })).await;
    let after: Vec<Value> = (3..=TICKS).map(|n| json!(n)).collect();
    assert_eq!(values(&rest), after.iter().collect::<Vec<_>>(), "{rest}");
    assert_eq!(rest["session"]["live_from"], 2);
    assert_eq!(rest["next"], json!({ "session": NUMBERED_SESSION, "pos": TICKS }));
    assert_eq!((rest["more"].as_bool(), rest["ended"].as_bool()), (Some(false), Some(true)));
}

/// The entries of a timed batched stream of nb0: each count with the device time it was taken at.
fn samples() -> Vec<Value> {
    let entry = |pos: u64| json!({ "t": sample_time(pos.into()).raw(), "value": pos + 1 });
    (0..u64::from(TICKS)).map(entry).collect()
}

#[tokio::test(start_paused = true)]
async fn a_batched_stream_answers_each_entry_with_its_time() {
    let bench = Bench::new().await;
    let burst = bench.ok("follow", json!({ "path": "devices.nb0.burst" })).await;
    assert_eq!(burst["items"], json!(samples()), "a plain batched stream: each entry, not its batch");
    assert_eq!(burst["ended"], true);

    let sampled = bench.ok("follow", json!({ "path": "devices.nb0.sampled" })).await;
    assert_eq!(values(&sampled), samples().iter().collect::<Vec<_>>(), "a counted batched stream: {sampled}");
    assert_eq!(sampled["next"], json!({ "session": NUMBERED_SESSION, "pos": TICKS }));
}

#[tokio::test(start_paused = true)]
async fn a_cursor_the_stream_does_not_know_is_refused() {
    let bench = Bench::new().await;
    let from = json!({ "session": NUMBERED_SESSION + 1, "pos": 0 });
    let text = bench.error("follow", json!({ "path": "devices.nb0.numbered", "from": from })).await;
    assert!(text.contains("no such position"), "{text}");
}

#[tokio::test(start_paused = true)]
async fn the_change_feed_goes_on_from_its_cursor() {
    let bench = Bench::new().await;
    let first = bench.ok("follow", json!({ "path": "session.history.changes", "wait_ms": 0 })).await;
    let next = first["next"].clone();
    assert!(next["pos"].is_u64(), "a reliable stream answers its cursor: {first}");

    let cx = CallContext::local();
    let slot = bench.served.devices(&cx, 0).await.expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await.expect("the person's cycle runs");

    let rest = bench.ok("follow", json!({ "path": "session.history.changes", "from": next, "wait_ms": 0 })).await;
    let items = rest["items"].as_array().expect("a list of items");
    assert!(!items.is_empty(), "the act is a change: {rest}");
    assert_eq!(items[0]["pos"], next["pos"], "nothing lost, nothing again: {rest}");
}

/// The change feed never ends: a follow that waited for an item past its limit would take the whole `wait_ms`.
#[tokio::test(start_paused = true)]
async fn a_follow_answers_as_soon_as_its_limit_came() {
    let bench = Bench::new().await;
    let first = bench.ok("follow", json!({ "path": "session.history.changes", "wait_ms": 0 })).await;
    let cx = CallContext::local();
    let slot = bench.served.devices(&cx, 0).await.expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await.expect("the person's cycle runs");
    let all = bench
        .ok("follow", json!({ "path": "session.history.changes", "from": first["next"], "wait_ms": 0 }))
        .await;
    let count = values(&all).len();
    assert!(count > 0, "the act is a change: {all}");

    let begun = tokio::time::Instant::now();
    let args = json!({ "path": "session.history.changes", "from": first["next"], "limit": count, "wait_ms": 3000 });
    let limited = bench.ok("follow", args).await;
    assert_eq!(values(&limited).len(), count, "{limited}");
    assert_eq!((&limited["more"], &limited["ended"]), (&json!(false), &json!(false)), "{limited}");
    assert!(begun.elapsed() < std::time::Duration::from_millis(3000), "it waited for one more item");
}

#[tokio::test(start_paused = true)]
async fn a_plain_stream_answers_its_values_until_it_ends() {
    let bench = Bench::new().await;
    let ticks = bench.ok("follow", json!({ "path": "devices.pw0.ticks" })).await;
    let all: Vec<Value> = (1..=TICKS).map(|n| json!(n)).collect();
    assert_eq!(ticks["items"], json!(all));
    assert_eq!(ticks["ended"], true);
    assert!(ticks.get("next").is_none(), "a plain stream has no cursor: {ticks}");

    let from = json!({ "session": 1, "pos": 0 });
    let text = bench.error("follow", json!({ "path": "devices.pw0.ticks", "from": from })).await;
    assert!(text.contains("plain stream"), "{text}");
}

#[tokio::test(start_paused = true)]
async fn each_tool_points_at_the_one_for_streams_and_sinks() {
    let bench = Bench::new().await;
    let execute = bench.error("execute", json!({ "path": "devices.nb0.numbered" })).await;
    assert!(execute.contains("`follow`"), "{execute}");
    let sink = bench.error("execute", json!({ "path": "devices.nb0.written", "value": 1 })).await;
    assert!(sink.contains("`send`"), "{sink}");
    let follow = bench.error("follow", json!({ "path": "devices.nb0.written" })).await;
    assert!(follow.contains("`send`"), "{follow}");
    let send = bench.error("send", json!({ "path": "devices.nb0.numbered", "items": [1] })).await;
    assert!(send.contains("`follow`"), "{send}");
    let none = bench.error("send", json!({ "path": "devices.nb0.written", "items": [] })).await;
    assert!(none.contains("1 to 256 items"), "{none}");
}

/// The sink actuates: the agent's send asks the person, who grants the device; the items then pass on the grant and
/// the send is one act.
#[tokio::test(start_paused = true)]
async fn a_send_waits_for_the_person_and_is_one_act() {
    let mut bench = Bench::new().await;
    let peer = bench.client.peer().clone();
    let send = json!({ "path": "devices.nb0.written", "items": [7, 8, 9] });
    let call = tokio::spawn(async move { peer.call_tool(params("send", send)).await });
    bench.notes.recv().await.expect("a progress notification");
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), "devices.nb0.written");
    assert!(bench.numbers.written().is_empty(), "nothing is written before the answer");
    let grant = AnswerOwned::Grant { ends: sw_api_types::GrantEnd::SessionEnd };
    bench
        .served
        .actors()
        .answer(&CallContext::local(), approval.id, grant)
        .await
        .expect("the person answers");

    let result = call.await.expect("the call's task").expect("the tool answers");
    assert_eq!(crate::text(&result), r#"{"sent":3}"#);
    assert_eq!(bench.numbers.written(), [7, 8, 9]);
    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let acts = bench
        .served
        .actors()
        .acts(&CallContext::local(), all, None, 200)
        .await
        .expect("readable")
        .into_inner();
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!(act.path.as_str(), "devices.nb0.written");
}

/// The next question to the person about `path` whose arguments read `args`. Each progress note of the call is a turn to look.
async fn asked(bench: &mut Bench, path: &str, args: &str) -> ApprovalOwned {
    loop {
        bench.notes.recv().await.expect("a progress notification while the call waits");
        let pending = bench.pending().await;
        let Some(approval) = pending.into_iter().next() else { continue };
        assert_eq!(approval.path.as_str(), path);
        if approval.args.as_str() == args {
            return approval;
        }
        assert_eq!(approval.args.as_str(), "", "the question before it opens the sink alone: {approval:?}");
        once(bench, &approval).await;
    }
}

/// The person lets the call of `approval` run this once.
async fn once(bench: &Bench, approval: &ApprovalOwned) {
    let actors = bench.served.actors();
    actors
        .answer(&CallContext::local(), approval.id, AnswerOwned::Once)
        .await
        .expect("the person answers");
}

/// The bytes the agent names are the ones the person reads and the ones on the line, without their length behind them.
#[tokio::test(start_paused = true)]
async fn bytes_for_a_uart_are_shown_and_sent_as_they_are() {
    let mut bench = Bench::new().await;
    let peer = bench.client.peer().clone();
    let path = "devices.pw0.uart[1].tx";
    let send = json!({ "path": path, "items": ["68656c6c6f0a"] });
    let call = tokio::spawn(async move { peer.call_tool(params("send", send)).await });

    let approval = asked(&mut bench, path, r#""68656c6c6f0a""#).await;
    assert_eq!(approval.args_hidden, Bytes::new(0), "the person sees all of it: {approval:?}");
    assert_eq!(bench.device.uarts()[1].sent(), b"", "nothing goes out before the answer");
    once(&bench, &approval).await;

    let result = call.await.expect("the call's task").expect("the tool answers");
    assert_eq!(crate::text(&result), r#"{"sent":1}"#);
    assert_eq!(bench.device.uarts()[1].sent(), b"hello\n");
}
