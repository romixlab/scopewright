//! The person's I2C transactions draw on their bus's lane (I2C-2): one span per call, from the request to its answer.
//! An agent reads a transaction over MCP in the line its tooltip is titled with (AI-20).

use crate::{PERSON, SteppingClock, harness, settle};
use egui_kittest::kittest::Queryable as _;
use rmcp::ServiceExt as _;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_api_types::{RoleOwned, SourceRefOwned, TrackId};
use sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_commands::{Clock as _, Commands, Threads};
use sw_fake_device::FakePortwright;
use sw_mcp::McpFace;
use sw_settings::McpSettings;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The item id of `i2c[]` in the fake's root.
const I2C_ITEM: u32 = 6;
/// Session time when the person sends the first transaction: 1 s in.
const SENT_AT_NS: i64 = 1_000_000_000;
/// How far the session clock moves at each reading: each transaction's span is one step, from the request to its
/// answer, and the second starts 6 steps after the first.
const STEP_NS: i64 = 600_000_000;
/// Where the session clock is held once both transactions are done. Nothing records, so the view stays where it opened.
const HELD_AT_NS: i64 = 6_000_000_000;
/// Bytes the in-memory pipe between the agent and the MCP face buffers each way.
const PIPE_BYTES: usize = 64 * 1024;

/// The session with pw0 mounted and a chip on its first bus, after the person read the chip's WHO_AM_I and a chip
/// that is not there; the lane of the bus.
fn sent() -> (Commands, TrackId) {
    let clock = Arc::new(SteppingClock { now_ns: AtomicI64::new(0), step_ns: AtomicI64::new(0) });
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [7; 16]);
    let device = Arc::new(FakePortwright::new());
    device.i2cs()[0].add_chip(0x68, &[0x71]);
    let index = commands.mount("pw0", device.clone()).expect("pw0 is a role");
    let served = commands.clone().served();
    let cx = CallContext::local();
    clock.now_ns.store(SENT_AT_NS, Ordering::SeqCst);
    clock.step_ns.store(STEP_NS, Ordering::SeqCst);
    let register = MaxLen::new(vec![0x00]).expect("short");
    let kinds = [
        (0x68, I2cTransactionKindOwned::WriteRead { write: register, len: Bytes::new(1) }),
        (0x50, I2cTransactionKindOwned::Read { len: Bytes::new(1) }),
    ];
    let model = device.api().expect("the fake has a model");
    futures_lite::future::block_on(async {
        let slot = served.devices(&cx, index).await.expect("pw0 is there");
        for (addr, kind) in kinds {
            let addr = ww_i2c::I2cAddress::seven(addr).expect("7-bit");
            let (method, args) = sw_i2c::call(&I2cTransactionOwned { name: MaxLen::default(), addr, kind }).expect("a call");
            let path = sw_i2c::method_path(&model, &[I2C_ITEM, 0], method).expect("an I2C bus");
            slot.call(&cx, &path, args).await.expect("the device answers");
        }
    });
    clock.step_ns.store(0, Ordering::SeqCst);
    clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("i2c[0]".to_owned()).expect("short"),
    };
    let filter = TrackFilterOwned { tape: None, source: Some(source), name: None };
    let page = futures_lite::future::block_on(served.capture().tracks(&cx, filter, None, 10)).expect("listed");
    let lane = page.tracks.first().expect("the bus has a track").track.track;
    (commands, lane)
}

#[test]
fn each_transaction_draws_as_a_span_on_its_bus_lane() {
    let (commands, lane) = sent();
    let mut h = harness(commands);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let rect = h.state().panel.lane_rect(lane).expect("the bus's lane is on screen");
    assert!(rect.width() > 0.0, "the lane has room: {rect:?}");
    h.snapshot_options("i2c_track", &sw_ui_testkit::snapshot_options());
}

#[test]
fn an_agent_reads_a_transaction_in_the_line_its_tooltip_is_titled_with() {
    let (commands, lane) = sent();
    let (line, span) = first_over_mcp(&commands);
    let mut h = harness(commands);
    settle(&mut h);
    assert!(h.query_by_label(&line).is_none(), "no tooltip before the pointer is on the span: {line}");
    let rect = h.state().panel.lane_rect(lane).expect("the bus's lane is on screen");
    let window = h.state().panel.window().expect("the view is drawn");
    let along = (f64::midpoint(span.start, span.end) - window.start().get()) / window.span().get();
    h.hover_at(egui::pos2(rect.left() + rect.width() * along as f32, rect.center().y));
    // Past egui's tooltip delay at 60 frames a second.
    h.run_steps(60);
    assert!(h.query_by_label(&line).is_some(), "the tooltip of the first transaction is titled {line}");
}

/// The seconds of a time an agent reads: `1.6 s`.
fn seconds(time: &Value) -> f64 {
    let text = time
        .as_str()
        .and_then(|text| text.strip_suffix(" s"))
        .unwrap_or_else(|| panic!("a time in seconds: {time}"));
    text.parse().expect("a number of seconds")
}

/// The line of the first item of the I2C track `capture.items` gives an agent over MCP, and the seconds of session
/// time it spans.
fn first_over_mcp(commands: &Commands) -> (String, std::ops::Range<f64>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let face = McpFace::new(commands, McpSettings::default());
        let (server_io, client_io) = tokio::io::duplex(PIPE_BYTES);
        let serving = tokio::spawn(async move { face.serve(server_io).await });
        let client = Implementation::new("claude-code", "2.1.0");
        let client = ClientConfig::new(ClientCapabilities::default(), client)
            .serve(client_io)
            .await
            .expect("the session opens");
        let execute = async |path: &str, args: Value| {
            let Value::Object(args) = json!({ "path": path, "args": args }) else {
                unreachable!("an object")
            };
            let result = client.peer().call_tool(CallToolRequestParams::new("execute").with_arguments(args)).await;
            let result = result.expect("the tool answers");
            let text: String = result.content.iter().filter_map(|block| block.as_text()).map(|text| text.text.as_str()).collect();
            assert_ne!(result.is_error, Some(true), "{path} failed: {text}");
            serde_json::from_str::<Value>(&text).expect("a tool answers JSON")
        };
        let filter = json!({ "tape": null, "source": { "role": "pw0", "path": "i2c[0]" }, "name": null });
        let tracks = execute("capture.tracks", json!({ "filter": filter, "after": null, "limit": 10 })).await;
        let track = tracks.pointer("/Ok/tracks/0/track").cloned().unwrap_or_else(|| panic!("the bus's track: {tracks}"));
        let query = json!({
            "track": track,
            "range": { "start": "0 s", "end": "10 s" },
            "filter": { "types": [], "text": null, "field": null },
            "detail": "Line",
            "after": null,
            "limit": 1,
        });
        let items = execute("capture.items", json!({ "query": query })).await;
        drop(client);
        serving.abort();
        let first = items.pointer("/Ok/items/0").unwrap_or_else(|| panic!("the first item: {items}"));
        let line = first["line"].as_str().expect("the item's line").to_owned();
        (line, seconds(&first["at"])..seconds(&first["end"]))
    })
}
